//! Explicit delegated API surface. New console routes require a deliberate grant.
use super::Scope;
use axum::http::Method;

pub(super) fn allows(scope: Scope, method: &Method, path: &str) -> bool {
    if scope == Scope::Background {
        if method == Method::GET {
            return BACKGROUND_READS.iter().any(|p| matches(p, path));
        }
        return method == Method::POST
            && matches!(
                path,
                "/api/protected/automation-results"
                    | "/api/v1/admin/automation-results"
                    | "/api/v1/admin/automation-actions"
                    | "/api/protected/automation-announcements"
                    | "/api/protected/catalog/search"
            );
    }
    if scope == Scope::Steward {
        // ADR-0042 hard isolation: Steward may ONLY read admin ops surfaces (never personal
        // messages/notifications), deliver automation/steward notices, and maintain reversible
        // admin todos. Every delete, publish, sanction, announcement, image-gen, or personal
        // mailbox read is hard-rejected with 403 at the Rust boundary.
        return match method.as_str() {
            "GET" => STEWARD_READS.iter().any(|p| matches(p, path)),
            "POST" => matches!(
                path,
                "/api/protected/automation-results"
                    | "/api/v1/admin/automation-results"
                    | "/api/v1/admin/todos"
            ),
            "PATCH" => matches("/api/v1/admin/todos/:id", path),
            _ => false,
        };
    }
    if method == Method::GET && READS.iter().any(|p| matches(p, path)) {
        return true;
    }
    let paths = match method.as_str() {
        "POST" => POSTS,
        "PUT" => PUTS,
        "PATCH" => PATCHES,
        "DELETE" => DELETES,
        _ => &[],
    };
    if paths.iter().any(|p| matches(p, path)) {
        return true;
    }
    // Device tools can read owned devices and display text, never enroll devices or deploy firmware.
    match path.strip_prefix("/api/device-gateway/api/devices") {
        Some("") => method == Method::GET,
        Some(tail) => {
            let parts: Vec<_> = tail.split('/').collect();
            match parts.as_slice() {
                ["", id, "telemetry"] => identifier(id) && method == Method::GET,
                ["", id, "cmd"] => identifier(id) && method == Method::PUT,
                ["", id, "cmd", request] => {
                    identifier(id) && identifier(request) && method == Method::GET
                }
                _ => false,
            }
        }
        None => false,
    }
}
fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 120
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
fn matches(pattern: &str, path: &str) -> bool {
    let mut parts = path.split('/');
    for expected in pattern.split('/') {
        let Some(actual) = parts.next() else {
            return false;
        };
        let valid = match expected {
            ":id" => {
                actual.parse::<i32>().is_ok_and(|n| n > 0)
                    && actual.bytes().all(|b| b.is_ascii_digit())
            }
            ":run" => {
                !actual.is_empty()
                    && actual.len() <= 200
                    && actual
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            }
            ":digest" => actual.len() == 64 && actual.bytes().all(|b| b.is_ascii_hexdigit()),
            ":job" => {
                actual.len() == 36 && actual.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
            }
            _ => actual == expected,
        };
        if !valid {
            return false;
        }
    }
    parts.next().is_none()
}
// Minimal read surface for scheduled background digest worker (Scope::Background).
const BACKGROUND_READS: &[&str] = &[
    "/api/protected/automation-actor",
    "/api/protected/diagnostics",
    "/api/v1/admin/overview",
    "/api/v1/admin/diagnostics",
    "/api/v1/admin/todos",
];

// Admin ops read surface for Scope::Steward (excludes personal mailbox / notifications / chat).
const STEWARD_READS: &[&str] = &[
    "/api/v1/public/articles",
    "/api/v1/public/articles/:id",
    "/api/v1/public/site-overview",
    "/api/v1/public/support/topics",
    "/api/v1/admin/overview",
    "/api/v1/admin/search",
    "/api/v1/admin/diagnostics",
    "/api/v1/admin/reports",
    "/api/v1/admin/stats/support",
    "/api/v1/admin/images/r2",
    "/api/v1/admin/articles",
    "/api/v1/admin/articles/:id",
    "/api/v1/admin/gallery",
    "/api/v1/admin/moderation",
    "/api/v1/admin/quota-requests",
    "/api/v1/admin/support/cases",
    "/api/v1/admin/support/cases/:id",
    "/api/v1/admin/accounts",
    "/api/v1/admin/todos",
    "/api/v1/admin/announcements",
    "/api/v1/admin/talks",
];

