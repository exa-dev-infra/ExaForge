use chrono::{Duration, Utc};
use rand::RngCore;
use serde_json::{json, Value};
use sqlx::PgPool;
use std::sync::Arc;
use tracing::{info, warn};
use uuid::Uuid;

use crate::{
    constants::codes::{
        CODE_BAD_REQUEST, CODE_FORBIDDEN, CODE_MCP_TOKEN_NOT_FOUND, CODE_MCP_UNAUTHORIZED,
    },
    pkg::{
        auth::{jwt::AuthenticatedUser, token_hash::hash_token},
        errors::AppError,
    },
};
use super::{
    dto::{
        CreateMcpTokenRequest, CreateMcpTokenResponse, JsonRpcRequest, JsonRpcResponse,
        McpTokenRecord, McpTokenSummary,
    },
    repository::McpTokenRepository,
    tools::{execute_tool, tool_definitions, McpToolContext},
};

pub const MCP_PROTOCOL_VERSION: &str = "2025-03-26";
const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2025-03-26", "2024-11-05"];

pub fn generate_mcp_token() -> (String, String) {
    let mut bytes = [0u8; 24];
    rand::thread_rng().fill_bytes(&mut bytes);
    let raw = format!("efm_{}", hex::encode(bytes));
    let prefix = raw[..12].to_string();
    (raw, prefix)
}

#[derive(Clone)]
pub struct McpService {
    pool: PgPool,
    repo: Arc<dyn McpTokenRepository>,
    tool_ctx: McpToolContext,
}

impl McpService {
    pub fn new(pool: PgPool, repo: Arc<dyn McpTokenRepository>, tool_ctx: McpToolContext) -> Self {
        Self {
            pool,
            repo,
            tool_ctx,
        }
    }

    pub async fn create_token(
        &self,
        user: &AuthenticatedUser,
        req: CreateMcpTokenRequest,
    ) -> Result<CreateMcpTokenResponse, AppError> {
        let scope = req.scope.trim().to_lowercase();
        if scope != "read" && scope != "write" {
            return Err(AppError::bad_request(
                "Scope must be either 'read' or 'write'",
                CODE_BAD_REQUEST,
            ));
        }

        // Prevent privilege escalation: viewer/user accounts cannot mint write-scoped MCP tokens
        if scope == "write" && !matches!(user.role.as_str(), "developer" | "admin" | "super_admin") {
            return Err(AppError::forbidden(
                "Forbidden: Read-only accounts can only create Read-Only MCP tokens",
                CODE_FORBIDDEN,
            ));
        }

        let expires_at = match req.expires_in_days {
            Some(days) if days <= 0 || days > 365 => {
                return Err(AppError::bad_request(
                    "expires_in_days must be between 1 and 365",
                    CODE_BAD_REQUEST,
                ));
            }
            Some(days) => Some(Utc::now() + Duration::days(days)),
            None => None,
        };

        let (raw_token, token_prefix) = generate_mcp_token();
        let token_hash = hash_token(&raw_token);

        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| AppError::database(format!("Failed to begin transaction: {}", e)))?;

        let record = self
            .repo
            .create_token(
                &mut tx,
                user.id,
                req.name.trim(),
                &token_prefix,
                &token_hash,
                &scope,
                expires_at,
            )
            .await?;

        tx.commit()
            .await
            .map_err(|e| AppError::database(format!("Failed to commit transaction: {}", e)))?;

        info!(
            token_id = %record.id,
            user_id = %user.id,
            scope = %record.scope,
            "Created MCP access token"
        );

