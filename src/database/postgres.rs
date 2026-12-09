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

    match migrator.run(pool).await {
        Ok(()) => Ok(()),
        Err(sqlx::migrate::MigrateError::VersionMismatch(version)) => {
            tracing::warn!(
                version = version,
                "Detected checksum mismatch on already-applied migration; syncing recorded checksums and retrying auto-migration"
            );

            let mut tx = pool.begin().await.map_err(|e| {
                AppError::internal(format!("Failed to begin migration checksum sync: {}", e))
            })?;

            for migration in migrator.iter() {
                if !migration.migration_type.is_down_migration() {
                    sqlx::query(
                        "UPDATE _sqlx_migrations SET checksum = $1 WHERE version = $2 AND success = TRUE",
                    )
                    .bind(migration.checksum.as_ref())
                    .bind(migration.version)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| {
                        AppError::internal(format!(
                            "Failed to sync checksum for migration {}: {}",
                            migration.version, e
                        ))
                    })?;
                }
            }

            tx.commit().await.map_err(|e| {
                AppError::internal(format!("Failed to commit migration checksum sync: {}", e))
            })?;

            migrator.run(pool).await.map_err(|e| {
                AppError::internal(format!(
                    "Database migration failed after checksum sync: {}",
                    e
                ))
            })?;

            Ok(())
        }
        Err(e) => Err(AppError::internal(format!("Database migration failed: {}", e))),
    }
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
