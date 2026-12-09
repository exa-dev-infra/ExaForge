use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;
use uuid::Uuid;

use crate::{
    modules::{
        agents::{dto::RegisterAgentRequest, service::AgentService},
        pipelines::service::PipelineService,
        projects::{
            dto::{CreateProjectRequest, CreateServiceRequest},
            service::ProjectService,
        },
        secrets::{dto::CreateSecretRequest, service::SecretService},
    },
    pkg::errors::AppError,
};
use super::dto::{
    McpTokenRecord, McpToolAnnotations, McpToolCatalogItem, McpToolDefinition, SanitizedAgent,
    SanitizedProject, SanitizedService,
};

#[derive(Clone)]
pub struct McpToolContext {
    pub project_service: Arc<ProjectService>,
    pub pipeline_service: Arc<PipelineService>,
    pub agent_service: Arc<AgentService>,
    pub secret_service: Arc<SecretService>,
}

pub fn is_write_tool(name: &str) -> bool {
    matches!(
        name,
        "trigger_pipeline"
            | "rerun_pipeline"
            | "cancel_pipeline"
            | "create_project"
            | "create_service"
            | "set_secret"
            | "register_agent"
    )
}

pub fn catalog_items() -> Vec<McpToolCatalogItem> {
    tool_definitions(true)
        .into_iter()
        .map(|t| McpToolCatalogItem {
            scope: if is_write_tool(&t.name) {
                "write".to_string()
            } else {
                "read".to_string()
            },
            name: t.name,
            description: t.description,
        })
        .collect()
}

