use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;
use validator::Validate;

use crate::modules::{
    agents::dto::AgentRecord,
    projects::dto::{ProjectRecord, ServiceRecord},
};

#[derive(Debug, Serialize, Deserialize, Clone, sqlx::FromRow)]
pub struct McpTokenRecord {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub token_prefix: String,
    pub token_hash: String,
    pub scope: String, // "read" | "write"
    pub last_used_at: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl McpTokenRecord {
    pub fn allows_write(&self) -> bool {
        self.scope == "write"
    }

    pub fn is_active(&self) -> bool {
        if self.revoked_at.is_some() {
            return false;
        }
        if let Some(exp) = self.expires_at {
            if exp <= Utc::now() {
                return false;
            }
        }
        true
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct McpTokenSummary {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub token_prefix: String,
    pub scope: String,
    pub is_active: bool,
    pub last_used_at: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl From<McpTokenRecord> for McpTokenSummary {
    fn from(r: McpTokenRecord) -> Self {
        let is_active = r.is_active();
        Self {
            id: r.id,
            user_id: r.user_id,
            name: r.name,
            token_prefix: r.token_prefix,
            scope: r.scope,
            is_active,
            last_used_at: r.last_used_at,
            expires_at: r.expires_at,
            revoked_at: r.revoked_at,
            created_at: r.created_at,
        }
    }
}

#[derive(Debug, Deserialize, Validate)]
pub struct CreateMcpTokenRequest {
    #[validate(length(min = 2, max = 100, message = "Token name must be 2-100 characters"))]
    pub name: String,
    /// Permission scope: "read" (Read-Only) or "write" (Read & Write)
    pub scope: String,
    /// Optional expiration duration in days (1-365). None means never expires.
    pub expires_in_days: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CreateMcpTokenResponse {
    pub token: String,
    pub record: McpTokenSummary,
}

// ============================================================================
// JSON-RPC 2.0 & MCP Protocol Types
// ============================================================================

#[derive(Debug, Deserialize, Serialize, Clone)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    #[serde(default)]
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Option<Value>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    pub id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct JsonRpcError {
    pub code: i32,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl JsonRpcResponse {
    pub fn ok(id: Value, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: Some(result),
            error: None,
        }
    }

    pub fn err(id: Value, code: i32, message: impl Into<String>, data: Option<Value>) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message: message.into(),
                data,
            }),
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct McpToolAnnotations {
    pub read_only_hint: bool,
    pub destructive_hint: bool,
    pub idempotent_hint: bool,
    pub open_world_hint: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct McpToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub annotations: McpToolAnnotations,
}

/// Summary struct used to display available tools on the web dashboard
#[derive(Debug, Serialize, Clone)]
pub struct McpToolCatalogItem {
    pub name: String,
    pub description: String,
    pub scope: String, // "read" | "write"
}

// ============================================================================
// Sanitized Output DTOs (Never expose webhook secrets, agent tokens, vault tokens)
// ============================================================================

#[derive(Debug, Serialize)]
pub struct SanitizedProject {
    pub id: Uuid,
    pub name: String,
    pub slug: String,
    pub description: Option<String>,
    pub has_exavault: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<ProjectRecord> for SanitizedProject {
    fn from(p: ProjectRecord) -> Self {
        Self {
            id: p.id,
            name: p.name,
            slug: p.slug,
            description: p.description,
            has_exavault: p.exavault_token.as_deref().map(|s| !s.is_empty()).unwrap_or(false),
            created_at: p.created_at,
            updated_at: p.updated_at,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct SanitizedService {
    pub id: Uuid,
    pub project_id: Uuid,
    pub name: String,
    pub slug: String,
    pub repo_url: String,
    pub repo_type: String,
    pub path_filters: Value,
    pub tag_prefix: Option<String>,
    pub default_branch: String,
    pub pipeline_file: String,
    pub has_exavault: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<ServiceRecord> for SanitizedService {
    fn from(s: ServiceRecord) -> Self {
        Self {
            id: s.id,
            project_id: s.project_id,
            name: s.name,
            slug: s.slug,
            repo_url: s.repo_url,
            repo_type: s.repo_type,
            path_filters: s.path_filters,
            tag_prefix: s.tag_prefix,
            default_branch: s.default_branch,
            pipeline_file: s.pipeline_file,
            has_exavault: s.exavault_token.as_deref().map(|v| !v.is_empty()).unwrap_or(false),
            created_at: s.created_at,
            updated_at: s.updated_at,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct SanitizedAgent {
    pub id: Uuid,
    pub name: String,
    pub tags: Value,
    pub status: String,
    pub os_info: Option<Value>,
    pub last_heartbeat_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl From<AgentRecord> for SanitizedAgent {
    fn from(a: AgentRecord) -> Self {
        Self {
            id: a.id,
            name: a.name,
            tags: a.tags,
            status: a.status,
            os_info: a.os_info,
            last_heartbeat_at: a.last_heartbeat_at,
            created_at: a.created_at,
        }
    }
}
