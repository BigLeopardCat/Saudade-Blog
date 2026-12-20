use super::{conflict, missing, Change, Desk, Failure, Opening, Result, Window};
use chrono::{DateTime, Utc};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, FromQueryResult,
    Statement, TransactionTrait, Value,
};
use serde::Serialize;

const PAGE_SIZE: usize = 30;
const FIELDS: &str =
    "id, owner_id, kind, category, subject, status, version, updated_at, rating, rating_comment, rated_at";

static SUPPORT_CATEGORY_READY: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();

pub(crate) async fn ensure_schema(db: &DatabaseConnection) -> Result<()> {
    SUPPORT_CATEGORY_READY
        .get_or_try_init(|| async {
            db.execute(sql(
                "ALTER TABLE support_case ADD COLUMN IF NOT EXISTS category TEXT",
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
        ORDER BY id DESC LIMIT $5"
    );
    let rows = Case::find_by_statement(sql(
        query,
        vec![
            uid.into(),
            desk.staff().into(),
            w.before.into(),
            w.status.into(),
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

pub(crate) async fn open(db: &DatabaseConnection, uid: i32, p: Opening) -> Result<Case> {
    ensure_schema(db).await?;
    let tx = db.begin().await?;
    let row = Case::find_by_statement(sql(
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
    .await?;
    let created = row.is_some();
    let case = match row {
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
