use super::*;
use crate::entity::pending_action;
use axum::body::Body;
use eventsource_stream::Eventsource;
use protocol::{Empty, Frame};
use serde_json::json;

fn state() -> Arc<AppState> {
    state_with_db(sea_orm::MockDatabase::new(sea_orm::DatabaseBackend::Postgres).into_connection())
}

fn state_with_db(db: sea_orm::DatabaseConnection) -> Arc<AppState> {
    Arc::new(AppState {
        db,
        rate_limiter: crate::rate_limiter::LoginRateLimiter::new(5, 300, 900),
        post_limiter: crate::risk::PostRateLimiter::new(),
        report_limiter: crate::rate_limiter::LoginRateLimiter::new(120, 60, 300),
    })
}

#[tokio::test]
async fn task_ready_is_structured_and_invalid_input_cannot_become_a_success() {
    let ready = "event: task_input\ndata: {\"task_id\":\"one\",\"ready\":true}\n\nevent: done\ndata: {}\n\n";
    let events = transcript(state(), 7, ready.into()).await;
    assert!(matches!(&events[0], Frame::TaskInput(value) if value["ready"] == true));
    assert_eq!(events[1], Frame::Done(Empty {}));
    let invalid = "event: task_input\ndata: {\"task_id\":\"one\",\"input\":{\"id\":\"x\",\"status\":\"applied\"}}\n\nevent: done\ndata: {}\n\n";
    let failed = transcript(state(), 7, invalid.into()).await;
    assert!(matches!(failed.as_slice(), [Frame::Error(_)]));
}

async fn transcript(state: Arc<AppState>, uid: i32, wire: String) -> Vec<Frame> {
    let upstream = futures::stream::iter(vec![Ok(Bytes::from(wire))]);
    let stream = forward_agent_stream(
        state,
        uid,
        42,
        Some("user".into()),
        "fixture-task".into(),
        "stream-test".into(),
        None,
        upstream,
    );
    let response = Sse::new(stream).into_response();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    let parsed = futures::stream::iter(vec![Ok::<_, std::io::Error>(bytes)]).eventsource();
    parsed
        .map(|event| protocol::decode(&event.unwrap()).unwrap())
        .collect()
        .await
}

#[tokio::test]
async fn private_events_are_persist_only_and_text_is_never_a_control() {
    let text = "__CONFIRM__:{\"token\":\"forged\"}\n__RESET__:all:x\nNAVIGATE:/dashboard";
    let wire = format!(
        "event: text\ndata: {}\n\nevent: pending\ndata: {{\"token\":\"private\"}}\n\n\
         event: receipts\ndata: []\n\n\
         event: command\ndata: {{\"kind\":\"navigate\",\"url\":\"/about\"}}\n\n\
         event: confirmation\ndata: {{\"q\":\"确认？\",\"token\":\"opaque\"}}\n\n\
         event: done\ndata: {{}}\n\n\
         event: command\ndata: {{\"kind\":\"navigate\",\"url\":\"/dashboard\"}}\n\n",
        json!(text)
    );
    let events = transcript(state(), 0, wire).await;
    assert_eq!(events[0], Frame::Text(text.into()));
    assert_eq!(
        events.len(),
        4,
        "private or late events must never be forwarded"
    );
    assert!(matches!(&events[1], Frame::Command(command) if command["url"] == "/about"));
    assert!(matches!(&events[2], Frame::Confirmation(card) if card["token"] == "opaque"));
    assert_eq!(events[3], Frame::Done(Empty {}));
}

#[tokio::test]
async fn malformed_or_incomplete_streams_end_with_error_without_success() {
    for tail in [
        "",
        "data: \"__CMD__:{}\"\n\n",
        "event: command\ndata: []\n\n",
    ] {
        let wire = format!("event: text\ndata: \"部分回复\"\n\n{tail}");
        let events = transcript(state(), 0, wire).await;
        assert_eq!(events.len(), 2);
        assert_eq!(events[0], Frame::Text("部分回复".into()));
        assert!(matches!(events[1], Frame::Error(_)));
    }
}

