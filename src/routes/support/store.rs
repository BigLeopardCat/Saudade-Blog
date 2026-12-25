use super::{conflict, missing, Change, Desk, Failure, Opening, Result, Window};
use chrono::{DateTime, Utc};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, FromQueryResult,
    Statement, TransactionTrait, Value,
};
use serde::Serialize;

const PAGE_SIZE: usize = 30;
const FIELDS: &str =
    "id, owner_id, kind, category, subject, status, version, updated_at, rating, rating_comment, rated_at, \
     conversation_id, source_trace_id, escalation_mode, expires_at, context_injected_at";

static SUPPORT_CATEGORY_READY: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();

pub(crate) async fn ensure_schema(db: &DatabaseConnection) -> Result<()> {
    SUPPORT_CATEGORY_READY
        .get_or_try_init(|| async {
            db.execute(sql(
                "ALTER TABLE support_case \
                 ADD COLUMN IF NOT EXISTS category TEXT, \
                 ADD COLUMN IF NOT EXISTS conversation_id INTEGER, \
                 ADD COLUMN IF NOT EXISTS source_trace_id VARCHAR(64), \
                 ADD COLUMN IF NOT EXISTS escalation_mode VARCHAR(24) NOT NULL DEFAULT 'manual', \
                 ADD COLUMN IF NOT EXISTS expires_at TIMESTAMPTZ, \
                 ADD COLUMN IF NOT EXISTS context_injected_at TIMESTAMPTZ",
                vec![],
            ))
            .await?;
            Ok::<(), sea_orm::DbErr>(())
        })
        .await?;
    Ok(())
}

#[derive(FromQueryResult, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Case {
    pub id: i32,
    pub owner_id: i32,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    pub subject: String,
    pub status: String,
    pub version: i32,
    pub updated_at: DateTime<Utc>,
    pub rating: Option<i16>,
    pub rating_comment: Option<String>,
    pub rated_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_trace_id: Option<String>,
    pub escalation_mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_injected_at: Option<DateTime<Utc>>,
    #[sea_orm(skip)]
    #[serde(default)]
    pub supports_approval: bool,
}
#[derive(FromQueryResult, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Event {
    pub id: i32,
    pub sender: String,
    pub action: String,
    pub body: String,
    pub created_at: DateTime<Utc>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Page<T> {
    pub items: Vec<T>,
    pub next_before: Option<i32>,
}
#[derive(Serialize)]
pub(crate) struct Details {
    pub case: Case,
    pub events: Page<Event>,
    pub guidance: Option<Guidance>,
}

#[derive(Serialize)]
pub(crate) struct Guidance {
    pub topic: Option<&'static super::Topic>,
}

fn page<T>(mut items: Vec<T>, id: impl Fn(&T) -> i32) -> Page<T> {
    let more = items.len() > PAGE_SIZE;
    items.truncate(PAGE_SIZE);
    Page {
        next_before: if more { items.last().map(id) } else { None },
        items,
    }
}

fn sql(query: impl Into<String>, params: Vec<Value>) -> Statement {
    Statement::from_sql_and_values(DbBackend::Postgres, query, params)
}

pub(crate) async fn list(
    db: &DatabaseConnection,
    uid: i32,
    desk: Desk,
    w: Window,
) -> Result<Page<Case>> {
    ensure_schema(db).await?;
    let query = format!(
        "SELECT {FIELDS} FROM support_case WHERE (owner_id=$1 OR $2)
        AND ($3::integer IS NULL OR id<$3) AND ($4::text IS NULL OR status=$4)
        AND ($5::text IS NULL OR escalation_mode=$5)
        ORDER BY id DESC LIMIT $6"
    );
    let rows = Case::find_by_statement(sql(
        query,
        vec![
            uid.into(),
            desk.staff().into(),
            w.before.into(),
            w.status.into(),
            w.escalation_mode.into(),
            (PAGE_SIZE as i64 + 1).into(),
        ],
    ))
    .all(db)
    .await?;
    Ok(page(rows, |row| row.id))
}