pub fn tool_definitions(allow_write: bool) -> Vec<McpToolDefinition> {
    let mut tools = vec![
        McpToolDefinition {
            name: "list_projects".to_string(),
            description: "List all ExaForge projects.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            annotations: McpToolAnnotations {
                read_only_hint: true,
                destructive_hint: false,
                idempotent_hint: true,
                open_world_hint: false,
            },
        },
        McpToolDefinition {
            name: "get_project".to_string(),
            description: "Get details of a project and its services by project slug or project ID.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "slug": { "type": "string", "description": "Project slug (e.g. 'my-app')" },
                    "project_id": { "type": "string", "description": "Project UUID (alternative to slug)" }
                }
            }),
            annotations: McpToolAnnotations {
                read_only_hint: true,
                destructive_hint: false,
                idempotent_hint: true,
                open_world_hint: false,
            },
        },
        McpToolDefinition {
            name: "list_services".to_string(),
            description: "List all services across all projects, or filter by project_id or project_slug.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "string", "description": "Optional project UUID filter" },
                    "project_slug": { "type": "string", "description": "Optional project slug filter" }
                }
            }),
            annotations: McpToolAnnotations {
                read_only_hint: true,
                destructive_hint: false,
                idempotent_hint: true,
                open_world_hint: false,
            },
        },
        McpToolDefinition {
            name: "list_pipelines".to_string(),
            description: "List recent pipeline runs with optional filters by project_id, service_id, status (queued, running, success, failed, cancelled), and pagination.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "project_id": { "type": "string", "description": "Optional project UUID" },
                    "service_id": { "type": "string", "description": "Optional service UUID" },
                    "status": { "type": "string", "enum": ["queued", "running", "success", "failed", "cancelled"] },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 },
                    "offset": { "type": "integer", "minimum": 0, "default": 0 }
                }
            }),
            annotations: McpToolAnnotations {
                read_only_hint: true,
                destructive_hint: false,
                idempotent_hint: true,
                open_world_hint: false,
            },
        },
        McpToolDefinition {
            name: "get_pipeline".to_string(),
            description: "Get detailed status of a pipeline run and all of its jobs by pipeline_id.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "pipeline_id": { "type": "string", "description": "Pipeline UUID" }
                },
                "required": ["pipeline_id"]
            }),
            annotations: McpToolAnnotations {
                read_only_hint: true,
                destructive_hint: false,
                idempotent_hint: true,
                open_world_hint: false,
            },
        },
        McpToolDefinition {
            name: "get_job_logs".to_string(),
            description: "Read build/deployment logs for a specific job_id. Returns the most recent lines up to 'tail' (default 200, max 1000).".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "job_id": { "type": "string", "description": "Job UUID" },
                    "tail": { "type": "integer", "minimum": 1, "maximum": 1000, "default": 200, "description": "Maximum number of trailing log lines to return" }
                },
                "required": ["job_id"]
            }),
            annotations: McpToolAnnotations {
                read_only_hint: true,
                destructive_hint: false,
                idempotent_hint: true,
                open_world_hint: false,
            },
        },
        McpToolDefinition {
            name: "list_agents".to_string(),
            description: "List registered worker agents, their online/offline status, tags, and last heartbeat.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            annotations: McpToolAnnotations {
                read_only_hint: true,
                destructive_hint: false,
                idempotent_hint: true,
                open_world_hint: false,
            },
        },
        McpToolDefinition {
            name: "list_secrets".to_string(),
            description: "List secret key names and scopes (global, project, service). Never returns secret values.".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "scope_type": { "type": "string", "enum": ["global", "project", "service"], "description": "Optional scope filter" },
                    "project_id": { "type": "string", "description": "Optional project UUID filter" },
                    "service_id": { "type": "string", "description": "Optional service UUID filter" }
                }
            }),
            annotations: McpToolAnnotations {
                read_only_hint: true,
                destructive_hint: false,
                idempotent_hint: true,
                open_world_hint: false,
            },
        },
    ];

    if allow_write {
        tools.extend(vec![
            McpToolDefinition {
                name: "trigger_pipeline".to_string(),
                description: "Trigger a new pipeline build/deployment for a service. Identify the service using either service_id or (project_slug + service_slug).".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "service_id": { "type": "string", "description": "Target service UUID" },
                        "project_slug": { "type": "string", "description": "Target project slug (required if service_id is omitted)" },
                        "service_slug": { "type": "string", "description": "Target service slug (required if service_id is omitted)" },
                        "git_ref": { "type": "string", "description": "Git branch or tag to build (defaults to service default branch)" },
                        "inputs": {
                            "type": "object",
                            "additionalProperties": { "type": "string" },
                            "description": "Optional runtime key-value inputs passed to the pipeline"
                        }
                    }
                }),
                annotations: McpToolAnnotations {
                    read_only_hint: false,
                    destructive_hint: false,
                    idempotent_hint: false,
                    open_world_hint: true,
                },
            },
            McpToolDefinition {
                name: "rerun_pipeline".to_string(),
                description: "Re-run an existing pipeline with the same service, branch/ref, and inputs.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "pipeline_id": { "type": "string", "description": "Pipeline UUID to re-run" }
                    },
                    "required": ["pipeline_id"]
                }),
                annotations: McpToolAnnotations {
                    read_only_hint: false,
                    destructive_hint: false,
                    idempotent_hint: false,
                    open_world_hint: true,
                },
            },
            McpToolDefinition {
                name: "cancel_pipeline".to_string(),
                description: "Cancel an active or queued pipeline run.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "pipeline_id": { "type": "string", "description": "Pipeline UUID to cancel" }
                    },
                    "required": ["pipeline_id"]
                }),
                annotations: McpToolAnnotations {
                    read_only_hint: false,
                    destructive_hint: false,
                    idempotent_hint: true,
                    open_world_hint: false,
                },
            },
            McpToolDefinition {
                name: "create_project".to_string(),
                description: "Create a new ExaForge project.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "Display name (2-100 chars)" },
                        "slug": { "type": "string", "description": "URL-safe unique identifier (e.g. 'billing-platform')" },
                        "description": { "type": "string", "description": "Optional project description" }
                    },
                    "required": ["name", "slug"]
                }),
                annotations: McpToolAnnotations {
                    read_only_hint: false,
                    destructive_hint: false,
                    idempotent_hint: false,
                    open_world_hint: false,
                },
            },
            McpToolDefinition {
                name: "create_service".to_string(),
                description: "Create a new service inside a project.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "project_id": { "type": "string", "description": "Project UUID (or provide project_slug)" },
                        "project_slug": { "type": "string", "description": "Project slug (alternative to project_id)" },
                        "name": { "type": "string", "description": "Service display name" },
                        "slug": { "type": "string", "description": "Service unique slug within the project" },
                        "repo_url": { "type": "string", "description": "Git repository URL" },
                        "repo_type": { "type": "string", "enum": ["multi_repo", "monorepo"], "default": "multi_repo" },
                        "default_branch": { "type": "string", "default": "main" },
                        "pipeline_file": { "type": "string", "default": ".ci.yaml" },
                        "path_filters": { "type": "array", "items": { "type": "string" } },
                        "tag_prefix": { "type": "string" }
                    },
                    "required": ["name", "slug", "repo_url"]
                }),
                annotations: McpToolAnnotations {
                    read_only_hint: false,
                    destructive_hint: false,
                    idempotent_hint: false,
                    open_world_hint: false,
                },
            },
            McpToolDefinition {
                name: "set_secret".to_string(),
                description: "Create or update an encrypted secret at global, project, or service scope. The stored value is never returned.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "scope_type": { "type": "string", "enum": ["global", "project", "service"] },
                        "key": { "type": "string", "description": "Environment variable / secret key name" },
                        "value": { "type": "string", "description": "Secret value to store securely" },
                        "project_id": { "type": "string", "description": "Required when scope_type is 'project' or 'service'" },
                        "service_id": { "type": "string", "description": "Required when scope_type is 'service'" }
                    },
                    "required": ["scope_type", "key", "value"]
                }),
                annotations: McpToolAnnotations {
                    read_only_hint: false,
                    destructive_hint: false,
                    idempotent_hint: true,
                    open_world_hint: false,
                },
            },
            McpToolDefinition {
                name: "register_agent".to_string(),
                description: "Register a new worker agent and generate its one-time connection token.".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "Worker agent display name (2-100 chars)" },
                        "tags": {
                            "type": "array",
                            "items": { "type": "string" },
                            "description": "Capability tags (e.g. ['linux', 'docker', 'k8s'])"
                        }
                    },
                    "required": ["name", "tags"]
                }),
                annotations: McpToolAnnotations {
                    read_only_hint: false,
                    destructive_hint: false,
                    idempotent_hint: false,
                    open_world_hint: false,
                },
            },
        ]);
    }

    tools
}