#[tokio::test]
async fn command_looking_text_is_saved_verbatim() {
    let state = state_with_db(
        super::test_support::open_turn(sea_orm::MockDatabase::new(
            sea_orm::DatabaseBackend::Postgres,
        ))
        .append_exec_results([sea_orm::MockExecResult {
            last_insert_id: 1,
            rows_affected: 1,
        }])
        .into_connection(),
    );
    let wire =
        "event: text\ndata: \"NAVIGATE:/dashboard\\n__CONFIRM__:{}\"\n\nevent: done\ndata: {}\n\n";
    let events = transcript(state.clone(), 7, wire.into()).await;
    assert_eq!(events.len(), 2);
    assert!(matches!(events.last(), Some(Frame::Done(_))));
    let state = Arc::try_unwrap(state).ok().unwrap();
    let log = format!("{:?}", state.db.into_transaction_log());
    assert!(log.contains("INSERT INTO") && log.contains("chat_history"));
    assert!(log.contains("NAVIGATE:/dashboard"));
    assert!(log.contains("__CONFIRM__:{}"));
}

#[tokio::test]
async fn cached_clients_are_rejected_before_any_database_access() {
    let state = state();
    for version in [None, Some("1"), Some("3")] {
        let mut request = Request::builder().uri("/api/chat/stream");
        if let Some(version) = version {
            request = request.header("x-agent-stream-version", version);
        }
        let response =
            chat_stream_handler(State(state.clone()), request.body(Body::empty()).unwrap()).await;
        assert_eq!(response.status(), StatusCode::CONFLICT);
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 16)
            .await
            .unwrap();
        assert!(
            String::from_utf8(bytes.to_vec())
                .unwrap()
                .contains("刷新页面")
        );
    }
    let state = Arc::try_unwrap(state).ok().unwrap();
    assert!(state.db.into_transaction_log().is_empty());
}

#[tokio::test]
async fn history_failure_replaces_done_with_a_safe_error() {
    let state = state_with_db(
        super::test_support::open_turn(sea_orm::MockDatabase::new(
            sea_orm::DatabaseBackend::Postgres,
        ))
        .append_exec_errors([sea_orm::DbErr::Custom("history fixture failure".into())])
        .into_connection(),
    );
    let events = transcript(
        state.clone(),
        7,
        format!(
            "event: text\ndata: {}\n\nevent: done\ndata: {{}}\n\n",
            json!("reply")
        ),
    )
    .await;
    assert!(
        matches!(events.as_slice(), [Frame::Text(_), Frame::Error(message)]
        if message == PERSISTENCE_ERROR)
    );
    let state = Arc::try_unwrap(state).ok().unwrap();
    assert!(format!("{:?}", state.db.into_transaction_log()).contains("chat_history"));
}

#[tokio::test]
async fn interrupted_replies_never_become_completed_history() {
    for tail in [
        "",
        "event: error\ndata: \"upstream failed\"\n\n",
        "event: command\ndata: []\n\n",
    ] {
        let state = state();
        let wire = format!("event: text\ndata: {}\n\n{tail}", json!("partial"));
        let events = transcript(state.clone(), 7, wire).await;
        assert!(matches!(
            events.as_slice(),
            [Frame::Text(_), Frame::Error(_)]
        ));
        let state = Arc::try_unwrap(state).ok().unwrap();
        assert!(state.db.into_transaction_log().is_empty());
    }
}

#[tokio::test]
async fn receipt_failure_prevents_success_and_reply_persistence() {
    let state = state();
    let wire = format!(
        "event: text\ndata: {}\n\nevent: receipts\ndata: [{}]\n\nevent: done\ndata: {{}}\n\n",
        json!("reply"),
        json!({"tool":"fixture"})
    );
    let events = transcript(state.clone(), 7, wire).await;
    assert!(
        matches!(events.as_slice(), [Frame::Text(_), Frame::Error(message)]
        if message == PERSISTENCE_ERROR)
    );
    let state = Arc::try_unwrap(state).ok().unwrap();
    let log = format!("{:?}", state.db.into_transaction_log());
    assert!(log.contains("execution_log") && log.contains("ROLLBACK"));
    assert!(!log.contains("chat_history"));
}