// The access check and the row lock cover the entire read or update, including its history.
async fn locked(
    tx: &DatabaseTransaction,
    uid: i32,
    desk: Desk,
    id: i32,
    write: bool,
) -> Result<Case> {
    let lock = if write { "FOR UPDATE" } else { "FOR SHARE" };
    let query =
        format!("SELECT {FIELDS} FROM support_case WHERE id=$1 AND (owner_id=$2 OR $3) {lock}");
    Case::find_by_statement(sql(query, vec![id.into(), uid.into(), desk.staff().into()]))
        .one(tx)
        .await?
        .ok_or_else(missing)
}

pub(crate) async fn detail(
    db: &DatabaseConnection,
    uid: i32,
    desk: Desk,
    id: i32,
    before: Option<i32>,
) -> Result<Details> {
    ensure_schema(db).await?;
    let tx = db.begin().await?;
    let case = locked(&tx, uid, desk, id, false).await?;
    let rows = Event::find_by_statement(sql(
        "SELECT id,sender,action,body,created_at FROM support_event
        WHERE case_id=$1 AND ($2::integer IS NULL OR id<$2) ORDER BY id DESC LIMIT $3",
        vec![id.into(), before.into(), (PAGE_SIZE as i64 + 1).into()],
    ))
    .all(&tx)
    .await?;
    let mut events = page(rows, |row| row.id);
    events.items.reverse();
    let suggestion = tx
        .query_one(sql(
            "SELECT topic_id FROM support_guidance WHERE case_id=$1",
            vec![id.into()],
        ))
        .await?;
    let guidance = if let Some(row) = suggestion {
        let topic_id: Option<String> = row.try_get("", "topic_id")?;
        Some(Guidance {
            topic: super::TOPICS
                .iter()
                .find(|t| Some(t.id) == topic_id.as_deref()),
        })
    } else {
        None
    };
    tx.commit().await?;
    Ok(Details {
        case,
        events,
        guidance,
    })
}

#[derive(FromQueryResult)]
struct Receipt {
    action: String,
    body: String,
    sender: String,
    base_version: i32,
}
async fn receipt(
    tx: &DatabaseTransaction,
    case_id: i32,
    uid: i32,
    key: &str,
) -> Result<Option<Receipt>> {
    Ok(Receipt::find_by_statement(sql(
        "SELECT action,body,sender,base_version FROM support_event
        WHERE case_id=$1 AND actor_id=$2 AND request_id=$3",
        vec![case_id.into(), uid.into(), key.into()],
    ))
    .one(tx)
    .await?)
}

struct Entry<'a> {
    case_id: i32,
    uid: i32,
    desk: Desk,
    action: &'a str,
    body: &'a str,
    key: &'a str,
    version: i32,
}
impl Entry<'_> {
    fn matches(&self, prior: &Receipt) -> bool {
        prior.action == self.action
            && prior.body == self.body
            && prior.sender == self.desk.sender()
            && prior.base_version == self.version
    }
    async fn save(&self, tx: &DatabaseTransaction) -> Result<()> {
        tx.execute(sql("INSERT INTO support_event (case_id,actor_id,sender,action,body,request_id,base_version)
            VALUES ($1,$2,$3,$4,$5,$6,$7)", vec![self.case_id.into(),self.uid.into(),self.desk.sender().into(),
            self.action.into(),self.body.into(),self.key.into(),self.version.into()])).await?;
        Ok(())
    }
}

const MAX_OPEN_CASES_PER_USER: i64 = 5;
const MAX_CASES_PER_USER_24H: i64 = 10;

