//! Per-user chat sidebar preferences and HITL tool approval policy (`/api/v1/me/chat-preferences`).
//!
//! Security boundary:
//! - Deliberately excluded from Agent delegation whitelists so the LLM can never self-modify
//!   its own approval settings via prompt injection.
//! - Immutable high-blast-radius tools (`IMMUTABLE_CONFIRM_TOOLS`) are server-side locked and
//!   can never be persisted or forwarded as `auto`.

use axum::{Json, extract::State, http::HeaderMap, response::Response};
use sea_orm::{ConnectionTrait, DatabaseBackend, DatabaseConnection, FromQueryResult, Statement};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

use crate::routes::AppState;

use super::{
    auth::{Actor, require_user},
    envelope,
};

#[derive(Clone, Copy)]
struct ToolPolicySpec {
    name: &'static str,
    label: &'static str,
    group: &'static str,
    description: &'static str,
    base_tier: u8,
    admin_only: bool,
    locked: bool,
}

const TOOL_CATALOG: &[ToolPolicySpec] = &[
    // Personal tools (all logged-in users)
    ToolPolicySpec {
        name: "my_action",
        label: "个人日常操作",
        group: "personal",
        description: "文章收藏、通知/私信已读与重要标记、钓鱼/鱼饵等可逆操作",
        base_tier: 1,
        admin_only: false,
        locked: false,
    },
    ToolPolicySpec {
        name: "my_support",
        label: "客服工单与反馈",
        group: "personal",
        description: "创建或补充客服工单、提交站内反馈",
        base_tier: 1,
        admin_only: false,
        locked: false,
    },
    ToolPolicySpec {
        name: "request_operator_decision",
        label: "向站长发起审批申请",
        group: "personal",
        description: "将需人工裁决的诉求异步提交给站长处理",
        base_tier: 1,
        admin_only: false,
        locked: false,
    },
    ToolPolicySpec {
        name: "my_delete_notifications",
        label: "删除本人通知",
        group: "personal",
        description: "批量清理自己收件箱中的站点通知（如巡检告警）",
        base_tier: 2,
        admin_only: false,
        locked: false,
    },
    ToolPolicySpec {
        name: "my_delete_messages",
        label: "删除本人站内信",
        group: "personal",
        description: "批量清理自己收件箱中的站内私信",
        base_tier: 2,
        admin_only: false,
        locked: false,
    },
    // Admin routine management (admin / superadmin)
    ToolPolicySpec {
        name: "admin_manage_article",
        label: "文章状态与标签",
        group: "admin_ops",
        description: "公开发布、设为私密、置顶与更新文章标签",
        base_tier: 1,
        admin_only: true,
        locked: false,
    },
    ToolPolicySpec {
        name: "admin_edit_article",
        label: "文章正文与草稿编辑",
        group: "admin_ops",
        description: "新建草稿、修改文章标题、摘要与正文内容",
        base_tier: 1,
        admin_only: true,
        locked: false,
    },
    ToolPolicySpec {
        name: "admin_manage_talk",
        label: "说说发布与编辑",
        group: "admin_ops",
        description: "发布新说说或修改已有说说内容",
        base_tier: 1,
        admin_only: true,
        locked: false,
    },
    ToolPolicySpec {
        name: "admin_moderate",
        label: "评论与河灯审核",
        group: "admin_ops",
        description: "通过或驳回待审评论与河灯留言",
        base_tier: 1,
        admin_only: true,
        locked: false,
    },
    ToolPolicySpec {
        name: "admin_manage_taxonomy",
        label: "分类与标签配色",
        group: "admin_ops",
        description: "创建或更新文章分类、标签与配色方案",
        base_tier: 1,
        admin_only: true,
        locked: false,
    },
    ToolPolicySpec {
        name: "admin_manage_todo",
        label: "后台待办管理",
        group: "admin_ops",
        description: "创建、完成、重开或调整待办事项",
        base_tier: 1,
        admin_only: true,
        locked: false,
    },
    ToolPolicySpec {
        name: "admin_manage_gallery",
        label: "图库整理与封面设置",
        group: "admin_ops",
        description: "新建目录、移动图片、更新元数据及设为文章封面",
        base_tier: 1,
        admin_only: true,
        locked: false,
    },
    ToolPolicySpec {
        name: "ops_upload_gallery_image",
        label: "上传图片到图库",
        group: "admin_ops",
        description: "将图片资源上传保存到博客图库",
        base_tier: 1,
        admin_only: true,
        locked: false,
    },
    ToolPolicySpec {
        name: "admin_manage_account",
        label: "账号通知与额度重置",
        group: "admin_ops",
        description: "向用户发送通知或重置对话额度",
        base_tier: 1,
        admin_only: true,
        locked: false,
    },
    ToolPolicySpec {
        name: "manage_schedule",
        label: "定时任务管理",
        group: "admin_ops",
        description: "创建或更新后台定时巡检与提醒任务",
        base_tier: 1,
        admin_only: true,
        locked: false,
    },
    ToolPolicySpec {
        name: "ops_memory",
        label: "运营记忆与限时口径",
        group: "admin_ops",
        description: "保存站点运营偏好、预审规则或全站限时行为口径",
        base_tier: 2,
        admin_only: true,
        locked: false,
    },
    ToolPolicySpec {
        name: "admin_image_generation",
        label: "AI 生图任务管理",
        group: "admin_ops",
        description: "管理、审阅或重试 AI 生图任务",
        base_tier: 1,
        admin_only: true,
        locked: false,
    },
    ToolPolicySpec {
        name: "iot_oled_display",
        label: "更新设备 OLED 屏幕",
        group: "personal",
        description: "向已绑定 IoT 设备的 OLED 屏幕发送展示文字",
        base_tier: 1,
        admin_only: false,
        locked: false,
    },
    ToolPolicySpec {
        name: "ops_resolve_escalation",
        label: "审批异步升级申请",
        group: "admin_ops",
        description: "批准或驳回用户发起的异步运营申请",
        base_tier: 1,
        admin_only: true,
        locked: false,
    },
    ToolPolicySpec {
        name: "admin_reply_comment",
        label: "公开回复读者评论",
        group: "admin_ops",
        description: "以站长身份在文章或河灯下公开发布回复",
        base_tier: 2,
        admin_only: true,
        locked: false,
    },
    ToolPolicySpec {
        name: "cancel_schedule",
        label: "永久取消定时任务",
        group: "admin_ops",
        description: "终止并移除已注册的后台定时任务",
        base_tier: 2,
        admin_only: true,
        locked: false,
    },
    // Immutable safety floor (locked = true, cannot be downgraded)
    ToolPolicySpec {
        name: "schedule_action",
        label: "创建定时执行动作",
        group: "safety_floor",
        description: "创建定时发公告、清理通知、发说说或公开文章任务（安全红线，始终确认）",
        base_tier: 2,
        admin_only: true,
        locked: true,
    },
    ToolPolicySpec {
        name: "admin_delete_records",
        label: "永久删除站点记录",
        group: "safety_floor",
        description: "删除文章、评论、说说、分类标签或图库图片（安全红线，始终确认）",
        base_tier: 2,
        admin_only: true,
        locked: true,
    },
    ToolPolicySpec {
        name: "admin_sanction_account",
        label: "账号风控与角色变更",
        group: "safety_floor",
        description: "冻结、禁言账号或修改权限角色（安全红线，始终确认）",
        base_tier: 2,
        admin_only: true,
        locked: true,
    },
    ToolPolicySpec {
        name: "admin_publish_announcement",
        label: "发布全站置顶公告",
        group: "safety_floor",
        description: "向全站用户广播弹窗公告（安全红线，始终确认）",
        base_tier: 2,
        admin_only: true,
        locked: true,
    },
    ToolPolicySpec {
        name: "generate_image",
        label: "调用外部 AI 绘图",
        group: "safety_floor",
        description: "消耗外部生图模型额度生成图片（安全红线，始终确认）",
        base_tier: 2,
        admin_only: true,
        locked: true,
    },
    ToolPolicySpec {
        name: "iot_send_command",
        label: "下发设备硬件指令",
        group: "safety_floor",
        description: "向物理 IoT 设备发送控制命令（安全红线，始终确认）",
        base_tier: 2,
        admin_only: false,
        locked: true,
    },
];

