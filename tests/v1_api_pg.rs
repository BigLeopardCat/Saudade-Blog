//! End-to-end HTTP integration tests for the mounted `/api/v1/*` router against real PostgreSQL.
use axum::{
    body::{to_bytes, Body},
    http::Request,
    Router,
};
use saudade_blog::{
    auth_jwt::create_token, create_router, rate_limiter::LoginRateLimiter, risk::PostRateLimiter,
    AppState,
};
use sea_orm::{
    ColumnTrait, ConnectionTrait, Database, DatabaseConnection, DbBackend, EntityTrait,
    PaginatorTrait, QueryFilter, Statement,
};
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

async fn call_v1(
    app: &Router,
    method: &str,
    path: &str,
    token: Option<&str>,
    idem_key: Option<&str>,
    body: Option<Value>,
) -> (u16, Value) {
    let mut req = Request::builder().method(method).uri(path);
    if let Some(t) = token {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    if let Some(k) = idem_key {
        req = req.header("idempotency-key", k);
    }
    let body = match body {
        Some(v) => {
            req = req.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let resp = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = resp.status().as_u16();
    let bytes = to_bytes(resp.into_body(), 1_000_000).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

async fn create_account(db: &DatabaseConnection, role: &str) -> (i32, String) {
    let name = format!("v1it_{}", Uuid::new_v4().simple());
    let row = db
        .query_one(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "INSERT INTO \"user\" (username, nickname, password, role, status, token_version) \
             VALUES ($1, $1, 'fixture', $2, 0, 0) RETURNING id",
            [name.into(), role.into()],
        ))
        .await
        .unwrap()
        .unwrap();
    let id: i32 = row.try_get("", "id").unwrap();
    (id, create_token(id, role, 0))
}

async fn insert_note(
    db: &DatabaseConnection,
    uid: i32,
    title: &str,
    is_public: bool,
    status: &str,
) -> i32 {
    let row = db
        .query_one(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "INSERT INTO note (title, content, description, is_top, status, user_id, is_public, created_at, updated_at) \
             VALUES ($1, '# Intro\nRust async guide body', 'desc', 0, $2, $3, $4, localtimestamp, localtimestamp) RETURNING id",
            [title.into(), status.into(), uid.into(), is_public.into()],
        ))
        .await
        .unwrap()
        .unwrap();
    row.try_get("", "id").unwrap()
}

#[tokio::test]
async fn postgres_v1_router_public_me_admin_diagnostics_reports_and_idempotency() {
    let Ok(url) = std::env::var("TEST_PG_URL") else {
        eprintln!("skipped: set TEST_PG_URL to a disposable database");
        return;
    };
    let db = Database::connect(&url).await.unwrap();
    let app = create_router(AppState {
        db: Database::connect(&url).await.unwrap(),
        rate_limiter: LoginRateLimiter::new(60, 60, 60),
        post_limiter: PostRateLimiter::default(),
        report_limiter: LoginRateLimiter::new(120, 60, 60),
    });

    let (admin_id, admin_tok) = create_account(&db, "admin").await;
    let (user_id, user_tok) = create_account(&db, "user").await;
    let pub_title = format!("v1_pub_{}", Uuid::new_v4().simple());
    let priv_title = format!("v1_priv_{}", Uuid::new_v4().simple());
    let pub_id = insert_note(&db, admin_id, &pub_title, true, "public").await;
    let priv_id = insert_note(&db, admin_id, &priv_title, false, "draft").await;

    // 1. Public aggregated reads expose published notes and hide drafts.
    let (st, body) = call_v1(
        &app,
        "GET",
        &format!("/api/v1/public/articles?q={pub_title}"),
        None,
        None,
        None,
    )
    .await;
    assert_eq!(st, 200, "body={body}");
    assert_eq!(body["data"].as_array().unwrap().len(), 1);
    assert_eq!(body["data"][0]["id"].as_i64(), Some(i64::from(pub_id)));

    let (st, detail) = call_v1(
        &app,
        "GET",
        &format!("/api/v1/public/articles/{pub_id}"),
        None,
        None,
        None,
    )
    .await;
    assert_eq!(st, 200, "detail={detail}");
    assert_eq!(detail["data"]["headings"][0]["title"], "Intro");

    let (st, _) = call_v1(
        &app,
        "GET",
        &format!("/api/v1/public/articles/{priv_id}"),
        None,
        None,
        None,
    )
    .await;
    assert_eq!(st, 404);

    let (st, overview) = call_v1(&app, "GET", "/api/v1/public/site-overview", None, None, None).await;
    assert_eq!(st, 200, "overview={overview}");

    // 2. Personal domain enforces authentication and supports favorites + inbox.
    let (st, _) = call_v1(&app, "GET", "/api/v1/me/inbox", None, None, None).await;
    assert_eq!(st, 401);

    let (st, fav) = call_v1(
        &app,
        "POST",
        &format!("/api/v1/me/favorites/{pub_id}"),
        Some(&user_tok),
        None,
        None,
    )
    .await;
    assert_eq!(st, 200, "fav={fav}");
    assert_eq!(fav["data"]["favorited"], Value::Bool(true));

    let (st, act) = call_v1(
        &app,
        "GET",
        "/api/v1/me/activity?kind=favorites",
        Some(&user_tok),
        None,
        None,
    )
    .await;
    assert_eq!(st, 200, "act={act}");
    assert!(act["data"]["favorites"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["article_id"].as_i64() == Some(i64::from(pub_id))));

    let (st, unfav) = call_v1(
        &app,
        "DELETE",
        &format!("/api/v1/me/favorites/{pub_id}"),
        Some(&user_tok),
        None,
        None,
    )
    .await;
    assert_eq!(st, 200, "unfav={unfav}");

    // 3. Admin reads, diagnostics, and multi-kind reports enforce admin RBAC.
    // Warm the sqlx statement cache with i32 bindings (matching legacy profile.rs/comments routes)
    // to guard against int2/int4 prepared-statement mismatch in `/api/v1/admin/overview`.
    let _warm_comment_count = saudade_blog::entity::note_comment::Entity::find()
        .filter(saudade_blog::entity::note_comment::Column::Approved.eq(0))
        .filter(saudade_blog::entity::note_comment::Column::IsDeleted.eq(0))
        .count(&db)
        .await
        .unwrap();
    for path in [
        "/api/v1/admin/overview",
        "/api/v1/admin/moderation?resource=comment&status=pending",
        "/api/v1/admin/moderation?resource=guestbook&status=pending",
        "/api/v1/admin/diagnostics",
        "/api/v1/admin/reports?kind=users",
        "/api/v1/admin/reports?kind=notes",
        "/api/v1/admin/reports?kind=week",
    ] {
        let (st_forbid, _) = call_v1(&app, "GET", path, Some(&user_tok), None, None).await;
        assert_eq!(st_forbid, 403, "non-admin must be blocked on {path}");
        let (st_ok, payload) = call_v1(&app, "GET", path, Some(&admin_tok), None, None).await;
        assert_eq!(st_ok, 200, "path={path} payload={payload}");
    }

    let (st_diag, diag) = call_v1(
        &app,
        "GET",
        "/api/v1/admin/diagnostics",
        Some(&admin_tok),
        None,
        None,
    )
    .await;
    assert_eq!(st_diag, 200);
    assert_eq!(diag["data"]["scope"], "blog_host");
    assert!(diag["data"]["host"]["cpuCount"].as_u64().unwrap_or(0) >= 1);

    let (st_bad_kind, _) = call_v1(
        &app,
        "GET",
        "/api/v1/admin/reports?kind=unknown",
        Some(&admin_tok),
        None,
        None,
    )
    .await;
    assert_eq!(st_bad_kind, 400);

    // 4. Idempotency-Key replay (same payload) vs 409 Conflict (mismatched payload).
    let idem = format!("v1it-todo-{}", Uuid::new_v4().simple());
    let (st1, todo1) = call_v1(
        &app,
        "POST",
        "/api/v1/admin/todos",
        Some(&admin_tok),
        Some(&idem),
        Some(json!({"text": "回归测试待办"})),
    )
    .await;
    assert_eq!(st1, 201, "todo1={todo1}");
    let todo_id = todo1["data"]["id"].as_i64().unwrap() as i32;

    let (st2, todo2) = call_v1(
        &app,
        "POST",
        "/api/v1/admin/todos",
        Some(&admin_tok),
        Some(&idem),
        Some(json!({"text": "回归测试待办"})),
    )
    .await;
    assert_eq!(st2, 201);
    assert_eq!(todo2["data"]["id"].as_i64(), Some(i64::from(todo_id)));
    assert_eq!(todo2["meta"]["idempotent_replay"], Value::Bool(true));

    let (st_conflict, conflict_body) = call_v1(
        &app,
        "POST",
        "/api/v1/admin/todos",
        Some(&admin_tok),
        Some(&idem),
        Some(json!({"text": "篡改后的不同内容"})),
    )
    .await;
    assert_eq!(st_conflict, 409, "conflict={conflict_body}");

    // 5. set_tags updates both note_tag rows and note.tags projection atomically.
    let tag_name = format!("v1tag_{}", &Uuid::new_v4().simple().to_string()[..8]);
    let (st_tag, tag_body) = call_v1(
        &app,
        "POST",
        "/api/v1/admin/taxonomy/tag",
        Some(&admin_tok),
        None,
        Some(json!({"name": tag_name})),
    )
    .await;
    assert_eq!(st_tag, 201, "tag_body={tag_body}");
    let tag_id = tag_body["data"]["id"].as_i64().unwrap() as i32;

    let (st_set, set_body) = call_v1(
        &app,
        "POST",
        "/api/v1/admin/articles/actions",
        Some(&admin_tok),
        None,
        Some(json!({"action": "set_tags", "article_ids": [pub_id], "tags": [tag_name]})),
    )
    .await;
    assert_eq!(st_set, 200, "set_body={set_body}");
    let projected: Option<String> = db
        .query_one(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "SELECT tags FROM note WHERE id = $1",
            [pub_id.into()],
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "tags")
        .unwrap();
    assert_eq!(projected.as_deref(), Some(tag_id.to_string().as_str()));

    // 6. Chat runs endpoint requires login and rejects empty messages.
    let (st_chat_unauth, _) = call_v1(
        &app,
        "POST",
        "/api/v1/chat/runs",
        None,
        None,
        Some(json!({"message": "hi"})),
    )
    .await;
    assert_eq!(st_chat_unauth, 401);
    let (st_chat_empty, _) = call_v1(
        &app,
        "POST",
        "/api/v1/chat/runs",
        Some(&user_tok),
        None,
        Some(json!({"message": "   "})),
    )
    .await;
    assert_eq!(st_chat_empty, 400);

    // 7. Expired idempotency keys are pruned cleanly while active keys remain intact.
    let expired_key = format!("v1-exp-{}", Uuid::new_v4().simple());
    db.execute(Statement::from_sql_and_values(
        DbBackend::Postgres,
        "INSERT INTO api_idempotency_key \
         (actor_id, method, path, idempotency_key, request_hash, status_code, response_body, created_at) \
         VALUES ($1, 'POST', '/api/v1/admin/todos', $2, repeat('a', 64), 201, '{}', \
                 LOCALTIMESTAMP - INTERVAL '8 days')",
        [admin_id.into(), expired_key.into()],
    ))
    .await
    .unwrap();
    let pruned = saudade_blog::routes::v1::idempotency::prune_expired(&db, 7)
        .await
        .unwrap();
    assert!(pruned >= 1, "expected at least one expired idempotency row pruned");

    // 8. Admin article draft create + read + partial update + RBAC.
    let draft_idem = format!("v1it-draft-{}", Uuid::new_v4().simple());
    let (st_draft_forbid, _) = call_v1(
        &app,
        "POST",
        "/api/v1/admin/articles",
        Some(&user_tok),
        None,
        Some(json!({"title": "Forbidden", "content": "No access"})),
    )
    .await;
    assert_eq!(st_draft_forbid, 403);

    let (st_draft1, draft1) = call_v1(
        &app,
        "POST",
        "/api/v1/admin/articles",
        Some(&admin_tok),
        Some(&draft_idem),
        Some(json!({
            "title": "草稿初版标题",
            "description": "初版摘要",
            "content": "# 第一节\n\n草稿正文内容",
            "tags": [tag_name]
        })),
    )
    .await;
    assert_eq!(st_draft1, 201, "draft1={draft1}");
    let draft_id = draft1["data"]["id"].as_i64().unwrap() as i32;
    assert_eq!(draft1["data"]["status"], "draft");
    assert_eq!(draft1["data"]["is_public"], false);

    let (st_draft2, draft2) = call_v1(
        &app,
        "POST",
        "/api/v1/admin/articles",
        Some(&admin_tok),
        Some(&draft_idem),
        Some(json!({
            "title": "草稿初版标题",
            "description": "初版摘要",
            "content": "# 第一节\n\n草稿正文内容",
            "tags": [tag_name]
        })),
    )
    .await;
    assert_eq!(st_draft2, 201);
    assert_eq!(draft2["data"]["id"].as_i64(), Some(i64::from(draft_id)));
    assert_eq!(draft2["meta"]["idempotent_replay"], Value::Bool(true));

    let (st_draft_read, draft_detail) = call_v1(
        &app,
        "GET",
        &format!("/api/v1/admin/articles/{draft_id}"),
        Some(&admin_tok),
        None,
        None,
    )
    .await;
    assert_eq!(st_draft_read, 200, "draft_detail={draft_detail}");
    assert_eq!(draft_detail["data"]["title"], "草稿初版标题");
    assert_eq!(draft_detail["data"]["headings"][0]["title"], "第一节");

    let (st_draft_patch, draft_patched) = call_v1(
        &app,
        "PATCH",
        &format!("/api/v1/admin/articles/{draft_id}"),
        Some(&admin_tok),
        None,
        Some(json!({
            "title": "润色后的标题",
            "description": "润色后的摘要",
            "content": "# 第一节\n\n润色后的正文内容"
        })),
    )
    .await;
    assert_eq!(st_draft_patch, 200, "draft_patched={draft_patched}");
    assert_eq!(draft_patched["data"]["title"], "润色后的标题");
    assert_eq!(draft_patched["data"]["status"], "draft");
    assert_eq!(draft_patched["data"]["is_public"], false);

    // 9. Admin gallery read + folder lifecycle + metadata + cover + reference-protected delete.
    let (st_gal_forbid, _) = call_v1(
        &app,
        "GET",
        "/api/v1/admin/gallery",
        Some(&user_tok),
        None,
        None,
    )
    .await;
    assert_eq!(st_gal_forbid, 403);

    let img_url = format!("/api/protect/download/v1it-{}.png", Uuid::new_v4().simple());
    let img_id: i32 = db
        .query_one(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "INSERT INTO images (image_url) VALUES ($1) RETURNING image_key",
            [img_url.clone().into()],
        ))
        .await
        .unwrap()
        .unwrap()
        .try_get("", "image_key")
        .unwrap();

    let folder_name = format!("v1album_{}", &Uuid::new_v4().simple().to_string()[..8]);
    let folder_idem = format!("v1it-folder-{}", Uuid::new_v4().simple());
    let (st_f1, f1) = call_v1(
        &app,
        "POST",
        "/api/v1/admin/gallery/actions",
        Some(&admin_tok),
        Some(&folder_idem),
        Some(json!({"action": "create_folder", "name": folder_name})),
    )
    .await;
    assert_eq!(st_f1, 201, "f1={f1}");
    let folder_id = f1["data"]["folder"]["id"].as_i64().unwrap() as i32;

    let (st_f2, f2) = call_v1(
        &app,
        "POST",
        "/api/v1/admin/gallery/actions",
        Some(&admin_tok),
        Some(&folder_idem),
        Some(json!({"action": "create_folder", "name": folder_name})),
    )
    .await;
    assert_eq!(st_f2, 201);
    assert_eq!(f2["meta"]["idempotent_replay"], Value::Bool(true));

    let (st_move, mv) = call_v1(
        &app,
        "POST",
        "/api/v1/admin/gallery/actions",
        Some(&admin_tok),
        None,
        Some(json!({"action": "move", "image_ids": [img_id], "folder_id": folder_id})),
    )
    .await;
    assert_eq!(st_move, 200, "mv={mv}");
    assert_eq!(mv["data"]["changed"], Value::Bool(true));

    let (st_meta, meta_res) = call_v1(
        &app,
        "POST",
        "/api/v1/admin/gallery/actions",
        Some(&admin_tok),
        None,
        Some(json!({
            "action": "update_metadata",
            "image_id": img_id,
            "display_name": "测试封面图",
            "description": "自动化集成测试图片",
            "is_favorite": true
        })),
    )
    .await;
    assert_eq!(st_meta, 200, "meta_res={meta_res}");

    let (st_list, gal_list) = call_v1(
        &app,
        "GET",
        &format!("/api/v1/admin/gallery?folder_id={folder_id}&favorite=true&q=测试封面图"),
        Some(&admin_tok),
        None,
        None,
    )
    .await;
    assert_eq!(st_list, 200, "gal_list={gal_list}");
    assert_eq!(gal_list["data"]["images"][0]["id"].as_i64(), Some(i64::from(img_id)));
    assert_eq!(gal_list["data"]["images"][0]["display_name"], "测试封面图");
    assert_eq!(gal_list["data"]["images"][0]["is_favorite"], Value::Bool(true));

    let (st_cover, cover_res) = call_v1(
        &app,
        "POST",
        "/api/v1/admin/gallery/actions",
        Some(&admin_tok),
        None,
        Some(json!({
            "action": "set_article_cover",
            "article_id": draft_id,
            "image_id": img_id,
            "fit": "cover"
        })),
    )
    .await;
    assert_eq!(st_cover, 200, "cover_res={cover_res}");
    assert_eq!(cover_res["data"]["cover_url"], img_url);

    // Deleting an image referenced as an article cover must be blocked with 409 image_referenced.
    let (st_ref_del, ref_del) = call_v1(
        &app,
        "POST",
        "/api/v1/admin/gallery/actions",
        Some(&admin_tok),
        None,
        Some(json!({"action": "delete_images", "image_ids": [img_id]})),
    )
    .await;
    assert_eq!(st_ref_del, 409, "ref_del={ref_del}");
    assert_eq!(ref_del["error"]["code"], "image_referenced");

    // Deleting a non-empty folder must be blocked with 409 folder_not_empty.
    let (st_nonempty, nonempty) = call_v1(
        &app,
        "POST",
        "/api/v1/admin/gallery/actions",
        Some(&admin_tok),
        None,
        Some(json!({"action": "delete_folder", "folder_id": folder_id})),
    )
    .await;
    assert_eq!(st_nonempty, 409, "nonempty={nonempty}");
    assert_eq!(nonempty["error"]["code"], "folder_not_empty");

    // Detach cover reference, then delete the image and empty folder cleanly.
    let _ = db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "UPDATE note SET cover = NULL WHERE id = $1",
            [draft_id.into()],
        ))
        .await
        .unwrap();
    let (st_del_img, del_img) = call_v1(
        &app,
        "POST",
        "/api/v1/admin/gallery/actions",
        Some(&admin_tok),
        None,
        Some(json!({"action": "delete_images", "image_ids": [img_id]})),
    )
    .await;
    assert_eq!(st_del_img, 200, "del_img={del_img}");
    assert_eq!(del_img["data"]["cleanup_pending_ids"][0].as_i64(), Some(i64::from(img_id)));

    let (st_del_folder, del_folder) = call_v1(
        &app,
        "POST",
        "/api/v1/admin/gallery/actions",
        Some(&admin_tok),
        None,
        Some(json!({"action": "delete_folder", "folder_id": folder_id})),
    )
    .await;
    assert_eq!(st_del_folder, 200, "del_folder={del_folder}");

    // 10. Quota read/apply + admin quota-requests list + review + direct account reset_quota.
    let _ = db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "UPDATE \"user\" SET chat_quota_used = 42 WHERE id = $1",
            [user_id.into()],
        ))
        .await
        .unwrap();
    let (st_mq, mq) = call_v1(&app, "GET", "/api/v1/me/quota", Some(&user_tok), None, None).await;
    assert_eq!(st_mq, 200, "mq={mq}");
    assert_eq!(mq["data"]["used"].as_i64(), Some(42));
    assert!(mq["data"]["pending_request"].is_null());

    let (st_apply, applied) = call_v1(
        &app,
        "POST",
        "/api/v1/me/quota/apply",
        Some(&user_tok),
        None,
        Some(json!({"reason": "测试申请重置额度"})),
    )
    .await;
    assert_eq!(st_apply, 201, "applied={applied}");
    let quota_req_id = applied["data"]["id"].as_i64().unwrap() as i32;

    let (st_qlist, qlist) = call_v1(
        &app,
        "GET",
        "/api/v1/admin/quota-requests?status=pending",
        Some(&admin_tok),
        None,
        None,
    )
    .await;
    assert_eq!(st_qlist, 200, "qlist={qlist}");
    assert!(qlist["data"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"].as_i64() == Some(i64::from(quota_req_id))));

    let (st_qrev, qrev) = call_v1(
        &app,
        "POST",
        &format!("/api/v1/admin/quota-requests/{quota_req_id}/review"),
        Some(&admin_tok),
        None,
        Some(json!({"approved": true})),
    )
    .await;
    assert_eq!(st_qrev, 200, "qrev={qrev}");
    assert_eq!(qrev["data"]["approved"], Value::Bool(true));
    assert_eq!(qrev["data"]["used"].as_i64(), Some(0));

    let _ = db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "UPDATE \"user\" SET chat_quota_used = 15 WHERE id = $1",
            [user_id.into()],
        ))
        .await
        .unwrap();
    let (st_qrst, qrst) = call_v1(
        &app,
        "POST",
        &format!("/api/v1/admin/accounts/{user_id}/action"),
        Some(&admin_tok),
        None,
        Some(json!({"action": "reset_quota"})),
    )
    .await;
    assert_eq!(st_qrst, 200, "qrst={qrst}");
    let (_, mq_after) = call_v1(&app, "GET", "/api/v1/me/quota", Some(&user_tok), None, None).await;
    assert_eq!(mq_after["data"]["used"].as_i64(), Some(0));

    // 11. Support FAQ + chat-native ticket open/reply/resolve+5-star rating + admin overview stats.
    let (st_faq, faq) = call_v1(&app, "GET", "/api/v1/public/support/topics", None, None, None).await;
    assert_eq!(st_faq, 200, "faq={faq}");
    assert!(faq["data"].as_array().unwrap().len() >= 5);

    let (st_open, opened) = call_v1(
        &app,
        "POST",
        "/api/v1/me/support/cases",
        Some(&user_tok),
        None,
        Some(json!({"kind": "ticket", "subject": "对话工单测试", "body": "需要人工协助"})),
    )
    .await;
    assert_eq!(st_open, 201, "opened={opened}");
    let case_id = opened["data"]["id"].as_i64().unwrap() as i32;

    let (st_srep, srep) = call_v1(
        &app,
        "POST",
        &format!("/api/v1/admin/support/cases/{case_id}/action"),
        Some(&admin_tok),
        None,
        Some(json!({"action": "reply", "body": "已收到并处理，请确认"})),
    )
    .await;
    assert_eq!(st_srep, 200, "srep={srep}");
    assert_eq!(srep["data"]["status"], "waiting_user");

    let (st_res, resolved) = call_v1(
        &app,
        "POST",
        &format!("/api/v1/me/support/cases/{case_id}/action"),
        Some(&user_tok),
        None,
        Some(json!({"action": "resolve", "rating": 5, "rating_comment": "泠月喵解答很耐心！"})),
    )
    .await;
    assert_eq!(st_res, 200, "resolved={resolved}");
    assert_eq!(resolved["data"]["status"], "resolved");
    assert_eq!(resolved["data"]["rating"].as_i64(), Some(5));
    assert_eq!(resolved["data"]["ratingComment"], "泠月喵解答很耐心！");

    let (st_direct, direct_rated) = call_v1(
        &app,
        "POST",
        "/api/v1/me/support/cases",
        Some(&user_tok),
        None,
        Some(json!({
            "subject": "快速答疑评价",
            "body": "对话内直接答疑完成",
            "resolved": true,
            "rating": 4,
            "rating_comment": "很快很清晰"
        })),
    )
    .await;
    assert_eq!(st_direct, 201, "direct_rated={direct_rated}");
    assert_eq!(direct_rated["data"]["status"], "resolved");
    assert_eq!(direct_rated["data"]["rating"].as_i64(), Some(4));

    let (st_ov2, ov2) = call_v1(&app, "GET", "/api/v1/admin/overview", Some(&admin_tok), None, None).await;
    assert_eq!(st_ov2, 200, "ov2={ov2}");
    assert!(ov2["data"]["rated_support_count"].as_i64().unwrap_or(0) >= 2);
    assert!(ov2["data"]["avg_support_rating"].as_f64().is_some());

    // Cleanup all test fixtures.
    let _ = db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "DELETE FROM image_deletion WHERE image_id = $1",
            [img_id.into()],
        ))
        .await;
    let _ = db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "DELETE FROM image_favorite WHERE image_id = $1",
            [img_id.into()],
        ))
        .await;
    let _ = db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "DELETE FROM image_metadata WHERE image_id = $1",
            [img_id.into()],
        ))
        .await;
    let _ = db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "DELETE FROM images WHERE image_key = $1",
            [img_id.into()],
        ))
        .await;
    let _ = db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "DELETE FROM image_folder WHERE id = $1",
            [folder_id.into()],
        ))
        .await;
    let _ = db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "DELETE FROM quota_request WHERE user_id = $1",
            [user_id.into()],
        ))
        .await;
    let _ = db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "DELETE FROM api_idempotency_key WHERE actor_id IN ($1, $2)",
            [admin_id.into(), user_id.into()],
        ))
        .await;
    let _ = db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "DELETE FROM dashboard_todo WHERE id = $1",
            [todo_id.into()],
        ))
        .await;
    let _ = db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "DELETE FROM note_tag WHERE note_id IN ($1, $2, $3)",
            [pub_id.into(), priv_id.into(), draft_id.into()],
        ))
        .await;
    let _ = db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "DELETE FROM note WHERE id IN ($1, $2, $3)",
            [pub_id.into(), priv_id.into(), draft_id.into()],
        ))
        .await;
    let _ = db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "DELETE FROM tag_one WHERE id = $1",
            [tag_id.into()],
        ))
        .await;
    let _ = db
        .execute(Statement::from_sql_and_values(
            DbBackend::Postgres,
            "DELETE FROM \"user\" WHERE id IN ($1, $2)",
            [admin_id.into(), user_id.into()],
        ))
        .await;
}