pub(crate) async fn open(
    db: &DatabaseConnection,
    uid: i32,
    p: Opening,
    enforce_limits: bool,
) -> Result<Case> {
    ensure_schema(db).await?;
    let tx = db.begin().await?;
    let existing = Case::find_by_statement(sql(
        format!("SELECT {FIELDS} FROM support_case WHERE owner_id=$1 AND opening_id=$2"),
        vec![uid.into(), p.request_id.clone().into()],
    ))
    .one(&tx)
    .await?;
    if existing.is_none() && enforce_limits {
        if let Some(row) = tx
            .query_one(sql(
                "SELECT COUNT(*)::bigint AS cnt FROM support_case \
                 WHERE owner_id=$1 AND status != 'resolved'",
                vec![uid.into()],
            ))
            .await?
        {
            let open_cnt: i64 = row.try_get("", "cnt")?;
            if open_cnt >= MAX_OPEN_CASES_PER_USER {
                tx.commit().await?;
                return Err(Failure(
                    axum::http::StatusCode::TOO_MANY_REQUESTS,
                    "未处理工单已达上限（最多 5 条），请等待处理或关闭旧工单后再提交",
                ));
            }
        }
        if let Some(row) = tx
            .query_one(sql(
                "SELECT COUNT(*)::bigint AS cnt FROM support_event \
                 WHERE actor_id=$1 AND sender='customer' \
                 AND action IN ('open_question', 'open_ticket') \
                 AND created_at >= clock_timestamp() - interval '24 hours'",
                vec![uid.into()],
            ))
            .await?
        {
            let daily_cnt: i64 = row.try_get("", "cnt")?;
            if daily_cnt >= MAX_CASES_PER_USER_24H {
                tx.commit().await?;
                return Err(Failure(
                    axum::http::StatusCode::TOO_MANY_REQUESTS,
                    "24 小时内提交工单次数已达上限（10 次），请稍后再试",
                ));
            }
        }
    }
    let row = if existing.is_some() {
        None
    } else {
        Case::find_by_statement(sql(
            format!(
                "INSERT INTO support_case (owner_id,opening_id,kind,category,subject)
            VALUES ($1,$2,$3,$4,$5) ON CONFLICT (owner_id,opening_id) DO NOTHING RETURNING {FIELDS}"
            ),
            vec![
                uid.into(),
                p.request_id.clone().into(),
                p.kind.clone().into(),
                p.category.clone().into(),
                p.subject.clone().into(),
            ],
        ))
        .one(&tx)
        .await?
    };
    let created = row.is_some();
    let case = match row.or(existing) {
        Some(case) => case,
        None => Case::find_by_statement(sql(
            format!("SELECT {FIELDS} FROM support_case WHERE owner_id=$1 AND opening_id=$2"),
            vec![uid.into(), p.request_id.clone().into()],
        ))
        .one(&tx)
        .await?
        .ok_or_else(missing)?,
    };
    let evt = Entry {
        case_id: case.id,
        uid,
        desk: Desk::Customer,
        action: if p.kind == "question" {
            "open_question"
        } else {
            "open_ticket"
        },
        body: &p.body,
        key: &p.request_id,
        version: 0,
    };
    if created {
        evt.save(&tx).await?;
    } else if case.subject != p.subject
        || case.category != p.category
        || !receipt(&tx, case.id, uid, &p.request_id)
            .await?
            .is_some_and(|r| evt.matches(&r))
    {
        return Err(conflict());
    }
    tx.commit().await?;
    Ok(case)
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn open_resolved(
    db: &DatabaseConnection,
    uid: i32,
    category: Option<String>,
    subject: String,
    body: String,
    rating: Option<i16>,
    rating_comment: Option<String>,
    request_id: String,
) -> Result<Case> {
    ensure_schema(db).await?;
    let tx = db.begin().await?;
    let row = Case::find_by_statement(sql(
        format!(
            "INSERT INTO support_case (owner_id,opening_id,kind,category,subject,status,rating,rating_comment,rated_at)
        VALUES ($1,$2,'question',$3,$4,'resolved',$5,$6,CASE WHEN $5::smallint IS NOT NULL THEN clock_timestamp() ELSE NULL END)
        ON CONFLICT (owner_id,opening_id) DO NOTHING RETURNING {FIELDS}"
        ),
        vec![
            uid.into(),
            request_id.clone().into(),
            category.clone().into(),
            subject.clone().into(),
            rating.into(),
            rating_comment.clone().into(),
        ],
    ))
    .one(&tx)
    .await?;
    let created = row.is_some();
    let case = match row {
        Some(case) => case,
        None => Case::find_by_statement(sql(
            format!("SELECT {FIELDS} FROM support_case WHERE owner_id=$1 AND opening_id=$2"),
            vec![uid.into(), request_id.clone().into()],
        ))
        .one(&tx)
        .await?
        .ok_or_else(missing)?,
    };
    let open_evt = Entry {
        case_id: case.id,
        uid,
        desk: Desk::Customer,
        action: "open_question",
        body: &body,
        key: &request_id,
        version: 0,
    };
    if created {
        open_evt.save(&tx).await?;
        let resolve_body = match (rating, rating_comment.as_deref()) {
            (Some(score), Some(note)) => format!("评分 {score}/5：{note}"),
            (Some(score), None) => format!("评分 {score}/5"),
            _ => String::new(),
        };
        let resolve_key = uuid::Uuid::new_v4().to_string();
        let resolve_evt = Entry {
            case_id: case.id,
            uid,
            desk: Desk::Customer,
            action: "resolve",
            body: &resolve_body,
            key: &resolve_key,
            version: 1,
        };
        resolve_evt.save(&tx).await?;
    } else if case.subject != subject
        || !receipt(&tx, case.id, uid, &request_id)
            .await?
            .is_some_and(|r| open_evt.matches(&r))
    {
        return Err(conflict());
    }
    tx.commit().await?;
    Ok(case)
}

pub(crate) async fn change(
    db: &DatabaseConnection,
    uid: i32,
    desk: Desk,
    id: i32,
    p: Change,
) -> Result<Case> {
    ensure_schema(db).await?;
    let tx = db.begin().await?;
    let case = locked(&tx, uid, desk, id, true).await?;
    let evt = Entry {
        case_id: id,
        uid,
        desk,
        action: &p.action,
        body: &p.body,
        key: &p.request_id,
        version: p.version,
    };
    if let Some(prior) = receipt(&tx, id, uid, &p.request_id).await? {
        if !evt.matches(&prior) {
            return Err(conflict());
        }
        tx.commit().await?;
        return Ok(case);
    }
    if p.version != case.version {
        return Err(conflict());
    }
    let next = match p.action.as_str() {
        "rate" if !desk.staff() && case.status == "resolved" && p.rating.is_some() => {
            Case::find_by_statement(sql(
                format!(
                    "UPDATE support_case SET rating=$2,rating_comment=$3,rated_at=clock_timestamp(),
                version=version+1,updated_at=clock_timestamp() WHERE id=$1 RETURNING {FIELDS}"
                ),
                vec![id.into(), p.rating.into(), p.rating_comment.clone().into()],
            ))
            .one(&tx)
            .await?
            .ok_or_else(missing)?
        }
        "resolve" if case.status != "resolved" && !desk.staff() && p.rating.is_some() => {
            Case::find_by_statement(sql(
                format!(
                    "UPDATE support_case SET status='resolved',rating=$2,rating_comment=$3,
                rated_at=clock_timestamp(),version=version+1,updated_at=clock_timestamp()
                WHERE id=$1 RETURNING {FIELDS}"
                ),
                vec![id.into(), p.rating.into(), p.rating_comment.clone().into()],
            ))
            .one(&tx)
            .await?
            .ok_or_else(missing)?
        }
        _ => {
            let (kind, status) = match p.action.as_str() {
                "reply" if case.status != "resolved" => (
                    if desk.staff() {
                        "ticket"
                    } else {
                        case.kind.as_str()
                    },
                    if desk.staff() {
                        "waiting_user"
                    } else {
                        "waiting_staff"
                    },
                ),
                "escalate" if case.kind == "question" && case.status != "resolved" => {
                    ("ticket", "waiting_staff")
                }
                "resolve" if case.status != "resolved" => (case.kind.as_str(), "resolved"),
                "reopen" if case.status == "resolved" => (case.kind.as_str(), "waiting_staff"),
                _ => {
                    return Err(Failure(
                        axum::http::StatusCode::CONFLICT,
                        "当前状态无法执行该操作，请刷新记录",
                    ))
                }
            };
            Case::find_by_statement(sql(
                format!(
                    "UPDATE support_case SET kind=$2,status=$3,version=version+1,
                updated_at=clock_timestamp() WHERE id=$1 RETURNING {FIELDS}"
                ),
                vec![id.into(), kind.into(), status.into()],
            ))
            .one(&tx)
            .await?
            .ok_or_else(missing)?
        }
    };
    evt.save(&tx).await?;
    tx.commit().await?;
    Ok(next)
}

pub(crate) struct EscalationOpenInput {
    pub conversation_id: i32,
    pub source_trace_id: Option<String>,
    pub category: String,
    pub subject: String,
    pub body: String,
    pub escalation_mode: String,
    pub request_id: String,
}

pub(crate) enum EscalationOpenOutcome {
    Created(Box<Case>),
    ActiveConflict(i32),
    DailyQuotaExceeded,
    RejectionCooldown,
}

#[derive(FromQueryResult, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PendingEscalationReceipt {
    pub case_id: i32,
    pub category: Option<String>,
    pub subject: String,
    pub status: String,
    pub staff_action: Option<String>,
    pub staff_note: Option<String>,
    pub updated_at: DateTime<Utc>,
}

