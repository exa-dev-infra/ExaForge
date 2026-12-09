use chrono::{Duration, Utc};
use serde_json::json;
use std::sync::Arc;
use uuid::Uuid;

use exaforge::{
    modules::{
        agents::{dto::AgentRecord, repository::PostgresAgentRepository, service::AgentService},
        mcp::{
            dto::{
                JsonRpcRequest, McpTokenRecord, SanitizedAgent, SanitizedProject, SanitizedService,
            },
            repository::PostgresMcpTokenRepository,
            service::{generate_mcp_token, McpService, MCP_PROTOCOL_VERSION},
            stdio::normalize_mcp_url,
            tools::{catalog_items, is_write_tool, tool_definitions, McpToolContext},
        },
        pipelines::{repository::PostgresPipelineRepository, service::PipelineService},
        projects::{
            dto::{ProjectRecord, ServiceRecord},
            repository::PostgresProjectRepository,
            service::ProjectService,
        },
        secrets::{repository::PostgresSecretRepository, service::SecretService},
    },
    pkg::exavault::ExaVaultClient,
};

fn build_lazy_mcp_service() -> McpService {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://postgres:postgres@localhost:5432/exaforge_test")
        .expect("lazy pool creation");

    let project_service = Arc::new(ProjectService::new(
        pool.clone(),
        Arc::new(PostgresProjectRepository),
    ));
    let secret_service = Arc::new(SecretService::new(
        pool.clone(),
        Arc::new(PostgresSecretRepository),
        "0123456789abcdef0123456789abcdef",
        Arc::new(ExaVaultClient::default()),
    ));
    let agent_service = Arc::new(AgentService::new(
        pool.clone(),
        Arc::new(PostgresAgentRepository),
    ));
    let pipeline_service = Arc::new(PipelineService::new(
        pool.clone(),
        Arc::new(PostgresPipelineRepository),
        project_service.clone(),
        secret_service.clone(),
        agent_service.clone(),
    ));

    McpService::new(
        pool,
        Arc::new(PostgresMcpTokenRepository),
        McpToolContext {
            project_service,
            pipeline_service,
            agent_service,
            secret_service,
        },
    )
}

fn mock_token(scope: &str, revoked: bool, expires_at: Option<chrono::DateTime<Utc>>) -> McpTokenRecord {
    let now = Utc::now();
    McpTokenRecord {
        id: Uuid::new_v4(),
        user_id: Uuid::new_v4(),
        name: "Test MCP Token".to_string(),
        token_prefix: "efm_12345678".to_string(),
        token_hash: "dummy_hash".to_string(),
        scope: scope.to_string(),
        last_used_at: None,
        expires_at,
        revoked_at: if revoked { Some(now) } else { None },
        created_at: now,
        updated_at: now,
    }
}

#[test]
fn test_generate_mcp_token_format_and_uniqueness() {
    let (raw1, prefix1) = generate_mcp_token();
    let (raw2, prefix2) = generate_mcp_token();

    assert!(raw1.starts_with("efm_"));
    assert_eq!(raw1.len(), 4 + 48);
    assert_eq!(prefix1.len(), 12);
    assert!(raw1.starts_with(&prefix1));
    assert_ne!(raw1, raw2);
    assert_ne!(prefix1, prefix2);
}

#[test]
fn test_mcp_token_active_and_scope_checks() {
    let active_read = mock_token("read", false, Some(Utc::now() + Duration::days(7)));
    assert!(active_read.is_active());
    assert!(!active_read.allows_write());

    let active_write = mock_token("write", false, None);
    assert!(active_write.is_active());
    assert!(active_write.allows_write());

    let revoked = mock_token("write", true, None);
    assert!(!revoked.is_active());

    let expired = mock_token("write", false, Some(Utc::now() - Duration::minutes(1)));
    assert!(!expired.is_active());
}

#[test]
fn test_mcp_tool_definitions_scope_filtering() {
    let read_only = tool_definitions(false);
    let read_write = tool_definitions(true);

    assert_eq!(read_only.len(), 8);
    assert_eq!(read_write.len(), 15);
    assert_eq!(catalog_items().len(), 15);

    for tool in &read_only {
        assert!(!is_write_tool(&tool.name), "Read-only list should not include {}", tool.name);
        assert!(tool.annotations.read_only_hint);
    }

    assert!(read_write.iter().any(|t| t.name == "trigger_pipeline"));
    assert!(read_write.iter().any(|t| t.name == "cancel_pipeline"));
    assert!(read_write.iter().any(|t| t.name == "set_secret"));
    assert!(!read_write.iter().any(|t| t.name.contains("delete")));
}

