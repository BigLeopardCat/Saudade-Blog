//! Human approval owns paid generation and acceptance; Agent proposes only immutable jobs.
mod acceptance;
pub mod chat;
pub(crate) mod errors;
pub mod events;
mod history;
mod jobs;
#[cfg(test)]
mod lifecycle_tests;
mod provider;
mod references;
mod result_storage;
pub mod revisions;
mod settings;
pub mod tasks;
#[cfg(test)]
mod tests;
mod transport;

use crate::{routes::AppState, utils::ApiResponse};
use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use sea_orm::{ConnectionTrait, DatabaseBackend, DbErr, FromQueryResult, Statement, Value};
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use sha2::{Digest, Sha256};
use std::sync::Arc;

fn error(message: impl Into<String>) -> DbErr {
    DbErr::Custom(message.into())
}
fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
fn stmt(sql: impl Into<String>, args: Vec<Value>) -> Statement {
    Statement::from_sql_and_values(DatabaseBackend::Postgres, sql, args)
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Draft {
    pub prompt: String,
    pub model: String,
    pub size: String,
    pub quality: String,
    #[serde(default)]
    pub reference_ids: Vec<i32>,
    #[serde(default)]
    pub conversation_id: Option<i32>,
    #[serde(default)]
    pub conversation_reference_ids: Vec<String>,
}
impl Draft {
    fn validate(&self, models: &[String]) -> Result<(), DbErr> {
        if self.prompt.trim().is_empty()
            || self.prompt.chars().count() > 32000
            || !models.contains(&self.model)
            || !["1024x1024", "1536x1024", "1024x1536"].contains(&self.size.as_str())
            || !["low", "medium", "high", "auto"].contains(&self.quality.as_str())
            || self.reference_ids.len() + self.conversation_reference_ids.len() > 4
            || (!self.conversation_reference_ids.is_empty() && self.conversation_id.is_none())
            || self.conversation_reference_ids.iter().any(|id| {
                !id.strip_prefix("img_").is_some_and(|hash| {
                    hash.len() == 64
                        && hash
                            .bytes()
                            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
                })
            })
            || self
                .conversation_reference_ids
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
                != self.conversation_reference_ids.len()
            || self.reference_ids.iter().any(|id| *id <= 0)
            || self
                .reference_ids
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
                != self.reference_ids.len()
        {
            return Err(error("请核对提示词、模型、尺寸、质量和参考图片"));
        }
        Ok(())
    }
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum ReferenceSource {
    Gallery {
        #[serde(rename = "imageId")]
        image_id: i32,
    },
    Conversation {
        #[serde(rename = "conversationImageId")]
        image_id: String,
    },
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reference {
    #[serde(flatten)]
    pub source: ReferenceSource,
    pub name: String,
    pub digest: String,
    #[serde(default)]
    pub preview_url: String,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub provider: String,
    pub prompt: String,
    pub model: String,
    pub size: String,
    pub quality: String,
    pub references: Vec<Reference>,
}
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub request: Option<Request>,
    pub request_hash: String,
    pub status: String,
    pub preview_url: Option<String>,
    pub output_hash: Option<String>,
    pub image_id: Option<i32>,
    pub image_removed: bool,
    pub error: Option<String>,
    pub usage: Option<JsonValue>,
    pub created_at: String,
    pub retry_of: Option<String>,
    pub retry_source_status: Option<String>,
    pub conversation_id: Option<i32>,
    pub event_version: String,
    pub save_storage: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Approval {
    pub version: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Acceptance {
    pub version: String,
    #[serde(default = "local_storage")]
    pub storage: crate::routes::gallery::storage::Kind,
}
fn local_storage() -> crate::routes::gallery::storage::Kind {
    crate::routes::gallery::storage::Kind::Local
}

fn response<T: Default>(result: Result<T, DbErr>) -> Json<ApiResponse<T>> {
    match result {
        Ok(v) => Json(ApiResponse::success(v)),
        Err(e) => {
            tracing::warn!(error=%e,"image generation operation failed");
            Json(ApiResponse::error(
                "生图请求无效、服务未配置或任务已变化，请刷新后核对",
            ))
        }
    }
}

pub async fn options() -> Json<ApiResponse<settings::Options>> {
    let value = match settings::Settings::load() {
        Ok(s) => settings::Options {
            configured: true,
            default_model: s.models[0].clone(),
            models: s.models,
        },
        Err(_) => settings::Options::default(),
    };
    Json(ApiResponse::success(value))
}
pub async fn create(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(input): Json<Draft>,
) -> Json<ApiResponse<Job>> {
    response(
        async {
            let uid = crate::routes::gallery::actor(&state, &headers).await?;
            jobs::create(
                &state,
                uid,
                input,
                if crate::auth_jwt::claims_from_headers(&headers)
                    .is_some_and(|claims| claims.aud.as_deref() == Some("blog-tools"))
                {
                    "agent"
                } else {
                    "dashboard"
                },
            )
            .await
        }
        .await,
    )
}
pub async fn detail(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Json<ApiResponse<Job>> {
    response(
        async {
            let uid = crate::routes::gallery::actor(&state, &headers).await?;
            jobs::read(&state, uid, &id).await
        }
        .await,
    )
}
#[derive(Default, Serialize, FromQueryResult)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: String,
    pub title: String,
    pub status: String,
}
pub async fn list(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
) -> Json<ApiResponse<Vec<Summary>>> {
    response(async {
        let uid=crate::routes::gallery::actor(&state,&headers).await?;
        Summary::find_by_statement(stmt(format!("SELECT id::text AS id,left(request->>'prompt',80) AS title,{} AS status FROM image_generation WHERE owner_id=$1 ORDER BY created_at DESC LIMIT 30", jobs::STATUS),vec![uid.into()])).all(&state.db).await
    }.await)
}
pub async fn approve(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<Approval>,
) -> Json<ApiResponse<Job>> {
    response(
        async {
            let uid = crate::routes::gallery::actor(&state, &headers).await?;
            jobs::approve(state, uid, &id, input).await
        }
        .await,
    )
}
pub async fn accept(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(input): Json<Acceptance>,
) -> Result<Json<ApiResponse<Job>>, errors::JobError> {
    let uid = crate::routes::gallery::actor(&state, &headers)
        .await
        .map_err(|_| errors::JobError::Unauthorized)?;
    Ok(Json(ApiResponse::success(
        jobs::accept(&state, uid, &id, input).await?,
    )))
}

pub async fn remove(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<ApiResponse<()>>, errors::JobError> {
    let uid = crate::routes::gallery::actor(&state, &headers)
        .await
        .map_err(|_| errors::JobError::Unauthorized)?;
    history::remove(&state, uid, &id).await?;
    Ok(Json(ApiResponse::success(())))
}

pub async fn retry(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Result<Json<ApiResponse<Job>>, errors::JobError> {
    let uid = crate::routes::gallery::actor(&state, &headers)
        .await
        .map_err(|_| errors::JobError::Unauthorized)?;
    let settings =
        settings::Settings::load().map_err(|_| errors::JobError::Invalid("生图服务配置不可用"))?;
    Ok(Json(ApiResponse::success(
        history::retry(&state, uid, &id, &settings).await?,
    )))
}

pub async fn reject(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Json<ApiResponse<Job>> {
    response(
        async {
            let uid = crate::routes::gallery::actor(&state, &headers).await?;
            jobs::reject(&state, uid, &id).await
        }
        .await,
    )
}

#[derive(Serialize, Deserialize)]
struct PreviewClaims {
    sub: String,
    aud: String,
    job: String,
    slot: i16,
    digest: String,
    exp: usize,
}
fn preview_url(uid: i32, id: &str, slot: i16, digest: &str) -> Result<String, DbErr> {
    let key = std::env::var("JWT_SECRET").map_err(|_| error("preview signing unavailable"))?;
    if key.is_empty() {
        return Err(error("preview signing unavailable"));
    }
    let claims = PreviewClaims {
        sub: uid.to_string(),
        aud: "gallery-image-preview".into(),
        job: id.into(),
        slot,
        digest: digest.into(),
        exp: (chrono::Utc::now().timestamp() + 900) as usize,
    };
    let token = jsonwebtoken::encode(
        &jsonwebtoken::Header::default(),
        &claims,
        &jsonwebtoken::EncodingKey::from_secret(key.as_bytes()),
    )
    .map_err(|_| error("preview signing failed"))?;
    Ok(format!(
        "/api/public/image-generation/{id}/preview?token={token}"
    ))
}
fn decode_preview(token: &str, key: &str) -> Result<PreviewClaims, ()> {
    let mut validation = jsonwebtoken::Validation::default();
    validation.set_audience(&["gallery-image-preview"]);
    jsonwebtoken::decode::<PreviewClaims>(
        token,
        &jsonwebtoken::DecodingKey::from_secret(key.as_bytes()),
        &validation,
    )
    .map(|data| data.claims)
    .map_err(|_| ())
}
#[derive(Deserialize)]
pub struct PreviewQuery {
    token: String,
}
pub async fn preview(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Query(q): Query<PreviewQuery>,
) -> impl IntoResponse {
    let read=async {
        let key=std::env::var("JWT_SECRET").map_err(|_|())?;
        if key.is_empty(){return Err(());}
        let claims=decode_preview(&q.token,&key)?;
        if claims.job!=id{return Err(());}
        let uid=claims.sub.parse::<i32>().map_err(|_|())?;
        let query=if claims.slot<0 {
            stmt("SELECT output AS bytes,'image/png' AS mime FROM image_generation WHERE id::text=$1 AND owner_id=$2 AND output_hash=$3 AND status IN ('review','saving')",vec![id.into(),uid.into(),claims.digest.clone().into()])
        }else{
            stmt("SELECT r.bytes,r.mime FROM image_generation_reference r JOIN image_generation j ON j.id=r.job_id WHERE j.id::text=$1 AND j.owner_id=$2 AND r.ordinal=$3 AND j.status IN ('pending','generating','review','saving')",vec![id.into(),uid.into(),claims.slot.into()])
        };
        let row=state.db.query_one(query).await.map_err(|_|())?.ok_or(())?;
        let bytes:Vec<u8>=row.try_get("","bytes").map_err(|_|())?;
        if digest(&bytes)!=claims.digest{return Err(());}
        let mime:String=row.try_get("","mime").map_err(|_|())?;
        Ok((mime,bytes))
    }.await;
    match read {
        Ok((mime, bytes)) => (
            [
                (header::CONTENT_TYPE, mime),
                (header::CACHE_CONTROL, "private, no-store".into()),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff".into()),
            ],
            bytes,
        )
            .into_response(),
        Err(()) => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Default, Serialize, FromQueryResult)]
#[serde(rename_all = "camelCase")]
pub struct ArticleContext {
    pub title: String,
    pub description: String,
    pub content: String,
}
pub async fn article_context(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i32>,
) -> Json<ApiResponse<ArticleContext>> {
    response(ArticleContext::find_by_statement(stmt("SELECT title,COALESCE(description,'') AS description,left(content,12000) AS content FROM note WHERE id=$1",vec![id.into()])).one(&state.db).await.and_then(|row|row.ok_or_else(||error("article missing"))))
}

static STOPPING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn stop_accepting() {
    STOPPING.store(true, std::sync::atomic::Ordering::SeqCst);
}