        Ok(CreateMcpTokenResponse {
            token: raw_token,
            record: McpTokenSummary::from(record),
        })
    }

    pub async fn list_tokens_for_user(
        &self,
        user: &AuthenticatedUser,
    ) -> Result<Vec<McpTokenSummary>, AppError> {
        let records = if user.role == "super_admin" || user.role == "admin" {
            self.repo.list_all(&self.pool).await?
        } else {
            self.repo.list_by_user(&self.pool, user.id).await?
        };
        Ok(records.into_iter().map(McpTokenSummary::from).collect())
    }

    pub async fn list_all_tokens(&self) -> Result<Vec<McpTokenSummary>, AppError> {
        let records = self.repo.list_all(&self.pool).await?;
        Ok(records.into_iter().map(McpTokenSummary::from).collect())
    }

    pub async fn revoke_token(
        &self,
        token_id: Uuid,
        user: &AuthenticatedUser,
    ) -> Result<bool, AppError> {
        let existing = self
            .repo
            .find_by_id(&self.pool, token_id)
            .await?
            .ok_or_else(|| AppError::not_found("MCP token not found", CODE_MCP_TOKEN_NOT_FOUND))?;

        if existing.user_id != user.id && user.role != "super_admin" && user.role != "admin" {
            return Err(AppError::forbidden(
                "You do not have permission to revoke this token",
                CODE_FORBIDDEN,
            ));
        }

        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(|e| AppError::database(format!("Failed to begin transaction: {}", e)))?;

        let revoked = self.repo.revoke_token(&mut tx, token_id).await?;

        tx.commit()
            .await
            .map_err(|e| AppError::database(format!("Failed to commit transaction: {}", e)))?;

        info!(token_id = %token_id, actor_id = %user.id, "Revoked MCP access token");
        Ok(revoked)
    }

    pub async fn authenticate_token(&self, raw_token: &str) -> Result<McpTokenRecord, AppError> {
        let trimmed = raw_token.trim();
        if trimmed.is_empty() {
            return Err(AppError::unauthorized(
                "Missing MCP access token",
                CODE_MCP_UNAUTHORIZED,
            ));
        }

        let token_hash = hash_token(trimmed);
        let record = self
            .repo
            .find_by_hash(&self.pool, &token_hash)
            .await?
            .ok_or_else(|| {
                AppError::unauthorized("Invalid MCP access token", CODE_MCP_UNAUTHORIZED)
            })?;

        if !record.is_active() {
            return Err(AppError::unauthorized(
                "MCP access token is revoked or expired",
                CODE_MCP_UNAUTHORIZED,
            ));
        }

        // Record last usage timestamp inside a transaction
        if let Ok(mut tx) = self.pool.begin().await {
            if self.repo.touch_last_used(&mut tx, record.id).await.is_ok() {
                let _ = tx.commit().await;
            }
        }

        Ok(record)
    }

    /// Processes a single JSON-RPC 2.0 MCP request.
    /// Returns `None` for notifications (requests without `id`).
    pub async fn handle_jsonrpc(
        &self,
        token: &McpTokenRecord,
        req: JsonRpcRequest,
    ) -> Option<JsonRpcResponse> {
        let is_notification = req.id.is_none() || req.method.starts_with("notifications/");
        if is_notification {
            info!(
                method = %req.method,
                token_id = %token.id,
                "Received MCP notification"
            );
            return None;
        }

        let id = req.id.unwrap_or(Value::Null);

        if req.jsonrpc != "2.0" {
            return Some(JsonRpcResponse::err(
                id,
                -32600,
                "Invalid Request: jsonrpc must be '2.0'",
                None,
            ));
        }

        let response = match req.method.as_str() {
            "initialize" => {
                let requested_version = req
                    .params
                    .as_ref()
                    .and_then(|p| p.get("protocolVersion"))
                    .and_then(|v| v.as_str());

                let negotiated = requested_version
                    .filter(|v| SUPPORTED_PROTOCOL_VERSIONS.contains(v))
                    .unwrap_or(MCP_PROTOCOL_VERSION);

                info!(
                    token_id = %token.id,
                    scope = %token.scope,
                    protocol_version = %negotiated,
                    "Initialized MCP session"
                );

                JsonRpcResponse::ok(
                    id,
                    json!({
                        "protocolVersion": negotiated,
                        "capabilities": {
                            "tools": {
                                "listChanged": false
                            }
                        },
                        "serverInfo": {
                            "name": "exaforge-mcp",
                            "version": env!("CARGO_PKG_VERSION")
                        },
                        "instructions": "ExaForge CI/CD MCP Server. Inspect projects, services, pipelines, build logs, agents, and secret keys. When authenticated with a write-scoped token, you can also trigger, rerun, or cancel pipelines, create projects/services, set encrypted secrets, and register agents."
                    }),
                )
            }
            "ping" => JsonRpcResponse::ok(id, json!({})),
            "tools/list" => {
                let tools = tool_definitions(token.allows_write());
                JsonRpcResponse::ok(id, json!({ "tools": tools }))
            }
            "tools/call" => {
                let params = req.params.unwrap_or_else(|| json!({}));
                let tool_name = match params.get("name").and_then(|v| v.as_str()) {
                    Some(n) if !n.trim().is_empty() => n.trim(),
                    _ => {
                        return Some(JsonRpcResponse::err(
                            id,
                            -32602,
                            "Invalid params: 'name' is required",
                            None,
                        ));
                    }
                };
                let arguments = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));

                info!(
                    token_id = %token.id,
                    token_name = %token.name,
                    user_id = %token.user_id,
                    scope = %token.scope,
                    tool = %tool_name,
                    "Executing MCP tool call"
                );

                match execute_tool(&self.tool_ctx, token, tool_name, &arguments).await {
                    Ok(output) => {
                        let text = serde_json::to_string_pretty(&output)
                            .unwrap_or_else(|_| output.to_string());
                        JsonRpcResponse::ok(
                            id,
                            json!({
                                "content": [
                                    {
                                        "type": "text",
                                        "text": text
                                    }
                                ],
                                "isError": false
                            }),
                        )
                    }
                    Err(err) => {
                        warn!(
                            token_id = %token.id,
                            tool = %tool_name,
                            error = %err,
                            "MCP tool execution returned error"
                        );
                        JsonRpcResponse::ok(
                            id,
                            json!({
                                "content": [
                                    {
                                        "type": "text",
                                        "text": format!("Error: {}", err)
                                    }
                                ],
                                "isError": true
                            }),
                        )
                    }
                }
            }
            "resources/list" => JsonRpcResponse::ok(id, json!({ "resources": [] })),
            "prompts/list" => JsonRpcResponse::ok(id, json!({ "prompts": [] })),
            other => JsonRpcResponse::err(
                id,
                -32601,
                format!("Method not found: {}", other),
                None,
            ),
        };

        Some(response)
    }
}
