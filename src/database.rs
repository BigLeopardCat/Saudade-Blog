//! PostgreSQL pool initialization for the site's existing local timestamp columns.

use sqlx::{PgPool, postgres::PgPoolOptions};
use std::time::Duration;

fn env_u32(var: &str, default: u32, min: u32, max: u32) -> u32 {
    std::env::var(var)
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(default)
        .clamp(min, max)
}

fn env_u64(var: &str, default: u64, min: u64, max: u64) -> u64 {
    std::env::var(var)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or(default)
        .clamp(min, max)
}

pub async fn connect(url: &str) -> Result<PgPool, sqlx::Error> {
    let max_connections = env_u32("DB_MAX_CONNECTIONS", 25, 5, 100);
    let min_connections = env_u32("DB_MIN_CONNECTIONS", 2, 0, max_connections);
    let acquire_timeout_secs = env_u64("DB_ACQUIRE_TIMEOUT_SECS", 5, 1, 30);

    PgPoolOptions::new()
        .max_connections(max_connections)
        .min_connections(min_connections)
        .acquire_timeout(Duration::from_secs(acquire_timeout_secs))
        .idle_timeout(Duration::from_secs(300))
        .max_lifetime(Duration::from_secs(1800))
        .after_connect(|connection, _| {
            Box::pin(async move {
                // SQLx sends TimeZone=UTC during startup, overriding startup options.
                sqlx::query("SET TIME ZONE 'Asia/Shanghai'")
                    .execute(&mut *connection)
                    .await?;
                sqlx::query("SET statement_timeout = '15000ms'")
                    .execute(&mut *connection)
                    .await?;
                Ok(())
            })
        })
        .connect(url)
        .await
}