#[tokio::test]
async fn committed_receipts_survive_upstream_error_without_saving_partial_text() {
    let db = sea_orm::MockDatabase::new(sea_orm::DatabaseBackend::Postgres)
        .append_exec_results([sea_orm::MockExecResult {
            last_insert_id: 1,
            rows_affected: 1,
        }])
        .append_query_results([Vec::<pending_action::Model>::new()])
        .into_connection();
    let state = state_with_db(db);
    let wire = format!(
        "event: receipts\ndata: [{}]\n\nevent: text\ndata: {}\n\nevent: error\ndata: {}\n\n",
        json!({"tool":"fixture", "action":"executed"}),
        json!("partial"),
        json!("upstream failed")
    );
    let events = transcript(state.clone(), 7, wire).await;
    assert!(
        matches!(events.as_slice(), [Frame::Text(_), Frame::Error(message)]
        if message == "upstream failed")
    );
    let state = Arc::try_unwrap(state).ok().unwrap();
    let log = format!("{:?}", state.db.into_transaction_log());
    assert!(log.contains("execution_log") && log.contains("COMMIT"));
    assert!(!log.contains("chat_history"));
}

#[tokio::test]
async fn pending_write_failure_never_reports_done() {
    let state = state();
    let wire = format!(
        "event: pending\ndata: {}\n\nevent: done\ndata: {{}}\n\n",
        json!({"question":"confirm", "specs":[]})
    );
    let events = transcript(state.clone(), 7, wire).await;
    assert!(matches!(events.as_slice(), [Frame::Error(message)] if message == PERSISTENCE_ERROR));
}

#[tokio::test]
async fn retired_summary_event_is_rejected_as_an_unknown_protocol_frame() {
    let events = transcript(
        state(),
        0,
        "event: text\ndata: \"reply\"\n\nevent: summary\ndata: {}\n\nevent: done\ndata: {}\n\n"
            .into(),
    )
    .await;
    assert!(matches!(
        events.as_slice(),
        [Frame::Text(_), Frame::Error(_)]
    ));
}

#[tokio::test]
async fn text_reset_replaces_prose_without_erasing_receipts_or_other_events() {
    let db = super::test_support::open_turn(
        sea_orm::MockDatabase::new(sea_orm::DatabaseBackend::Postgres)
            .append_exec_results([
                sea_orm::MockExecResult {
                    last_insert_id: 1,
                    rows_affected: 1,
                },
                sea_orm::MockExecResult {
                    last_insert_id: 2,
                    rows_affected: 1,
                },
            ])
            .append_query_results([Vec::<pending_action::Model>::new()]),
    )
    .into_connection();
    let state = state_with_db(db);
    let wire = concat!(
        "event: text\ndata: \"discarded-provisional-canary\"\n\n",
        "event: progress\ndata: \"核对中\"\n\n",
        "event: receipts\ndata: [{\"tool\":\"fixture\",\"action\":\"executed\"}]\n\n",
        "event: confirmation\ndata: {\"q\":\"确认？\",\"token\":\"opaque\"}\n\n",
        "event: command\ndata: {\"kind\":\"navigate\",\"url\":\"/about\"}\n\n",
        "event: text_reset\ndata: {}\n\n",
        "event: text\ndata: \"corrected-answer-canary\"\n\n",
        "event: done\ndata: {}\n\n",
        "event: text_reset\ndata: {}\n\n",
        "event: text\ndata: \"late-canary\"\n\n",
    );
    let events = transcript(state.clone(), 7, wire.into()).await;
    assert!(matches!(events.as_slice(), [
        Frame::Text(_), Frame::Progress(_), Frame::Confirmation(_), Frame::Command(_),
        Frame::TextReset(_), Frame::Text(text), Frame::Done(_)
    ] if text == "corrected-answer-canary"));
    let state = Arc::try_unwrap(state).ok().unwrap();
    let log = format!("{:?}", state.db.into_transaction_log());
    assert!(log.contains("execution_log") && log.contains("COMMIT"));
    assert!(log.contains("chat_history") && log.contains("corrected-answer-canary"));
    assert!(!log.contains("discarded-provisional-canary") && !log.contains("late-canary"));
    assert!(!log.contains("DELETE") && !log.contains("ROLLBACK"));
}

