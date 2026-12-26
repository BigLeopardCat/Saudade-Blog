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

pub use accounts::{account_action, review_quota_request, AccountActionBody, AccountActionResult};
pub use announcements::{
    create_announcement, delete_announcements, update_announcement, AnnouncementBody,
    AnnouncementPatchBody,
};
pub use articles::{
    article_actions, create_article, update_article, AdminArticleDraftResult, ArticleActionBody,
    CreateArticleBody, UpdateArticleBody,
};
pub use moderation::{moderation_actions, reply_comment, ModerationActionBody};
pub use settings::{get_settings, patch_settings};
pub use taxonomy::{
    create_taxonomy, delete_taxonomy, delete_taxonomy_batch, update_taxonomy, IdCreated,
    TaxonomyBatchDeleteBody, TaxonomyCreateBody, TaxonomyUpdateBody,
};
pub use todos::{
    create_todo, delete_todos, patch_todo, replace_todos, TodoCreateBody, TodoPatchBody,
    TodoReplaceBody, TodoReplaceItem,
};