fn is_admin_role(role: &str) -> bool {
    matches!(role, "admin" | "superadmin")
}

fn find_tool_spec(name: &str) -> Option<&'static ToolPolicySpec> {
    TOOL_CATALOG.iter().find(|spec| spec.name == name)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApprovalPreferences {
    #[serde(default = "default_preset")]
    pub preset: String,
    #[serde(default)]
    pub overrides: BTreeMap<String, String>,
}

fn default_preset() -> String {
    "balanced".to_owned()
}

impl Default for ApprovalPreferences {
    fn default() -> Self {
        Self {
            preset: default_preset(),
            overrides: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UiPreferences {
    #[serde(default)]
    pub collapse_process: bool,
    #[serde(default = "default_true")]
    pub show_citations: bool,
    #[serde(default = "default_true")]
    pub auto_scroll: bool,
}

fn default_true() -> bool {
    true
}

impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            collapse_process: false,
            show_citations: true,
            auto_scroll: true,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChatPreferences {
    #[serde(default)]
    pub approval: ApprovalPreferences,
    #[serde(default)]
    pub ui: UiPreferences,
}

#[derive(Serialize)]
struct ApprovalCatalogItem {
    name: &'static str,
    label: &'static str,
    group: &'static str,
    description: &'static str,
    base_tier: u8,
    locked: bool,
}

fn build_catalog_for_role(role: &str) -> Vec<ApprovalCatalogItem> {
    let admin = is_admin_role(role);
    TOOL_CATALOG
        .iter()
        .filter(|spec| !spec.admin_only || admin)
        .map(|spec| ApprovalCatalogItem {
            name: spec.name,
            label: spec.label,
            group: spec.group,
            description: spec.description,
            base_tier: spec.base_tier,
            locked: spec.locked,
        })
        .collect()
}

/// Sanitize and fail-closed clamp preferences for the caller's role.
pub fn sanitize_preferences(raw: ChatPreferences, role: &str) -> ChatPreferences {
    let admin = is_admin_role(role);
    let preset = match raw.approval.preset.trim().to_ascii_lowercase().as_str() {
        "strict" => "strict".to_owned(),
        "trust" => "trust".to_owned(),
        _ => "balanced".to_owned(),
    };
    let mut overrides = BTreeMap::new();
    for (tool, mode_raw) in raw.approval.overrides {
        let Some(spec) = find_tool_spec(tool.trim()) else {
            continue;
        };
        if spec.admin_only && !admin {
            continue;
        }
        match mode_raw.trim().to_ascii_lowercase().as_str() {
            "ask" => {
                overrides.insert(spec.name.to_owned(), "ask".to_owned());
            }
            "auto" if !spec.locked => {
                overrides.insert(spec.name.to_owned(), "auto".to_owned());
            }
            _ => {}
        }
    }
    ChatPreferences {
        approval: ApprovalPreferences { preset, overrides },
        ui: raw.ui,
    }
}

pub fn sanitize_session_allow(raw: Option<&[String]>, role: &str) -> Vec<String> {
    let Some(items) = raw else {
        return Vec::new();
    };
    let admin = is_admin_role(role);
    let mut out = Vec::new();
    for item in items.iter().take(32) {
        let trimmed = item.trim();
        let Some(spec) = find_tool_spec(trimmed) else {
            continue;
        };
        if spec.locked || (spec.admin_only && !admin) {
            continue;
        }
        if !out.iter().any(|existing: &String| existing == spec.name) {
            out.push(spec.name.to_owned());
        }
    }
    out
}

#[derive(FromQueryResult)]
struct PrefsRow {
    preferences: serde_json::Value,
}

async fn fetch_stored_preferences(
    db: &DatabaseConnection,
    user_id: i32,
    role: &str,
) -> ChatPreferences {
    let stmt = Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "SELECT preferences FROM user_chat_preferences WHERE user_id = $1",
        vec![user_id.into()],
    );
    match PrefsRow::find_by_statement(stmt).one(db).await {
        Ok(Some(row)) => {
            let parsed =
                serde_json::from_value::<ChatPreferences>(row.preferences).unwrap_or_default();
            sanitize_preferences(parsed, role)
        }
        Ok(None) => ChatPreferences::default(),
        Err(err) => {
            tracing::warn!(error = %err, user_id, "failed to load user_chat_preferences; using default balanced policy");
            ChatPreferences::default()
        }
    }
}

/// Build the server-authoritative `approval_policy` JSON forwarded to Agent on `POST /v1/threads/{id}/runs`.
pub async fn load_user_approval_policy(
    db: &DatabaseConnection,
    actor: &Actor,
    session_allow: Option<&[String]>,
) -> serde_json::Value {
    let prefs = fetch_stored_preferences(db, actor.id, actor.role.as_str()).await;
    let clamped_session = sanitize_session_allow(session_allow, actor.role.as_str());
    serde_json::json!({
        "preset": prefs.approval.preset,
        "overrides": prefs.approval.overrides,
        "session_allow": clamped_session,
    })
}

/// `GET /api/v1/me/chat-preferences`
pub async fn get_preferences(State(state): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let prefs = fetch_stored_preferences(&state.db, actor.id, actor.role.as_str()).await;
    let catalog = build_catalog_for_role(actor.role.as_str());
    envelope::ok(serde_json::json!({
        "preferences": prefs,
        "approval_catalog": catalog,
        "role": actor.role,
    }))
}

/// `PUT /api/v1/me/chat-preferences`
pub async fn put_preferences(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Json(req): Json<ChatPreferences>,
) -> Response {
    let actor = match require_user(&state.db, &headers).await {
        Ok(a) => a,
        Err(resp) => return *resp,
    };
    let sanitized = sanitize_preferences(req, actor.role.as_str());
    let json_val = match serde_json::to_value(&sanitized) {
        Ok(v) => v,
        Err(_) => {
            return envelope::err(
                axum::http::StatusCode::INTERNAL_SERVER_ERROR,
                "serialize_failed",
                "偏好序列化失败",
            );
        }
    };
    let stmt = Statement::from_sql_and_values(
        DatabaseBackend::Postgres,
        "INSERT INTO user_chat_preferences (user_id, preferences, updated_at) \
         VALUES ($1, $2, now()) \
         ON CONFLICT (user_id) DO UPDATE SET preferences = EXCLUDED.preferences, updated_at = now()",
        vec![actor.id.into(), json_val.into()],
    );
    if let Err(err) = state.db.execute(stmt).await {
        tracing::error!(error = %err, user_id = actor.id, "failed to save user_chat_preferences");
        return envelope::err(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "save_preferences_failed",
            "保存对话偏好失败，请稍后重试",
        );
    }
    let catalog = build_catalog_for_role(actor.role.as_str());
    envelope::ok(serde_json::json!({
        "preferences": sanitized,
        "approval_catalog": catalog,
        "role": actor.role,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_preferences_locks_immutable_floor_and_role_scope() {
        let mut overrides = BTreeMap::new();
        overrides.insert("my_delete_notifications".to_owned(), "auto".to_owned());
        overrides.insert("admin_delete_records".to_owned(), "auto".to_owned());
        overrides.insert("admin_sanction_account".to_owned(), "auto".to_owned());
        overrides.insert("admin_manage_article".to_owned(), "auto".to_owned());
        overrides.insert("unknown_external_tool".to_owned(), "auto".to_owned());

        let input = ChatPreferences {
            approval: ApprovalPreferences {
                preset: "TRUST".to_owned(),
                overrides: overrides.clone(),
            },
            ui: UiPreferences::default(),
        };

        // Regular user: keeps my_delete_notifications=auto, drops all admin & immutable tools.
        let user_out = sanitize_preferences(input.clone(), "user");
        assert_eq!(user_out.approval.preset, "trust");
        assert_eq!(
            user_out
                .approval
                .overrides
                .get("my_delete_notifications")
                .map(String::as_str),
            Some("auto")
        );
        assert!(
            !user_out
                .approval
                .overrides
                .contains_key("admin_manage_article")
        );
        assert!(
            !user_out
                .approval
                .overrides
                .contains_key("admin_delete_records")
        );
        assert!(
            !user_out
                .approval
                .overrides
                .contains_key("unknown_external_tool")
        );

        // Superadmin: keeps admin_manage_article=auto, still refuses to relax immutable floor tools.
        let admin_out = sanitize_preferences(input, "superadmin");
        assert_eq!(
            admin_out
                .approval
                .overrides
                .get("admin_manage_article")
                .map(String::as_str),
            Some("auto")
        );
        assert!(
            !admin_out
                .approval
                .overrides
                .contains_key("admin_delete_records")
        );
        assert!(
            !admin_out
                .approval
                .overrides
                .contains_key("admin_sanction_account")
        );
    }

    #[test]
    fn sanitize_session_allow_blocks_immutable_and_unauthorized_tools() {
        let raw = vec![
            "my_delete_notifications".to_owned(),
            "admin_delete_records".to_owned(),
            "cancel_schedule".to_owned(),
            "my_delete_notifications".to_owned(),
        ];
        assert_eq!(
            sanitize_session_allow(Some(&raw), "user"),
            vec!["my_delete_notifications".to_owned()]
        );
        assert_eq!(
            sanitize_session_allow(Some(&raw), "admin"),
            vec![
                "my_delete_notifications".to_owned(),
                "cancel_schedule".to_owned(),
            ]
        );
    }
}