const MAX_ESCALATIONS_PER_USER_24H: i64 = 3;

pub(crate) async fn open_escalation(
    db: &DatabaseConnection,
    uid: i32,
    input: EscalationOpenInput,
) -> Result<EscalationOpenOutcome> {
    ensure_schema(db).await?;
    let tx = db.begin().await?;

    // Layer 2: At most 1 active pending async_chat escalation per conversation.
    if let Some(row) = tx
        .query_one(sql(
            "SELECT id FROM support_case \
             WHERE owner_id=$1 AND conversation_id=$2 \
             AND escalation_mode='async_chat' AND status='waiting_staff' \
             AND (expires_at IS NULL OR expires_at > clock_timestamp()) \
             ORDER BY id DESC LIMIT 1 FOR UPDATE",
            vec![uid.into(), input.conversation_id.into()],
        ))
        .await?
    {
        let existing_id: i32 = row.try_get("", "id")?;
        tx.commit().await?;
        return Ok(EscalationOpenOutcome::ActiveConflict(existing_id));
    }

    // Layer 3a: At most 3 escalations per user in rolling 24h window.
    if let Some(row) = tx
        .query_one(sql(
            "SELECT COUNT(*)::bigint AS cnt FROM support_case \
             WHERE owner_id=$1 AND conversation_id IS NOT NULL \
             AND updated_at >= clock_timestamp() - interval '24 hours' \
             AND (escalation_mode='async_chat' OR source_trace_id IS NOT NULL)",
            vec![uid.into()],
        ))
        .await?
    {
        let cnt: i64 = row.try_get("", "cnt")?;
        if cnt >= MAX_ESCALATIONS_PER_USER_24H {
            tx.commit().await?;
            return Ok(EscalationOpenOutcome::DailyQuotaExceeded);
        }
    }

    // Layer 3b: 2-hour cooldown after a rejected async_chat escalation.
    if tx
        .query_one(sql(
            "SELECT c.id FROM support_case c \
             JOIN support_event e ON e.case_id = c.id \
             WHERE c.owner_id=$1 AND c.escalation_mode='async_chat' \
             AND e.sender='staff' AND e.body LIKE '已驳回%' \
             AND e.created_at >= clock_timestamp() - interval '2 hours' \
             LIMIT 1",
            vec![uid.into()],
        ))
        .await?
        .is_some()
    {
        tx.commit().await?;
        return Ok(EscalationOpenOutcome::RejectionCooldown);
    }

    let case = Case::find_by_statement(sql(
        format!(
            "INSERT INTO support_case \
             (owner_id, opening_id, kind, category, subject, conversation_id, source_trace_id, escalation_mode, expires_at) \
             VALUES ($1, $2, 'ticket', $3, $4, $5, $6, $7, clock_timestamp() + interval '24 hours') \
             RETURNING {FIELDS}"
        ),
        vec![
            uid.into(),
            input.request_id.clone().into(),
            Some(input.category).into(),
            input.subject.into(),
            Some(input.conversation_id).into(),
            input.source_trace_id.into(),
            input.escalation_mode.into(),
        ],
    ))
    .one(&tx)
    .await?
    .ok_or_else(missing)?;

    let evt = Entry {
        case_id: case.id,
        uid,
        desk: Desk::Customer,
        action: "open_ticket",
        body: &input.body,
        key: &input.request_id,
        version: 0,
    };
    evt.save(&tx).await?;
    tx.commit().await?;
    Ok(EscalationOpenOutcome::Created(Box::new(case)))
}

