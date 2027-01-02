//! Admin unified resource write endpoints (`/api/v1/admin/*`).
//!
//! All endpoints enforce RBAC (`authz`), support standard `Idempotency-Key` deduplication,
//! and emit non-blocking RAG webhooks when public article visibility or content changes.

mod accounts;
mod announcements;
mod articles;
mod moderation;
mod settings;
mod taxonomy;
mod todos;

#[cfg(test)]
mod tests;

pub use accounts::{AccountActionBody, AccountActionResult, account_action, review_quota_request};
pub use announcements::{
    AnnouncementBody, AnnouncementPatchBody, create_announcement, delete_announcements,
    update_announcement,
};
pub use articles::{
    AdminArticleDraftResult, ArticleActionBody, CreateArticleBody, UpdateArticleBody,
    article_actions, create_article, update_article,
};
pub use moderation::{ModerationActionBody, moderation_actions, reply_comment};
pub use settings::{get_settings, patch_settings};
pub use taxonomy::{
    IdCreated, TaxonomyBatchDeleteBody, TaxonomyCreateBody, TaxonomyUpdateBody, create_taxonomy,
    delete_taxonomy, delete_taxonomy_batch, update_taxonomy,
};
pub use todos::{
    TodoCreateBody, TodoPatchBody, TodoReplaceBody, TodoReplaceItem, create_todo, delete_todos,
    patch_todo, replace_todos,
};
