use sqlx::{postgres::PgPoolOptions, PgPool};
use std::time::Duration;

use crate::pkg::errors::AppError;

pub async fn create_postgres_pool(database_url: &str) -> Result<PgPool, AppError> {
    PgPoolOptions::new()
        .max_connections(20)
        .min_connections(2)
        .acquire_timeout(Duration::from_secs(5))
        .idle_timeout(Duration::from_secs(600))
        .connect(database_url)
        .await
        .map_err(AppError::Database)
}

pub async fn run_migrations(pool: &PgPool) -> Result<(), AppError> {
    let mut migrator = sqlx::migrate!("./migrations");
    migrator.set_ignore_missing(true);
    migrator
        .run(pool)
        .await
        .map_err(|e| AppError::internal(format!("Database migration failed: {}", e)))?;

    Ok(())
}

/// Ensures the `mcp_tokens` table and its indexes exist even if an older migration
/// checksum mismatch caused the migration runner to return early on an existing database.
pub async fn ensure_mcp_tokens_table(pool: &PgPool) -> Result<(), AppError> {
    let mut tx = pool
        .begin()
        .await
        .map_err(|e| AppError::database(format!("Failed to begin schema ensure tx: {}", e)))?;

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS mcp_tokens (
            id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
            user_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            name VARCHAR(120) NOT NULL,
            token_prefix VARCHAR(24) NOT NULL,
            token_hash VARCHAR(128) UNIQUE NOT NULL,
            scope VARCHAR(20) NOT NULL DEFAULT 'read',
            last_used_at TIMESTAMPTZ,
            expires_at TIMESTAMPTZ,
            revoked_at TIMESTAMPTZ,
            created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
        )
        "#,
    )
    .execute(&mut *tx)
    .await
    .map_err(|e| AppError::database(format!("Failed to ensure mcp_tokens table: {}", e)))?;

    sqlx::query("CREATE INDEX IF NOT EXISTS idx_mcp_tokens_user_id ON mcp_tokens(user_id)")
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::database(format!("Failed to ensure mcp_tokens user index: {}", e)))?;

    sqlx::query("CREATE INDEX IF NOT EXISTS idx_mcp_tokens_hash ON mcp_tokens(token_hash)")
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::database(format!("Failed to ensure mcp_tokens hash index: {}", e)))?;

    tx.commit()
        .await
        .map_err(|e| AppError::database(format!("Failed to commit schema ensure tx: {}", e)))?;

    Ok(())
}

pub async fn revert_migration(pool: &PgPool, target_version: i64) -> Result<(), AppError> {
    sqlx::migrate!("./migrations")
        .undo(pool, target_version)
        .await
        .map_err(|e| AppError::internal(format!("Database rollback failed: {}", e)))?;

    Ok(())
}

pub async fn revert_last_migration(pool: &PgPool) -> Result<(), AppError> {
    let migrator = sqlx::migrate!("./migrations");

    let row: Option<(i64,)> = sqlx::query_as(
        "SELECT version FROM _sqlx_migrations WHERE success = TRUE ORDER BY version DESC LIMIT 1",
    )
    .fetch_optional(pool)
    .await
    .unwrap_or(None);

    let current_version = match row {
        Some((v,)) => v,
        None => {
            tracing::info!("No applied migrations found to revert.");
            return Ok(());
        }
    };

    let mut versions: Vec<i64> = migrator.iter().map(|m| m.version).collect();
    versions.sort_unstable();

    let target_version = versions
        .iter()
        .copied()
        .rfind(|&v| v < current_version)
        .unwrap_or(0);

    tracing::info!(
        current_version = current_version,
        target_version = target_version,
        "Reverting migration..."
    );

    migrator
        .undo(pool, target_version)
        .await
        .map_err(|e| AppError::internal(format!("Database rollback failed: {}", e)))?;

    tracing::info!(
        reverted_version = current_version,
        now_at_version = target_version,
        "Successfully rolled back migration"
    );

    Ok(())
}
