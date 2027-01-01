//! Unified `/api/v1/*` router for Saudade v2 (shared by web frontend and LangGraph Agent).

#![deny(warnings)]
#![deny(clippy::all)]
#![allow(clippy::result_large_err)]

pub mod admin_automation;
pub mod admin_gallery;
pub mod admin_gallery_console;
pub mod admin_image_generation;
pub mod admin_notes;
pub mod admin_reads;
pub mod admin_search;
pub mod admin_stats;
pub mod admin_talks;
pub mod admin_writes;
pub mod auth;
pub mod chat;
pub mod chat_preferences;
pub mod domain_events;
pub mod envelope;
pub mod fishing;
pub mod idempotency;
pub mod internal_messages;
pub mod mcp_auth;
pub mod me;
pub mod public;
pub mod rag_webhook;
pub mod runs;
pub mod support;

use axum::{
    extract::DefaultBodyLimit,
    routing::{delete, get, patch, post, put},
    Router,
};
use std::sync::Arc;

use super::AppState;

pub fn router() -> Router<Arc<AppState>> {
    Router::new()
        // Public aggregated reads
        .route("/api/v1/public/articles", get(public::list_articles))
        .route("/api/v1/public/articles/{id}", get(public::get_article))
        .route("/api/v1/public/site-overview", get(public::site_overview))
        .route("/api/v1/public/support/topics", get(support::public_topics))
        .route(
            "/api/v1/public/fishing/leaderboard",
            get(fishing::public_leaderboard),
        )
        // Authenticated personal endpoints
        .route(
            "/api/v1/me/profile",
            get(me::get_profile).patch(me::update_profile),
        )
        .route(
            "/api/v1/me/chat-preferences",
            get(chat_preferences::get_preferences).put(chat_preferences::put_preferences),
        )
        .route("/api/v1/me/password", put(me::change_password))
        .route(
            "/api/v1/me/avatar",
            post(me::upload_avatar)
                .layer(DefaultBodyLimit::max(super::profile::AVATAR_MAX_BYTES * 2)),
        )
        .route("/api/v1/me/fishing", get(fishing::get_my_fishing))
        .route("/api/v1/me/fishing/cast", post(fishing::start_my_cast))
        .route("/api/v1/me/fishing/reel", post(fishing::settle_my_reel))
        .route("/api/v1/me/inbox", get(me::get_inbox))
        .route("/api/v1/me/activity", get(me::get_activity))
        .route("/api/v1/me/quota", get(me::get_quota))
        .route("/api/v1/me/quota/apply", post(me::apply_quota))
        .route(
            "/api/v1/me/support/cases",
            get(support::list_my_cases).post(support::open_my_case),
        )
        .route(
            "/api/v1/me/support/escalations",
            post(support::create_my_escalation),
        )
        .route(
            "/api/v1/me/support/attachments",
            post(support::upload_my_attachment).layer(support::attachment_body_limit()),
        )
        .route(
            "/api/v1/me/support/attachments/{name}",
            get(support::get_my_attachment),
        )
        .route("/api/v1/me/support/cases/{id}", get(support::get_my_case))
        .route(
            "/api/v1/me/support/cases/{id}/action",
            post(support::my_case_action),
        )
        .route("/api/v1/me/favorites", get(me::list_favorites))
        .route(
            "/api/v1/me/favorites/{article_id}",
            get(me::get_favorite_state)
                .post(me::add_favorite)
                .delete(me::remove_favorite),
        )
        .route(
            "/api/v1/me/notifications",
            get(me::list_notifications).delete(me::delete_notifications),
        )
        .route(
            "/api/v1/me/notifications/announcement",
            get(me::pending_announcement),
        )
        .route(
            "/api/v1/me/notifications/summary",
            get(me::get_unread_summary),
        )
        .route(
            "/api/v1/me/notifications/read",
            post(me::mark_notifications_read),
        )
        .route(
            "/api/v1/me/notifications/state",
            post(me::update_notifications_state),
        )
        .route(
            "/api/v1/me/notifications/{id}",
            get(me::get_notification_detail),
        )
        .route(
            "/api/v1/me/messages",
            get(me::list_messages)
                .post(me::send_message)
                .delete(me::delete_messages),
        )
        .route("/api/v1/me/messages/read", post(me::mark_messages_read))
        .route("/api/v1/me/messages/state", post(me::update_messages_state))
        .route(
            "/api/v1/me/messages/{id}",
            get(me::get_message_detail).delete(me::delete_message),
        )
        .route(
            "/api/v1/me/messages/drafts",
            get(me::list_drafts).post(me::save_draft),
        )
        .route("/api/v1/me/messages/drafts/{id}", delete(me::delete_draft))
        .route("/api/v1/me/talks", get(me::list_my_talks))
        .route("/api/v1/me/board", get(me::list_my_boards))
        .route("/api/v1/me/board/{id}", delete(me::delete_my_board))
        // Admin aggregated reads
        .route("/api/v1/admin/overview", get(admin_reads::overview))
        .route("/api/v1/admin/search", get(admin_search::search_all))
        .route("/api/v1/admin/diagnostics", get(admin_reads::diagnostics))
        .route("/api/v1/admin/reports", get(admin_reads::reports))
        .route(
            "/api/v1/admin/articles",
            get(admin_reads::list_articles).post(admin_writes::create_article),
        )
        .route(
            "/api/v1/admin/articles/{id}",
            get(admin_reads::get_article).patch(admin_writes::update_article),
        )
        .route("/api/v1/admin/board", get(admin_notes::list_board_admin))
        .route(
            "/api/v1/admin/comments",
            get(admin_notes::list_comments_admin),
        )
        .route(
            "/api/v1/admin/notes",
            get(admin_notes::list_notes).post(admin_notes::create_note),
        )
        .route("/api/v1/admin/notes/count", get(admin_notes::count_notes))
        .route(
            "/api/v1/admin/notes/drafts/autosave",
            post(admin_notes::autosave_note),
        )
        .route("/api/v1/admin/notes/{id}", put(admin_notes::update_note))
        .route(
            "/api/v1/admin/notes/{id}/editor",
            get(admin_notes::get_note_for_edit),
        )
        .route(
            "/api/v1/admin/moderation",
            get(admin_reads::list_moderation),
        )
        .route(
            "/api/v1/admin/quota-requests",
            get(admin_reads::list_quota_requests),
        )
        .route(
            "/api/v1/admin/support/cases",
            get(support::list_admin_cases),
        )
        .route(
            "/api/v1/admin/support/cases/{id}",
            get(support::get_admin_case),
        )
        .route("/api/v1/admin/accounts", get(admin_reads::list_accounts))
        .route("/api/v1/admin/todos", get(admin_reads::list_todos))
        .route(
            "/api/v1/admin/announcements",
            get(admin_reads::list_announcements),
        )
        .route("/api/v1/admin/gallery", get(admin_gallery::list_gallery))
        .route(
            "/api/v1/admin/gallery/images",
            get(admin_gallery_console::list_images),
        )
        .route(
            "/api/v1/admin/gallery/images/{id}",
            put(admin_gallery_console::update_image),
        )
        .route(
            "/api/v1/admin/gallery/folders",
            get(admin_gallery_console::list_folders).post(admin_gallery_console::create_folder),
        )
        .route(
            "/api/v1/admin/gallery/folders/{id}",
            delete(admin_gallery_console::delete_folder),
        )
        .route(
            "/api/v1/admin/gallery/transfers",
            get(admin_gallery_console::list_transfers)
                .post(admin_gallery_console::execute_transfer),
        )
        .route(
            "/api/v1/admin/gallery/transfers/prepare",
            post(admin_gallery_console::prepare_transfer),
        )
        .route(
            "/api/v1/admin/gallery/image-actions/prepare",
            post(admin_gallery_console::prepare_image_action).layer(DefaultBodyLimit::max(
                super::gallery::actions::MAX_BODY_BYTES,
            )),
        )
        .route(
            "/api/v1/admin/gallery/image-actions",
            post(admin_gallery_console::execute_image_action).layer(DefaultBodyLimit::max(
                super::gallery::actions::MAX_BODY_BYTES,
            )),
        )
        .route(
            "/api/v1/admin/images/r2",
            get(admin_gallery_console::r2_usage),
        )
        .route(
            "/api/v1/admin/image-generation/options",
            get(admin_image_generation::options),
        )
        .route(
            "/api/v1/admin/image-generation/articles/{id}",
            get(admin_image_generation::article_context),
        )
        .route(
            "/api/v1/admin/image-generation/jobs",
            get(admin_image_generation::list_jobs).post(admin_image_generation::create_job),
        )
        .route(
            "/api/v1/admin/image-generation/jobs/{id}",
            get(admin_image_generation::get_job).delete(admin_image_generation::delete_job),
        )
        .route(
            "/api/v1/admin/image-generation/jobs/{id}/approve",
            post(admin_image_generation::approve_job),
        )
        .route(
            "/api/v1/admin/image-generation/jobs/{id}/accept",
            post(admin_image_generation::accept_job),
        )
        .route(
            "/api/v1/admin/image-generation/jobs/{id}/reject",
            post(admin_image_generation::reject_job),
        )
        .route(
            "/api/v1/admin/image-generation/jobs/{id}/retry",
            post(admin_image_generation::retry_job),
        )
        .route(
            "/api/v1/admin/automation-results",
            post(admin_image_generation::deliver_automation_result),
        )
        .route(
            "/api/v1/admin/automation-actions",
            post(admin_automation::execute_automation_action),
        )
        .route(
            "/api/v1/admin/uploads",
            post(admin_gallery_console::upload_image).layer(DefaultBodyLimit::max(
                super::upload::IMAGE_MAX_BYTES + 64 * 1024,
            )),
        )
        .route(
            "/api/v1/admin/talks",
            get(admin_talks::list_talks)
                .post(admin_talks::create_talk)
                .delete(admin_talks::delete_talks),
        )
        .route("/api/v1/admin/talks/{id}", patch(admin_talks::update_talk))
        // Admin unified writes (all support Idempotency-Key)
        .route(
            "/api/v1/admin/gallery/actions",
            post(admin_gallery::gallery_actions),
        )
        .route(
            "/api/v1/admin/articles/actions",
            post(admin_writes::article_actions),
        )
        .route(
            "/api/v1/admin/moderation/actions",
            post(admin_writes::moderation_actions),
        )
        .route(
            "/api/v1/admin/comments/{id}/reply",
            post(admin_writes::reply_comment),
        )
        .route(
            "/api/v1/admin/quota-requests/{id}/review",
            post(admin_writes::review_quota_request),
        )
        .route(
            "/api/v1/admin/support/cases/{id}/action",
            post(support::admin_case_action),
        )
        .route(
            "/api/v1/admin/taxonomy/{resource}",
            post(admin_writes::create_taxonomy).delete(admin_writes::delete_taxonomy_batch),
        )
        .route(
            "/api/v1/admin/taxonomy/{resource}/{id}",
            patch(admin_writes::update_taxonomy).delete(admin_writes::delete_taxonomy),
        )
        .route(
            "/api/v1/admin/announcements",
            post(admin_writes::create_announcement).delete(admin_writes::delete_announcements),
        )
        .route(
            "/api/v1/admin/announcements/{id}",
            patch(admin_writes::update_announcement),
        )
        .route(
            "/api/v1/admin/todos",
            post(admin_writes::create_todo)
                .put(admin_writes::replace_todos)
                .delete(admin_writes::delete_todos),
        )
        .route("/api/v1/admin/todos/{id}", patch(admin_writes::patch_todo))
        .route(
            "/api/v1/admin/accounts/{id}/action",
            post(admin_writes::account_action),
        )
        .route(
            "/api/v1/admin/settings",
            get(admin_writes::get_settings).patch(admin_writes::patch_settings),
        )
        .route("/api/v1/admin/stats/notes", get(admin_stats::note_report))
        .route(
            "/api/v1/admin/stats/notes/periods",
            get(admin_stats::note_period_report),
        )
        .route("/api/v1/admin/stats/users", get(admin_stats::user_stats))
        .route(
            "/api/v1/admin/stats/support",
            get(admin_stats::support_stats),
        )
        // Internal RAG incremental export, domain_event outbox feed, & generic message delivery
        .route(
            "/api/v1/internal/rag/articles",
            get(rag_webhook::export_incremental),
        )
        .route("/api/v1/internal/events", get(domain_events::list_events))
        .route(
            "/api/v1/internal/messages",
            post(internal_messages::create_internal_message),
        )
        .route(
            "/api/v1/internal/escalations/pending-injection",
            get(support::list_pending_escalation_injections),
        )
        .route(
            "/api/v1/internal/escalations/mark-injected",
            post(support::mark_escalation_injected),
        )
        .route(
            "/api/v1/internal/escalations/expire-stale",
            post(support::expire_stale_escalations),
        )
        .route(
            "/api/v1/internal/escalations/pending-pretriage",
            get(support::list_pending_pretriage),
        )
        .route(
            "/api/v1/internal/escalations/{id}/auto-approve",
            post(support::auto_approve_pretriage),
        )
        // ADR-0041 Agent-side Run single-track gateway & idempotent settlement callback
        .route(
            "/api/v1/chat/runs",
            post(runs::create_run).layer(chat::body_limit_layer()),
        )
        .route("/api/v1/chat/runs/{run_id}", get(runs::get_run))
        .route(
            "/api/v1/chat/runs/{run_id}/events",
            get(runs::stream_run_events),
        )
        .route("/api/v1/chat/runs/{run_id}/cancel", post(runs::cancel_run))
        .route("/api/v1/chat/runs/{run_id}/resume", post(runs::resume_run))
        .route(
            "/api/v1/chat/conversations/{id}/messages",
            get(runs::list_messages),
        )
        .route(
            "/api/v1/chat/conversations/{id}/rewind",
            post(runs::rewind_conversation),
        )
        .route(
            "/api/v1/internal/runs/{run_id}/settle",
            post(runs::settle_run),
        )
        .route(
            "/api/v1/internal/mcp/mint-delegation",
            post(mcp_auth::mint_delegation),
        )
        .route(
            "/api/v1/internal/fishing/grant-bait",
            post(fishing::internal_grant_bait),
        )
}