pub(crate) async fn list_pending_injection(
    db: &DatabaseConnection,
    owner_id: i32,
    conversation_id: i32,
) -> Result<Vec<PendingEscalationReceipt>> {
    ensure_schema(db).await?;
    let rows = PendingEscalationReceipt::find_by_statement(sql(
        "SELECT c.id AS case_id, c.category, c.subject, c.status, c.updated_at, \
                ev.action AS staff_action, ev.body AS staff_note \
         FROM support_case c \
         LEFT JOIN LATERAL ( \
             SELECT action, body FROM support_event \
             WHERE case_id = c.id AND sender = 'staff' \
             ORDER BY id DESC LIMIT 1 \
         ) ev ON TRUE \
         WHERE c.owner_id = $1 \
           AND c.conversation_id = $2 \
           AND c.escalation_mode = 'async_chat' \
           AND c.context_injected_at IS NULL \
           AND c.status IN ('resolved', 'waiting_user') \
           AND (c.expires_at IS NULL OR c.expires_at > clock_timestamp()) \
         ORDER BY c.updated_at DESC \
         LIMIT 3",
        vec![owner_id.into(), conversation_id.into()],
    ))
    .all(db)
    .await?;
    Ok(rows)
}

pub(crate) async fn mark_injected(
    db: &DatabaseConnection,
    owner_id: i32,
    conversation_id: i32,
    case_ids: &[i32],
) -> Result<u64> {
    if case_ids.is_empty() {
        return Ok(0);
    }
    ensure_schema(db).await?;
    let mut updated = 0u64;
    for &cid in case_ids.iter().take(10) {
        if cid <= 0 {
            continue;
        }
        let res = db
            .execute(sql(
                "UPDATE support_case SET context_injected_at = clock_timestamp() \
                 WHERE id = $1 AND owner_id = $2 AND conversation_id = $3 \
                   AND escalation_mode = 'async_chat' AND context_injected_at IS NULL",
                vec![cid.into(), owner_id.into(), conversation_id.into()],
            ))
            .await?;
        updated += res.rows_affected();
    }
    Ok(updated)
}

