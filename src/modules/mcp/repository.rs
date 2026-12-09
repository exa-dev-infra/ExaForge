use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::pkg::errors::AppError;
use super::dto::McpTokenRecord;

#[async_trait]
pub trait McpTokenRepository: Send + Sync {
    async fn create_token(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        user_id: Uuid,
        name: &str,
        token_prefix: &str,
        token_hash: &str,
        scope: &str,
        expires_at: Option<DateTime<Utc>>,
    ) -> Result<McpTokenRecord, AppError>;

    async fn find_by_id(&self, pool: &PgPool, id: Uuid) -> Result<Option<McpTokenRecord>, AppError>;

    async fn find_by_hash(&self, pool: &PgPool, token_hash: &str) -> Result<Option<McpTokenRecord>, AppError>;

    async fn list_all(&self, pool: &PgPool) -> Result<Vec<McpTokenRecord>, AppError>;

    async fn list_by_user(&self, pool: &PgPool, user_id: Uuid) -> Result<Vec<McpTokenRecord>, AppError>;

    async fn revoke_token(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        id: Uuid,
    ) -> Result<bool, AppError>;

    async fn touch_last_used(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        id: Uuid,
    ) -> Result<(), AppError>;
}

pub struct PostgresMcpTokenRepository;

#[async_trait]
impl McpTokenRepository for PostgresMcpTokenRepository {
    async fn create_token(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        user_id: Uuid,
        name: &str,
        token_prefix: &str,
        token_hash: &str,
        scope: &str,
        expires_at: Option<DateTime<Utc>>,
    ) -> Result<McpTokenRecord, AppError> {
        let rec = sqlx::query_as::<_, McpTokenRecord>(
            r#"
            INSERT INTO mcp_tokens (user_id, name, token_prefix, token_hash, scope, expires_at)
            VALUES ($1, $2, $3, $4, $5, $6)
            RETURNING *
            "#,
        )
        .bind(user_id)
        .bind(name)
        .bind(token_prefix)
        .bind(token_hash)
        .bind(scope)
        .bind(expires_at)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| AppError::database(format!("Failed to create MCP token: {}", e)))?;

        Ok(rec)
    }

    async fn find_by_id(&self, pool: &PgPool, id: Uuid) -> Result<Option<McpTokenRecord>, AppError> {
        sqlx::query_as::<_, McpTokenRecord>("SELECT * FROM mcp_tokens WHERE id = $1")
            .bind(id)
            .fetch_optional(pool)
            .await
            .map_err(|e| AppError::database(format!("Failed to find MCP token: {}", e)))
    }

    async fn find_by_hash(
        &self,
        pool: &PgPool,
        token_hash: &str,
    ) -> Result<Option<McpTokenRecord>, AppError> {
        sqlx::query_as::<_, McpTokenRecord>(
            r#"
            SELECT m.*
            FROM mcp_tokens m
            INNER JOIN users u ON u.id = m.user_id
            WHERE m.token_hash = $1 AND u.is_active = TRUE
            "#,
        )
        .bind(token_hash)
        .fetch_optional(pool)
        .await
        .map_err(|e| AppError::database(format!("Failed to verify MCP token: {}", e)))
    }

    async fn list_all(&self, pool: &PgPool) -> Result<Vec<McpTokenRecord>, AppError> {
        sqlx::query_as::<_, McpTokenRecord>(
            "SELECT * FROM mcp_tokens ORDER BY revoked_at NULLS FIRST, created_at DESC",
        )
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::database(format!("Failed to list MCP tokens: {}", e)))
    }

    async fn list_by_user(
        &self,
        pool: &PgPool,
        user_id: Uuid,
    ) -> Result<Vec<McpTokenRecord>, AppError> {
        sqlx::query_as::<_, McpTokenRecord>(
            "SELECT * FROM mcp_tokens WHERE user_id = $1 ORDER BY revoked_at NULLS FIRST, created_at DESC",
        )
        .bind(user_id)
        .fetch_all(pool)
        .await
        .map_err(|e| AppError::database(format!("Failed to list user MCP tokens: {}", e)))
    }

    async fn revoke_token(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        id: Uuid,
    ) -> Result<bool, AppError> {
        let res = sqlx::query(
            "UPDATE mcp_tokens SET revoked_at = NOW(), updated_at = NOW() WHERE id = $1 AND revoked_at IS NULL",
        )
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(|e| AppError::database(format!("Failed to revoke MCP token: {}", e)))?;

        Ok(res.rows_affected() > 0)
    }

    async fn touch_last_used(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        id: Uuid,
    ) -> Result<(), AppError> {
        sqlx::query("UPDATE mcp_tokens SET last_used_at = NOW(), updated_at = NOW() WHERE id = $1")
            .bind(id)
            .execute(&mut **tx)
            .await
            .map_err(|e| AppError::database(format!("Failed to update MCP token usage: {}", e)))?;

        Ok(())
    }
}