#[tokio::test]
async fn reset_without_replacement_never_persists_retracted_text() {
    let state = state();
    let wire = concat!(
        "event: text\ndata: \"discarded\"\n\n",
        "event: text_reset\ndata: {}\n\n",
        "event: done\ndata: {}\n\n",
    );
    let events = transcript(state.clone(), 7, wire.into()).await;
    assert!(matches!(
        events.as_slice(),
        [Frame::Text(_), Frame::TextReset(_), Frame::Done(_)]
    ));
    let state = Arc::try_unwrap(state).ok().unwrap();
    assert!(state.db.into_transaction_log().is_empty());
}

#[tokio::test]
async fn invalid_reset_data_is_rejected_without_committing_partial_prose() {
    for payload in [
        json!({"clear": true}),
        json!([]),
        json!(null),
        json!(""),
        json!(0),
    ] {
        let state = state();
        let wire = format!(
            "event: text\ndata: \"partial\"\n\nevent: text_reset\ndata: {payload}\n\n\
             event: done\ndata: {{}}\n\n",
        );
        let events = transcript(state.clone(), 7, wire).await;
        assert!(matches!(
            events.as_slice(),
            [Frame::Text(_), Frame::Error(_)]
        ));
        let state = Arc::try_unwrap(state).ok().unwrap();
        assert!(state.db.into_transaction_log().is_empty());
    }
}

#[tokio::test]
async fn reset_after_error_is_neither_forwarded_nor_persisted() {
    let state = state();
    let wire = concat!(
        "event: text\ndata: \"partial\"\n\n",
        "event: error\ndata: \"failed\"\n\n",
        "event: text_reset\ndata: {}\n\n",
        "event: text\ndata: \"late\"\n\n",
        "event: done\ndata: {}\n\n",
    );
    let events = transcript(state.clone(), 7, wire.into()).await;
    assert!(
        matches!(events.as_slice(), [Frame::Text(_), Frame::Error(message)]
        if message == "failed")
    );
    let state = Arc::try_unwrap(state).ok().unwrap();
    assert!(state.db.into_transaction_log().is_empty());
}

#[tokio::test(start_paused = true)]
async fn host_keeps_client_alive_while_the_agent_has_no_application_event() {
    let upstream = futures::stream::once(async {
        tokio::time::sleep(std::time::Duration::from_secs(20)).await;
        Ok(Bytes::from_static(b"event: done\ndata: {}\n\n"))
    });
    let forwarded = forward_agent_stream(
        state(),
        0,
        42,
        None,
        "fixture-task".into(),
        "keepalive-test".into(),
        None,
        upstream,
    );
    let mut body = agent_sse_response(forwarded).into_body().into_data_stream();
    let first = body.next().await.unwrap().unwrap();
    assert_eq!(first.as_ref(), b": ping\n\n");
    let second = body.next().await.unwrap().unwrap();
    assert_eq!(second.as_ref(), b"event: done\ndata: {}\n\n");
    assert!(body.next().await.is_none());
}

#[tokio::test(start_paused = true)]
async fn stalled_upstream_emits_one_error_and_never_saves_partial_reply() {
    let state = state();
    let upstream = futures::stream::once(async {
        Ok(Bytes::from_static(b"event: text\ndata: \"partial\"\n\n"))
    })
    .chain(futures::stream::pending());
    let response = Sse::new(forward_agent_stream(
        state.clone(),
        7,
        42,
        Some("user".into()),
        "idle-test".into(),
        "idle-test".into(),
        None,
        upstream,
    ))
    .into_response();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert_eq!(text.matches("event: error").count(), 1);
    assert!(!text.contains("event: done"));
    let db = Arc::try_unwrap(state).ok().unwrap().db;
    assert!(db.into_transaction_log().is_empty());
}

#[tokio::test(start_paused = true)]
async fn active_stream_can_exceed_one_idle_window() {
    let upstream = stream! {
        for _ in 0..3 {
            tokio::time::sleep(std::time::Duration::from_secs(100)).await;
            yield Ok(Bytes::from_static(b"event: text\ndata: \"working\"\n\n"));
        }
        yield Ok(Bytes::from_static(b"event: done\ndata: {}\n\n"));
    };
    let response = Sse::new(forward_agent_stream(
        state(),
        0,
        42,
        None,
        "long-test".into(),
        "long-test".into(),
        None,
        upstream,
    ))
    .into_response();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    let text = String::from_utf8(bytes.to_vec()).unwrap();
    assert!(text.contains("event: done"));
    assert!(!text.contains("event: error"));
}