#[test]
fn test_sanitized_mcp_dtos_never_leak_secrets() {
    let now = Utc::now();
    let project = ProjectRecord {
        id: Uuid::new_v4(),
        name: "Core".to_string(),
        slug: "core".to_string(),
        description: Some("Core platform".to_string()),
        exavault_url: Some("https://vault.example.com".to_string()),
        exavault_token: Some("SUPER_SECRET_VAULT_TOKEN".to_string()),
        created_at: now,
        updated_at: now,
    };
    let proj_json = serde_json::to_string(&SanitizedProject::from(project)).unwrap();
    assert!(!proj_json.contains("SUPER_SECRET_VAULT_TOKEN"));
    assert!(proj_json.contains("\"has_exavault\":true"));

    let service = ServiceRecord {
        id: Uuid::new_v4(),
        project_id: Uuid::new_v4(),
        name: "API".to_string(),
        slug: "api".to_string(),
        repo_url: "https://github.com/org/api.git".to_string(),
        repo_type: "multi_repo".to_string(),
        path_filters: json!([]),
        tag_prefix: None,
        default_branch: "main".to_string(),
        webhook_secret: "TOP_SECRET_WEBHOOK_KEY".to_string(),
        pipeline_file: ".ci.yaml".to_string(),
        exavault_url: None,
        exavault_token: Some("ANOTHER_VAULT_TOKEN".to_string()),
        created_at: now,
        updated_at: now,
    };
    let svc_json = serde_json::to_string(&SanitizedService::from(service)).unwrap();
    assert!(!svc_json.contains("TOP_SECRET_WEBHOOK_KEY"));
    assert!(!svc_json.contains("ANOTHER_VAULT_TOKEN"));

    let agent = AgentRecord {
        id: Uuid::new_v4(),
        name: "runner-1".to_string(),
        agent_token: "agt_super_secret_agent_token".to_string(),
        tags: json!(["linux", "docker"]),
        status: "online".to_string(),
        socket_id: Some("sock-1".to_string()),
        os_info: None,
        last_heartbeat_at: Some(now),
        created_at: now,
        updated_at: now,
    };
    let agent_json = serde_json::to_string(&SanitizedAgent::from(agent)).unwrap();
    assert!(!agent_json.contains("agt_super_secret_agent_token"));
}

#[test]
fn test_normalize_mcp_url() {
    assert_eq!(
        normalize_mcp_url("https://exaforge.example.com"),
        "https://exaforge.example.com/mcp"
    );
    assert_eq!(
        normalize_mcp_url("https://exaforge.example.com/"),
        "https://exaforge.example.com/mcp"
    );
    assert_eq!(
        normalize_mcp_url("https://exaforge.example.com/mcp"),
        "https://exaforge.example.com/mcp"
    );
}

#[tokio::test]
async fn test_mcp_jsonrpc_handshake_and_scope_enforcement() {
    let service = build_lazy_mcp_service();
    let read_token = mock_token("read", false, None);
    let write_token = mock_token("write", false, None);

    // 1. initialize
    let init_resp = service
        .handle_jsonrpc(
            &read_token,
            JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(json!(1)),
                method: "initialize".to_string(),
                params: Some(json!({ "protocolVersion": MCP_PROTOCOL_VERSION })),
            },
        )
        .await
        .expect("initialize must return response");
    assert!(init_resp.error.is_none());
    let init_result = init_resp.result.unwrap();
    assert_eq!(init_result["protocolVersion"], MCP_PROTOCOL_VERSION);
    assert_eq!(init_result["serverInfo"]["name"], "exaforge-mcp");

    // 2. notifications/initialized -> None (HTTP 202 Accepted)
    let notif_resp = service
        .handle_jsonrpc(
            &read_token,
            JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: None,
                method: "notifications/initialized".to_string(),
                params: None,
            },
        )
        .await;
    assert!(notif_resp.is_none());

    // 3. tools/list for read-only vs write tokens
    let read_list = service
        .handle_jsonrpc(
            &read_token,
            JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(json!(2)),
                method: "tools/list".to_string(),
                params: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(read_list.result.unwrap()["tools"].as_array().unwrap().len(), 8);

    let write_list = service
        .handle_jsonrpc(
            &write_token,
            JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(json!(3)),
                method: "tools/list".to_string(),
                params: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(write_list.result.unwrap()["tools"].as_array().unwrap().len(), 15);

    // 4. Read-only token attempting a write tool is blocked cleanly
    let denied_call = service
        .handle_jsonrpc(
            &read_token,
            JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(json!(4)),
                method: "tools/call".to_string(),
                params: Some(json!({
                    "name": "trigger_pipeline",
                    "arguments": { "project_slug": "demo", "service_slug": "api" }
                })),
            },
        )
        .await
        .unwrap();
    assert!(denied_call.error.is_none());
    let call_res = denied_call.result.unwrap();
    assert_eq!(call_res["isError"], true);
    assert!(call_res["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("read-only scope"));

    // 5. Unknown method returns JSON-RPC -32601
    let unknown = service
        .handle_jsonrpc(
            &read_token,
            JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(json!(5)),
                method: "unknown/method".to_string(),
                params: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(unknown.error.unwrap().code, -32601);
}