const READS: &[&str] = &[
    "/api/protected/diagnostics",
    "/api/protected/profile",
    "/api/category",
    "/api/tagone",
    "/api/tagtwo",
    "/api/chat/history",
    "/api/chat/history/text",
    "/api/temp-users",
    "/api/protect/board",
    "/api/protect/board/mine",
    "/api/protect/comments",
    "/api/protect/images/r2",
    "/api/protect/gallery/images",
    "/api/protect/gallery/images/:id",
    "/api/protect/gallery/images/:id/content",
    "/api/protect/gallery/transfers",
    "/api/protect/gallery/transfers/:digest",
    "/api/protect/gallery/folders",
    "/api/protect/gallery/articles/:id/cover",
    "/api/protect/image-generation/options",
    "/api/protect/image-generation/articles/:id",
    "/api/protect/image-generation/jobs",
    "/api/protect/image-generation/jobs/:job",
    "/api/protect/image-generation/jobs/:job/events",
    "/api/protected/articles",
    "/api/protected/accounts",
    "/api/protected/account-actions/eligibility",
    "/api/protected/talk-actions",
    "/api/protected/todos",
    "/api/protected/todos/item/:id",
    "/api/protected/favorites",
    "/api/protected/favorites/:id",
    "/api/protected/inbox/overview",
    "/api/protected/my/board/page",
    "/api/protected/my/talks",
    "/api/protected/quota",
    "/api/protected/quota/requests",
    "/api/protected/stats/users",
    "/api/protected/stats/support",
    "/api/protected/stats/notes",
    "/api/protected/stats/notes/periods",
    "/api/protected/moderation/summary",
    "/api/protected/moderation/boards/:id/target",
    "/api/protected/moderation/comments/:id/target",
    "/api/protected/quota/actions/requests/:id",
    "/api/protected/quota/actions/accounts/:id",
    "/api/protected/article-actions/:id",
    "/api/protected/automation-actor",
    "/api/protected/automation-results/:run",
    "/api/protected/announcement-operations/:digest",
    // v2 unified /api/v1/ reads
    "/api/v1/public/articles",
    "/api/v1/public/articles/:id",
    "/api/v1/public/site-overview",
    "/api/v1/public/support/topics",
    "/api/v1/public/fishing/leaderboard",
    "/api/v1/me/inbox",
    "/api/v1/me/notifications/:id",
    "/api/v1/me/messages/:id",
    "/api/v1/me/activity",
    "/api/v1/me/fishing",
    "/api/v1/me/quota",
    "/api/v1/me/support/cases",
    "/api/v1/me/support/cases/:id",
    "/api/v1/admin/overview",
    "/api/v1/admin/search",
    "/api/v1/admin/diagnostics",
    "/api/v1/admin/reports",
    "/api/v1/admin/stats/support",
    "/api/v1/admin/images/r2",
    "/api/v1/admin/articles",
    "/api/v1/admin/articles/:id",
    "/api/v1/admin/gallery",
    "/api/v1/admin/image-generation/options",
    "/api/v1/admin/image-generation/articles/:id",
    "/api/v1/admin/image-generation/jobs",
    "/api/v1/admin/image-generation/jobs/:job",
    "/api/v1/admin/moderation",
    "/api/v1/admin/quota-requests",
    "/api/v1/admin/support/cases",
    "/api/v1/admin/support/cases/:id",
    "/api/v1/admin/accounts",
    "/api/v1/admin/todos",
    "/api/v1/admin/announcements",
    "/api/v1/admin/talks",
];
const POSTS: &[&str] = &[
    "/api/protected/catalog/search",
    "/api/protected/favorites",
    "/api/protected/messages/read",
    "/api/protected/notifications/read",
    "/api/protected/todos/item",
    "/api/protected/todos/done",
    "/api/protected/todos/date",
    "/api/protected/todos/batch/prepare",
    "/api/protected/quota/actions/requests/:id/review",
    "/api/protected/quota/actions/accounts/:id/reset",
    "/api/protected/moderation/boards/:id/action",
    "/api/protected/moderation/comments/:id/action",
    "/api/protected/article-actions/:id",
    "/api/protected/article-actions/batch",
    "/api/protected/article-actions/batch/prepare",
    "/api/protected/article-tag-actions/:id",
    "/api/protected/article-tag-actions/:id/prepare",
    "/api/protected/article-tag-actions/batch",
    "/api/protected/article-tag-actions/batch/prepare",
    "/api/protected/account-actions",
    "/api/protected/announcement-actions",
    "/api/protected/announcement-operations",
    "/api/protected/announcement-deletions",
    "/api/protected/announcement-deletions/prepare",
    "/api/protected/article-deletions",
    "/api/protected/article-deletions/prepare",
    "/api/protected/category-actions",
    "/api/protected/tag-actions",
    "/api/protected/notice-actions",
    "/api/protected/talk-actions",
    "/api/protected/notification-deletions",
    "/api/protected/notification-deletions/prepare",
    "/api/protect/gallery/transfers",
    "/api/protect/gallery/transfers/prepare",
    "/api/protect/gallery/image-actions",
    "/api/protect/gallery/image-actions/prepare",
    "/api/protect/gallery/folder-actions",
    "/api/protect/image-generation/jobs",
    "/api/protect/image-generation/jobs/:job/approve",
    "/api/protect/image-generation/jobs/:job/revision",
    "/api/protect/image-generation/jobs/:job/accept",
    "/api/protect/image-generation/jobs/:job/reject",
    "/api/protect/image-generation/jobs/:job/retry",
    // v2 unified /api/v1/ writes
    "/api/v1/me/favorites/:id",
    "/api/v1/me/notifications/read",
    "/api/v1/me/notifications/state",
    "/api/v1/me/messages/read",
    "/api/v1/me/messages/state",
    "/api/v1/me/quota/apply",
    "/api/v1/me/support/cases",
    "/api/v1/me/support/cases/:id/action",
    "/api/v1/me/support/escalations",
    "/api/v1/admin/articles",
    "/api/v1/admin/articles/actions",
    "/api/v1/admin/gallery/actions",
    "/api/v1/admin/uploads",
    "/api/v1/admin/image-generation/jobs",
    "/api/v1/admin/image-generation/jobs/:job/approve",
    "/api/v1/admin/image-generation/jobs/:job/accept",
    "/api/v1/admin/image-generation/jobs/:job/reject",
    "/api/v1/admin/image-generation/jobs/:job/retry",
    "/api/v1/admin/automation-results",
    "/api/v1/admin/moderation/actions",
    "/api/v1/admin/comments/:id/reply",
    "/api/v1/admin/quota-requests/:id/review",
    "/api/v1/admin/support/cases/:id/action",
    "/api/v1/admin/taxonomy/category",
    "/api/v1/admin/taxonomy/tag",
    "/api/v1/admin/announcements",
    "/api/v1/admin/todos",
    "/api/v1/admin/talks",
    "/api/v1/admin/accounts/:id/action",
];
const PATCHES: &[&str] = &[
    "/api/v1/admin/articles/:id",
    "/api/v1/admin/announcements/:id",
    "/api/v1/admin/todos/:id",
    "/api/v1/admin/talks/:id",
    "/api/v1/admin/taxonomy/category/:id",
    "/api/v1/admin/taxonomy/tag/:id",
];
const PUTS: &[&str] = &[
    "/api/protect/gallery/images/:id",
    "/api/protect/gallery/articles/:id/cover",
];
const DELETES: &[&str] = &[
    "/api/protected/favorites/:id",
    "/api/protected/todos/item/:id",
    "/api/protected/todos/batch",
    // v2 unified /api/v1/ deletes
    "/api/v1/me/favorites/:id",
    "/api/v1/me/notifications",
    "/api/v1/me/messages",
    "/api/v1/admin/taxonomy/category",
    "/api/v1/admin/taxonomy/tag",
    "/api/v1/admin/taxonomy/category/:id",
    "/api/v1/admin/taxonomy/tag/:id",
    "/api/v1/admin/announcements",
    "/api/v1/admin/todos",
    "/api/v1/admin/talks",
    "/api/protect/image-generation/jobs/:job",
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn announcement_receipts_are_typed_and_do_not_expand_background_writes() {
        let path = format!("/api/protected/announcement-operations/{}", "a".repeat(64));
        assert!(allows(Scope::Tools, &Method::GET, &path));
        assert!(allows(
            Scope::Tools,
            &Method::POST,
            "/api/protected/announcement-operations"
        ));
        assert!(!allows(
            Scope::Background,
            &Method::POST,
            "/api/protected/announcement-operations"
        ));
        for suffix in ["short", "../private", "%61", "a/extra"] {
            assert!(!allows(
                Scope::Tools,
                &Method::GET,
                &format!("/api/protected/announcement-operations/{suffix}")
            ));
        }
    }
    #[test]
    fn gallery_transfer_grants_are_typed_and_do_not_expand_background_writes() {
        assert!(allows(
            Scope::Tools,
            &Method::GET,
            "/api/protect/gallery/images/72/content"
        ));
        assert!(allows(
            Scope::Tools,
            &Method::GET,
            &format!("/api/protect/gallery/transfers/{}", "a".repeat(64))
        ));
        for path in [
            "/api/protect/gallery/transfers/prepare",
            "/api/protect/gallery/transfers",
        ] {
            assert!(allows(Scope::Tools, &Method::POST, path));
            assert!(!allows(Scope::Background, &Method::POST, path));
        }
        for suffix in ["short", "../private", "%61", "a/extra"] {
            assert!(!allows(
                Scope::Tools,
                &Method::GET,
                &format!("/api/protect/gallery/transfers/{suffix}")
            ));
        }
    }
    #[test]
    fn image_revision_can_use_tools_but_cannot_renew_delegation() {
        let path =
            "/api/protect/image-generation/jobs/6b9e2bf1-56af-428c-8177-e3ad0641e036/revision";
        assert!(allows(Scope::Tools, &Method::POST, path));
        assert!(!allows(Scope::Background, &Method::POST, path));
        assert!(!allows(Scope::Tools, &Method::GET, path));
        for scope in [Scope::Tools, Scope::Background] {
            assert!(!allows(
                scope,
                &Method::POST,
                "/api/chat/confirmation/image-revision"
            ));
        }
    }
    #[test]
    fn raw_console_and_unknown_routes_are_denied() {
        for (method, path) in [
            (Method::DELETE, "/api/temp-users/42"),
            (Method::POST, "/api/temp-users/42/status"),
            (Method::POST, "/api/protected/websetting"),
            (Method::DELETE, "/api/protected/notes"),
            (Method::POST, "/api/protect/upload"),
            (Method::PUT, "/api/protected/todos"),
            (Method::GET, "/api/protected/future-secret"),
            (Method::GET, "/api/protected/agent/delegation"),
            (Method::POST, "/api/chat/stream"),
            (Method::PUT, "/api/device-gateway/api/ota/firmware"),
        ] {
            assert!(!allows(Scope::Tools, &method, path), "{method} {path}");
            assert!(!allows(Scope::Background, &method, path));
        }
    }
    #[test]
    fn existing_tools_keep_reads_preparation_and_bound_writes() {
        for (method, path) in [
            (Method::GET, "/api/protected/accounts"),
            (Method::GET, "/api/protected/favorites/19"),
            (Method::GET, "/api/v1/me/notifications/19"),
            (Method::POST, "/api/v1/me/notifications/state"),
            (Method::GET, "/api/category"),
            (Method::GET, "/api/chat/history/text"),
            (Method::POST, "/api/protected/account-actions"),
            (Method::POST, "/api/protected/article-actions/42"),
            (Method::PUT, "/api/protect/gallery/images/7"),
            (Method::DELETE, "/api/protected/favorites/7"),
            (Method::PUT, "/api/device-gateway/api/devices/desk_1/cmd"),
            (
                Method::GET,
                "/api/device-gateway/api/devices/desk_1/telemetry",
            ),
        ] {
            assert!(allows(Scope::Tools, &method, path), "{method} {path}");
        }
        for path in [
            "/api/protected/article-actions/-1",
            "/api/protected/article-actions/42/anything",
            "/api/protected/article-actions/%34%32",
        ] {
            assert!(!allows(Scope::Tools, &Method::POST, path));
        }
        for path in [
            "/api/protected/favorites/0",
            "/api/protected/notifications/-1",
            "/api/protected/notifications/%31",
            "/api/protected/favorites/1/other",
        ] {
            assert!(!allows(Scope::Tools, &Method::GET, path));
        }
        assert!(!allows(
            Scope::Background,
            &Method::POST,
            "/api/protected/account-actions"
        ));
    }

    #[test]
    fn v1_delegated_surface_allows_tools_and_blocks_chat_or_internal() {
        for (method, path) in [
            (Method::GET, "/api/v1/public/articles"),
            (Method::GET, "/api/v1/public/articles/42"),
            (Method::GET, "/api/v1/public/support/topics"),
            (Method::GET, "/api/v1/me/inbox"),
            (Method::GET, "/api/v1/me/quota"),
            (Method::POST, "/api/v1/me/quota/apply"),
            (Method::GET, "/api/v1/me/support/cases"),
            (Method::POST, "/api/v1/me/support/cases"),
            (Method::GET, "/api/v1/me/support/cases/7"),
            (Method::POST, "/api/v1/me/support/cases/7/action"),
            (Method::POST, "/api/v1/me/favorites/42"),
            (Method::DELETE, "/api/v1/me/notifications"),
            (Method::GET, "/api/v1/admin/overview"),
            (Method::GET, "/api/v1/admin/diagnostics"),
            (Method::GET, "/api/v1/admin/reports"),
            (Method::GET, "/api/v1/admin/quota-requests"),
            (Method::POST, "/api/v1/admin/quota-requests/5/review"),
            (Method::GET, "/api/v1/admin/support/cases"),
            (Method::GET, "/api/v1/admin/support/cases/7"),
            (Method::POST, "/api/v1/admin/support/cases/7/action"),
            (Method::GET, "/api/v1/admin/articles/42"),
            (Method::POST, "/api/v1/admin/articles"),
            (Method::PATCH, "/api/v1/admin/articles/42"),
            (Method::GET, "/api/v1/admin/gallery"),
            (Method::POST, "/api/v1/admin/gallery/actions"),
            (Method::POST, "/api/v1/admin/articles/actions"),
            (Method::PATCH, "/api/v1/admin/todos/7"),
            (Method::POST, "/api/v1/admin/accounts/9/action"),
        ] {
            assert!(allows(Scope::Tools, &method, path), "{method} {path}");
        }
        // Background scope allows read-only digests + explicit pre-approved automation delivery/actions.
        assert!(allows(
            Scope::Background,
            &Method::POST,
            "/api/v1/admin/automation-actions"
        ));
        for (method, path) in [
            (Method::POST, "/api/v1/admin/articles"),
            (Method::PATCH, "/api/v1/admin/articles/42"),
            (Method::POST, "/api/v1/admin/gallery/actions"),
            (Method::POST, "/api/v1/admin/quota-requests/5/review"),
            (Method::POST, "/api/v1/admin/support/cases/7/action"),
            (Method::POST, "/api/v1/me/support/cases"),
        ] {
            assert!(!allows(Scope::Background, &method, path), "{method} {path}");
        }
        for (method, path) in [
            (Method::POST, "/api/v1/chat/stream"),
            (Method::POST, "/api/v1/chat/approval"),
            (Method::GET, "/api/v1/internal/rag/articles"),
            (Method::POST, "/api/v1/admin/taxonomy/unknown"),
        ] {
            assert!(!allows(Scope::Tools, &method, path), "{method} {path}");
            assert!(!allows(Scope::Background, &method, path), "{method} {path}");
            assert!(!allows(Scope::Steward, &method, path), "{method} {path}");
        }
        // ADR-0042 Scope::Steward hard boundary: admin ops reads + todos + automation-results only.
        assert!(allows(
            Scope::Steward,
            &Method::GET,
            "/api/v1/admin/overview"
        ));
        // M1: Background & Steward are strictly blocked from personal mailbox & non-allowlisted reads.
        for path in [
            "/api/protected/messages",
            "/api/protected/notifications/1",
            "/api/v1/me/inbox",
            "/api/v1/me/messages",
            "/api/chat/history",
        ] {
            assert!(!allows(Scope::Background, &Method::GET, path), "bg {path}");
            assert!(
                !allows(Scope::Steward, &Method::GET, path),
                "steward {path}"
            );
        }
        for path in [
            "/api/v1/admin/accounts",
            "/api/v1/admin/reports",
            "/api/v1/admin/stats/support",
            "/api/v1/admin/images/r2",
            "/api/v1/admin/support/cases",
        ] {
            assert!(!allows(Scope::Background, &Method::GET, path), "bg {path}");
            assert!(allows(Scope::Steward, &Method::GET, path), "steward {path}");
            assert!(allows(Scope::Tools, &Method::GET, path), "tools {path}");
        }
        assert!(allows(Scope::Tools, &Method::POST, "/api/v1/admin/uploads"));
        assert!(!allows(
            Scope::Background,
            &Method::POST,
            "/api/v1/admin/uploads"
        ));
        assert!(!allows(
            Scope::Steward,
            &Method::POST,
            "/api/v1/admin/uploads"
        ));
        assert!(allows(
            Scope::Tools,
            &Method::PATCH,
            "/api/v1/admin/announcements/1"
        ));
        assert!(!allows(
            Scope::Steward,
            &Method::PATCH,
            "/api/v1/admin/announcements/1"
        ));
        assert!(allows(
            Scope::Steward,
            &Method::GET,
            "/api/v1/admin/diagnostics"
        ));
        assert!(allows(Scope::Steward, &Method::GET, "/api/v1/admin/talks"));
        assert!(allows(Scope::Steward, &Method::POST, "/api/v1/admin/todos"));
        assert!(allows(
            Scope::Steward,
            &Method::PATCH,
            "/api/v1/admin/todos/7"
        ));
        assert!(allows(
            Scope::Steward,
            &Method::POST,
            "/api/protected/automation-results"
        ));
        for (method, path) in [
            (Method::POST, "/api/v1/admin/articles"),
            (Method::POST, "/api/v1/admin/articles/actions"),
            (Method::POST, "/api/v1/admin/announcements"),
            (Method::DELETE, "/api/v1/admin/announcements"),
            (Method::DELETE, "/api/v1/admin/todos"),
            (Method::DELETE, "/api/v1/admin/talks"),
            (Method::POST, "/api/v1/admin/accounts/9/action"),
            (Method::POST, "/api/v1/admin/moderation/actions"),
            (Method::POST, "/api/protect/image-generation/jobs"),
        ] {
            assert!(
                !allows(Scope::Steward, &method, path),
                "Steward must block {method} {path}"
            );
        }
        // Newly synced v1 Agent endpoints must be allowed for Scope::Tools.
        for (method, path) in [
            (Method::GET, "/api/v1/me/fishing"),
            (Method::GET, "/api/v1/public/fishing/leaderboard"),
            (Method::GET, "/api/v1/me/messages/42"),
            (Method::GET, "/api/v1/me/notifications/9"),
            (Method::POST, "/api/v1/me/notifications/state"),
            (Method::POST, "/api/v1/me/messages/state"),
            (Method::DELETE, "/api/v1/me/messages"),
            (Method::DELETE, "/api/v1/admin/taxonomy/tag"),
            (Method::DELETE, "/api/v1/admin/taxonomy/category"),
            (Method::PATCH, "/api/v1/admin/taxonomy/tag/7"),
            (Method::PATCH, "/api/v1/admin/taxonomy/category/3"),
        ] {
            assert!(
                allows(Scope::Tools, &method, path),
                "Tools must allow {method} {path}"
            );
        }
        assert!(!allows(
            Scope::Background,
            &Method::PATCH,
            "/api/v1/admin/taxonomy/tag/7"
        ));
        // Legacy unmasked mailbox/notification reads must be blocked for Scope::Tools.
        for path in [
            "/api/protected/messages",
            "/api/protected/messages/7",
            "/api/protected/notifications",
            "/api/protected/notifications/7",
        ] {
            assert!(
                !allows(Scope::Tools, &Method::GET, path),
                "Tools must block legacy unmasked {path}"
            );
        }
    }
}