#[derive(FromQueryResult, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PendingPretriageCase {
    pub case_id: i32,
    pub owner_id: i32,
    pub conversation_id: Option<i32>,
    pub category: Option<String>,
    pub subject: String,
    pub body: String,
    pub version: i32,
    pub updated_at: DateTime<Utc>,
    pub expires_at: Option<DateTime<Utc>>,
    pub owner_role: String,
    pub owner_active: bool,
    pub owner_chat_quota_used: i32,
    pub owner_recent_rejections_30d: i64,
    pub owner_prior_auto_approvals_30d: i64,
}

#[derive(FromQueryResult)]
struct ExpiredRow {
    id: i32,
    owner_id: i32,
    subject: String,
    version: i32,
}

pub(crate) async fn expire_stale_escalations(
    db: &DatabaseConnection,
) -> Result<Vec<(i32, i32, String)>> {
    ensure_schema(db).await?;
    let tx = db.begin().await?;
    let rows = ExpiredRow::find_by_statement(sql(
        "SELECT id, owner_id, subject, version FROM support_case \
         WHERE escalation_mode = 'async_chat' \
           AND status = 'waiting_staff' \
           AND expires_at IS NOT NULL \
           AND expires_at <= clock_timestamp() \
         ORDER BY expires_at ASC \
         LIMIT 50 \
         FOR UPDATE SKIP LOCKED",
        vec![],
    ))
    .all(&tx)
    .await?;

    let mut expired = Vec::with_capacity(rows.len());
    for row in rows {
        tx.execute(sql(
            "UPDATE support_case \
             SET escalation_mode = 'manual', version = version + 1, updated_at = clock_timestamp() \
             WHERE id = $1",
            vec![row.id.into()],
        ))
        .await?;
        let key = format!("expire-stale-{}-v{}", row.id, row.version);
        let evt = Entry {
            case_id: row.id,
            uid: 0,
            desk: Desk::Staff,
            action: "reply",
            body: "实时协作挂起窗口（24 小时）已到期，本申请已自动转为常规工单继续跟进，处理结果将通过站内通知送达。",
            key: &key,
            version: row.version + 1,
        };
        evt.save(&tx).await?;
        expired.push((row.id, row.owner_id, row.subject));
    }
    tx.commit().await?;
    Ok(expired)
}