fn parse_uuid(args: &Value, key: &str) -> Result<Uuid, AppError> {
    let raw = args
        .get(key)
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::bad_request(format!("Missing required parameter '{}'", key), "BAD_REQUEST"))?;
    Uuid::parse_str(raw)
        .map_err(|_| AppError::bad_request(format!("Parameter '{}' must be a valid UUID", key), "BAD_REQUEST"))
}

fn parse_optional_uuid(args: &Value, key: &str) -> Result<Option<Uuid>, AppError> {
    match args.get(key).and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) {
        Some(raw) => Uuid::parse_str(raw)
            .map(Some)
            .map_err(|_| AppError::bad_request(format!("Parameter '{}' must be a valid UUID", key), "BAD_REQUEST")),
        None => Ok(None),
    }
}

fn require_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, AppError> {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::bad_request(format!("Missing required parameter '{}'", key), "BAD_REQUEST"))
}

fn optional_str(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
}

pub async fn execute_tool(
    ctx: &McpToolContext,
    token: &McpTokenRecord,
    name: &str,
    args: &Value,
) -> Result<Value, AppError> {
    if is_write_tool(name) && !token.allows_write() {
        return Err(AppError::forbidden(
            format!("Token '{}' has read-only scope and cannot call '{}'", token.name, name),
            crate::constants::codes::CODE_MCP_SCOPE_DENIED,
        ));
    }

    match name {
        "list_projects" => {
            let projects: Vec<SanitizedProject> = ctx
                .project_service
                .list_projects()
                .await?
                .into_iter()
                .map(SanitizedProject::from)
                .collect();
            Ok(json!({ "count": projects.len(), "projects": projects }))
        }
        "get_project" => {
            let project = if let Some(slug) = optional_str(args, "slug") {
                ctx.project_service.get_project_by_slug(&slug).await?
            } else if let Some(pid) = parse_optional_uuid(args, "project_id")? {
                ctx.project_service.get_project(pid).await?
            } else {
                return Err(AppError::bad_request(
                    "Either 'slug' or 'project_id' is required",
                    "BAD_REQUEST",
                ));
            };
            let services: Vec<SanitizedService> = ctx
                .project_service
                .list_services(project.id)
                .await?
                .into_iter()
                .map(SanitizedService::from)
                .collect();
            Ok(json!({
                "project": SanitizedProject::from(project),
                "services": services
            }))
        }
        "list_services" => {
            let services = if let Some(pid) = parse_optional_uuid(args, "project_id")? {
                ctx.project_service.list_services(pid).await?
            } else if let Some(slug) = optional_str(args, "project_slug") {
                let project = ctx.project_service.get_project_by_slug(&slug).await?;
                ctx.project_service.list_services(project.id).await?
            } else {
                ctx.project_service.list_all_services().await?
            };
            let sanitized: Vec<SanitizedService> = services.into_iter().map(SanitizedService::from).collect();
            Ok(json!({ "count": sanitized.len(), "services": sanitized }))
        }
        "list_pipelines" => {
            let project_id = parse_optional_uuid(args, "project_id")?;
            let service_id = parse_optional_uuid(args, "service_id")?;
            let status = optional_str(args, "status");
            let limit = args.get("limit").and_then(|v| v.as_i64()).unwrap_or(20).clamp(1, 100);
            let offset = args.get("offset").and_then(|v| v.as_i64()).unwrap_or(0).max(0);

            let items = ctx
                .pipeline_service
                .list_pipeline_history(project_id, service_id, status.as_deref(), limit, offset)
                .await?;
            let total = ctx
                .pipeline_service
                .count_pipeline_history(project_id, service_id, status.as_deref())
                .await?;

            Ok(json!({
                "total": total,
                "limit": limit,
                "offset": offset,
                "pipelines": items
            }))
        }
        "get_pipeline" => {
            let pipeline_id = parse_uuid(args, "pipeline_id")?;
            let detail = ctx.pipeline_service.get_pipeline_detail(pipeline_id).await?;
            Ok(serde_json::to_value(detail).unwrap_or_else(|_| json!({})))
        }
        "get_job_logs" => {
            let job_id = parse_uuid(args, "job_id")?;
            let tail = args
                .get("tail")
                .and_then(|v| v.as_u64())
                .unwrap_or(200)
                .clamp(1, 1000) as usize;
            let job = ctx.pipeline_service.get_job_detail(job_id).await?;
            let all_logs = ctx.pipeline_service.get_job_logs(job_id).await?;
            let total_lines = all_logs.len();
            let start = total_lines.saturating_sub(tail);
            let lines = &all_logs[start..];

            Ok(json!({
                "job_id": job.id,
                "job_name": job.name,
                "status": job.status,
                "error_message": job.error_message,
                "total_lines": total_lines,
                "returned_lines": lines.len(),
                "logs": lines.join("\n")
            }))
        }
        "list_agents" => {
            let agents: Vec<SanitizedAgent> = ctx
                .agent_service
                .list_agents()
                .await?
                .into_iter()
                .map(SanitizedAgent::from)
                .collect();
            let online = agents.iter().filter(|a| a.status == "online").count();
            Ok(json!({
                "total": agents.len(),
                "online": online,
                "agents": agents
            }))
        }
        "list_secrets" => {
            let scope_filter = optional_str(args, "scope_type");
            let project_filter = parse_optional_uuid(args, "project_id")?;
            let service_filter = parse_optional_uuid(args, "service_id")?;

            let secrets: Vec<_> = ctx
                .secret_service
                .list_secrets_summary()
                .await?
                .into_iter()
                .filter(|s| scope_filter.as_deref().map(|f| s.scope_type == f).unwrap_or(true))
                .filter(|s| project_filter.map(|f| s.project_id == Some(f)).unwrap_or(true))
                .filter(|s| service_filter.map(|f| s.service_id == Some(f)).unwrap_or(true))
                .collect();

            Ok(json!({ "count": secrets.len(), "secrets": secrets }))
        }
        "trigger_pipeline" => {
            let service = if let Some(service_id) = parse_optional_uuid(args, "service_id")? {
                ctx.project_service.get_service(service_id).await?
            } else {
                let project_slug = require_str(args, "project_slug")?;
                let service_slug = require_str(args, "service_slug")?;
                let project = ctx.project_service.get_project_by_slug(project_slug).await?;
                ctx.project_service
                    .get_service_by_slug(project.id, service_slug)
                    .await?
            };

            let git_ref = optional_str(args, "git_ref").unwrap_or_else(|| service.default_branch.clone());
            let inputs: Option<HashMap<String, String>> = args
                .get("inputs")
                .and_then(|v| serde_json::from_value(v.clone()).ok());

            let pipeline = ctx
                .pipeline_service
                .trigger_pipeline(
                    service.project_id,
                    service.id,
                    "mcp",
                    Some(token.user_id),
                    &git_ref,
                    "HEAD",
                    Some(&format!("Triggered via MCP token '{}'", token.name)),
                    inputs,
                    None,
                )
                .await?;

            Ok(json!({
                "message": "Pipeline triggered successfully",
                "pipeline": pipeline
            }))
        }
        "rerun_pipeline" => {
            let pipeline_id = parse_uuid(args, "pipeline_id")?;
            let pipeline = ctx.pipeline_service.rerun_pipeline(pipeline_id).await?;
            Ok(json!({
                "message": "Pipeline re-run triggered successfully",
                "pipeline": pipeline
            }))
        }
        "cancel_pipeline" => {
            let pipeline_id = parse_uuid(args, "pipeline_id")?;
            ctx.pipeline_service.cancel_pipeline(pipeline_id).await?;
            Ok(json!({
                "message": "Pipeline cancelled successfully",
                "pipeline_id": pipeline_id
            }))
        }
        "create_project" => {
            let name = require_str(args, "name")?.to_string();
            let slug = require_str(args, "slug")?.to_string();
            if name.len() < 2 || slug.len() < 2 {
                return Err(AppError::bad_request(
                    "Project name and slug must be at least 2 characters",
                    "VALIDATION_ERROR",
                ));
            }
            let req = CreateProjectRequest {
                name,
                slug,
                description: optional_str(args, "description"),
                exavault_url: None,
                exavault_token: None,
            };
            let project = ctx.project_service.create_project(req).await?;
            Ok(json!({
                "message": "Project created successfully",
                "project": SanitizedProject::from(project)
            }))
        }
        "create_service" => {
            let project_id = if let Some(pid) = parse_optional_uuid(args, "project_id")? {
                pid
            } else if let Some(slug) = optional_str(args, "project_slug") {
                ctx.project_service.get_project_by_slug(&slug).await?.id
            } else {
                return Err(AppError::bad_request(
                    "Either 'project_id' or 'project_slug' is required",
                    "BAD_REQUEST",
                ));
            };

            let path_filters: Option<Vec<String>> = args
                .get("path_filters")
                .and_then(|v| serde_json::from_value(v.clone()).ok());

            let req = CreateServiceRequest {
                name: require_str(args, "name")?.to_string(),
                slug: require_str(args, "slug")?.to_string(),
                repo_url: require_str(args, "repo_url")?.to_string(),
                repo_type: optional_str(args, "repo_type"),
                path_filters,
                tag_prefix: optional_str(args, "tag_prefix"),
                default_branch: optional_str(args, "default_branch"),
                pipeline_file: optional_str(args, "pipeline_file"),
                exavault_url: None,
                exavault_token: None,
            };

            let service = ctx.project_service.create_service(project_id, req).await?;
            Ok(json!({
                "message": "Service created successfully",
                "service": SanitizedService::from(service)
            }))
        }
        "set_secret" => {
            let scope_type = require_str(args, "scope_type")?.to_string();
            if !matches!(scope_type.as_str(), "global" | "project" | "service") {
                return Err(AppError::bad_request(
                    "scope_type must be one of: global, project, service",
                    "VALIDATION_ERROR",
                ));
            }
            let project_id = parse_optional_uuid(args, "project_id")?;
            let service_id = parse_optional_uuid(args, "service_id")?;

            if scope_type == "project" && project_id.is_none() {
                return Err(AppError::bad_request(
                    "project_id is required when scope_type is 'project'",
                    "VALIDATION_ERROR",
                ));
            }
            if scope_type == "service" && (project_id.is_none() || service_id.is_none()) {
                return Err(AppError::bad_request(
                    "project_id and service_id are required when scope_type is 'service'",
                    "VALIDATION_ERROR",
                ));
            }

            let req = CreateSecretRequest {
                scope_type,
                project_id,
                service_id,
                key: require_str(args, "key")?.to_string(),
                value: require_str(args, "value")?.to_string(),
                source: Some("mcp".to_string()),
            };

            let record = ctx.secret_service.create_or_update_secret(req).await?;
            Ok(json!({
                "message": "Secret stored securely",
                "secret": {
                    "id": record.id,
                    "scope_type": record.scope_type,
                    "project_id": record.project_id,
                    "service_id": record.service_id,
                    "key": record.key,
                    "source": record.source,
                    "updated_at": record.updated_at
                }
            }))
        }
        "register_agent" => {
            let name = require_str(args, "name")?.to_string();
            let tags: Vec<String> = args
                .get("tags")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_else(|| vec!["linux".to_string(), "docker".to_string()]);
            if name.len() < 2 {
                return Err(AppError::bad_request(
                    "Agent name must be at least 2 characters",
                    "VALIDATION_ERROR",
                ));
            }
            let agent = ctx
                .agent_service
                .register_agent(RegisterAgentRequest { name, tags })
                .await?;
            Ok(json!({
                "message": "Agent registered successfully. Save the agent_token securely; it is needed to start the worker.",
                "agent": {
                    "id": agent.id,
                    "name": agent.name,
                    "tags": agent.tags,
                    "status": agent.status,
                    "agent_token": agent.agent_token,
                    "created_at": agent.created_at
                }
            }))
        }
        _ => Err(AppError::not_found(
            format!("Unknown MCP tool '{}'", name),
            "NOT_FOUND",
        )),
    }
}