pub(crate) async fn list_pending_pretriage(
    db: &DatabaseConnection,
) -> Result<Vec<PendingPretriageCase>> {
    ensure_schema(db).await?;
    let rows = PendingPretriageCase::find_by_statement(sql(
        "SELECT c.id AS case_id, c.owner_id, c.conversation_id, c.category, c.subject, \
                COALESCE(open_ev.body, '') AS body, c.version, c.updated_at, c.expires_at, \
                u.role AS owner_role, \
                (u.status = 0 AND (u.muted_until IS NULL OR u.muted_until <= NOW())) AS owner_active, \
                u.chat_quota_used AS owner_chat_quota_used, \
                (SELECT COUNT(*)::bigint FROM support_case sc \
                 JOIN support_event se ON se.case_id = sc.id \
                 WHERE sc.owner_id = c.owner_id \
                   AND se.sender = 'staff' AND se.body LIKE '已驳回%' \
                   AND se.created_at >= clock_timestamp() - interval '30 days') AS owner_recent_rejections_30d, \
                (SELECT COUNT(*)::bigint FROM support_case sc \
                 JOIN support_event se ON se.case_id = sc.id \
                 WHERE sc.owner_id = c.owner_id \
                   AND se.sender = 'staff' AND se.body LIKE '自动预审通过%' \
                   AND se.created_at >= clock_timestamp() - interval '30 days') AS owner_prior_auto_approvals_30d \
         FROM support_case c \
         JOIN \"user\" u ON u.id = c.owner_id \
         LEFT JOIN LATERAL ( \
             SELECT body FROM support_event \
             WHERE case_id = c.id AND sender = 'customer' \
             ORDER BY id ASC LIMIT 1 \
         ) open_ev ON TRUE \
         WHERE c.escalation_mode = 'async_chat' \
           AND c.status = 'waiting_staff' \
           AND (c.expires_at IS NULL OR c.expires_at > clock_timestamp()) \
         ORDER BY c.id ASC \
         LIMIT 20",
        vec![],
    ))
    .all(db)
    .await?;
    Ok(rows)
}

pub(crate) async fn auto_approve_pretriage(
    db: &DatabaseConnection,
    case_id: i32,
    expected_version: i32,
    note: &str,
) -> Result<Case> {
    ensure_schema(db).await?;
    let tx = db.begin().await?;
    let Some(case) = Case::find_by_statement(sql(
        format!("SELECT {FIELDS} FROM support_case WHERE id=$1 FOR UPDATE"),
        vec![case_id.into()],
    ))
    .one(&tx)
    .await?
    else {
        return Err(missing());
    };
    if case.version != expected_version
        || case.escalation_mode != "async_chat"
        || case.status != "waiting_staff"
    {
        return Err(conflict());
    }
    if case.expires_at.is_some_and(|ts| ts <= Utc::now()) {
        return Err(conflict());
    }
    if case.category.as_deref() != Some("quota_adjust") {
        return Err(Failure(
            axum::http::StatusCode::FORBIDDEN,
            "该分类不在自动预审白名单内",
        ));
    }
    let next = Case::find_by_statement(sql(
        format!(
            "UPDATE support_case SET status='resolved', version=version+1, \
             updated_at=clock_timestamp() WHERE id=$1 RETURNING {FIELDS}"
        ),
        vec![case_id.into()],
    ))
    .one(&tx)
    .await?
    .ok_or_else(missing)?;

    let body = format!("自动预审通过：{note}");
    let key = format!("pretriage-approve-{case_id}-v{}", next.version);
    let evt = Entry {
        case_id,
        uid: 0,
        desk: Desk::Staff,
        action: "resolve",
        body: &body,
        key: &key,
        version: next.version,
    };
    evt.save(&tx).await?;
    tx.commit().await?;
    Ok(next)
}
