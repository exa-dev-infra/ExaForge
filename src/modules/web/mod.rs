use askama::Template;
use axum::{
    extract::{Path, Query, State},
    routing::get,
    Router,
};
use serde::Deserialize;
use std::sync::Arc;
use uuid::Uuid;

use crate::{
    modules::{
        agents::{dto::AgentRecord, service::AgentService},
        auth::{
            handler::{create_access_cookie, create_refresh_cookie},
            service::AuthService,
        },
        mcp::{
            dto::{McpTokenSummary, McpToolCatalogItem},
            service::McpService,
            tools::catalog_items as mcp_catalog_items,
        },
        pipelines::{
            dto::{JobRecord, PipelineHistoryItem, PipelineRecord},
            service::PipelineService,
        },
        projects::{
            dto::{ProjectRecord, ServiceRecord},
            service::ProjectService,
        },
        rbac::{dto::RoleRecord, service::RbacService},
        secrets::{dto::SecretSummaryResponse, service::SecretService},
        user::{dto::UserResponse, service::UserService},
    },
    pkg::{auth::jwt::AuthenticatedUser, errors::AppError},
};

#[derive(Template)]
#[template(path = "dashboard.html")]
pub struct DashboardTemplate {
    pub total_projects: usize,
    pub total_services: usize,
    pub online_agents: usize,
    pub total_pipelines: usize,
    pub recent_pipelines: Vec<PipelineRecord>,
}

#[derive(Template)]
#[template(path = "projects.html")]
pub struct ProjectsTemplate {
    pub projects: Vec<ProjectRecord>,
    pub services: Vec<ServiceRecord>,
}

#[derive(Template)]
#[template(path = "pipeline.html")]
pub struct PipelineDetailTemplate {
    pub pipeline: PipelineRecord,
    pub jobs: Vec<JobRecord>,
}

#[derive(Template)]
#[template(path = "pipelines.html")]
pub struct PipelinesHistoryTemplate {
    pub pipelines: Vec<PipelineHistoryItem>,
    pub projects: Vec<ProjectRecord>,
    pub services: Vec<ServiceRecord>,
    pub current_status: Option<String>,
    pub current_project_id: Option<Uuid>,
    pub current_service_id: Option<Uuid>,
    pub current_page: u64,
    pub total_pages: u64,
    pub total_count: i64,
}

impl PipelinesHistoryTemplate {
    pub fn is_selected_project(&self, id: &Uuid) -> bool {
        self.current_project_id.as_ref() == Some(id)
    }

    pub fn is_selected_service(&self, id: &Uuid) -> bool {
        self.current_service_id.as_ref() == Some(id)
    }

    pub fn is_selected_status(&self, status: &str) -> bool {
        self.current_status.as_deref() == Some(status)
    }
}

#[derive(Debug, Deserialize, Default)]
pub struct WebPipelinesQuery {
    pub project_id: Option<Uuid>,
    pub service_id: Option<Uuid>,
    pub status: Option<String>,
    pub page: Option<u64>,
}

#[derive(Template)]
#[template(path = "agents.html")]
pub struct AgentsTemplate {
    pub agents: Vec<AgentRecord>,
}

#[derive(Template)]
#[template(path = "secrets.html")]
pub struct SecretsTemplate {
    pub secrets: Vec<SecretSummaryResponse>,
    pub projects: Vec<ProjectRecord>,
    pub services: Vec<ServiceRecord>,
}

#[derive(Template)]
#[template(path = "users.html")]
pub struct UsersTemplate {
    pub users: Vec<UserResponse>,
    pub roles: Vec<RoleRecord>,
    pub projects: Vec<ProjectRecord>,
    pub services: Vec<ServiceRecord>,
    pub current_user_id: Uuid,
    pub active_users_count: usize,
    pub active_super_admins_count: usize,
}

impl UsersTemplate {
    pub fn is_protected(&self, u: &UserResponse) -> bool {
        if u.id == self.current_user_id {
            return true;
        }
        if u.is_active && self.active_users_count <= 1 {
            return true;
        }
        if u.is_active && u.role == "super_admin" && self.active_super_admins_count <= 1 {
            return true;
        }
        false
    }
}

#[derive(Template)]
#[template(path = "mcp.html")]
pub struct McpTemplate {
    pub tokens: Vec<McpTokenSummary>,
    pub read_tools: Vec<McpToolCatalogItem>,
    pub write_tools: Vec<McpToolCatalogItem>,
    pub can_create_write: bool,
}

#[derive(Template)]
#[template(path = "login.html")]
pub struct LoginTemplate;

#[derive(Clone)]
pub struct WebContext {
    pub project_service: Arc<ProjectService>,
    pub pipeline_service: Arc<PipelineService>,
    pub agent_service: Arc<AgentService>,
    pub secret_service: Arc<SecretService>,
    pub user_service: Arc<UserService>,
    pub rbac_service: Arc<RbacService>,
    pub mcp_service: Arc<McpService>,
    pub auth_service: Arc<AuthService>,
}

pub async fn dashboard_view(
    State(ctx): State<WebContext>,
) -> Result<DashboardTemplate, AppError> {
    let projects = ctx.project_service.list_projects().await?;
    let services = ctx.project_service.list_all_services().await?;
    let agents = ctx.agent_service.list_agents().await?;
    let recent_pipelines = ctx.pipeline_service.list_recent_pipelines(15).await?;

    let online_count = agents.iter().filter(|a| a.status == "online").count();

    Ok(DashboardTemplate {
        total_projects: projects.len(),
        total_services: services.len(),
        online_agents: online_count,
        total_pipelines: recent_pipelines.len(),
        recent_pipelines,
    })
}

pub async fn projects_view(
    State(ctx): State<WebContext>,
) -> Result<ProjectsTemplate, AppError> {
    let projects = ctx.project_service.list_projects().await?;
    let services = ctx.project_service.list_all_services().await?;

    Ok(ProjectsTemplate { projects, services })
}

pub async fn pipeline_detail_view(
    State(ctx): State<WebContext>,
    Path(id): Path<Uuid>,
) -> Result<PipelineDetailTemplate, AppError> {
    let detail = ctx.pipeline_service.get_pipeline_detail(id).await?;
    Ok(PipelineDetailTemplate {
        pipeline: detail.pipeline,
        jobs: detail.jobs,
    })
}

pub async fn pipelines_history_view(
    State(ctx): State<WebContext>,
    Query(query): Query<WebPipelinesQuery>,
) -> Result<PipelinesHistoryTemplate, AppError> {
    let limit = 20i64;
    let page = query.page.unwrap_or(1).max(1);
    let offset = (page - 1) as i64 * limit;

    let clean_status = query.status.as_deref().filter(|s| !s.is_empty() && *s != "all");

    let pipelines = ctx.pipeline_service.list_pipeline_history(
        query.project_id,
        query.service_id,
        clean_status,
        limit,
        offset,
    ).await?;

    let total_count = ctx.pipeline_service.count_pipeline_history(
        query.project_id,
        query.service_id,
        clean_status,
    ).await?;

    let total_pages = if limit == 0 || total_count == 0 {
        1
    } else {
        (total_count as f64 / limit as f64).ceil() as u64
    };

    let projects = ctx.project_service.list_projects().await?;
    let services = ctx.project_service.list_all_services().await?;

    Ok(PipelinesHistoryTemplate {
        pipelines,
        projects,
        services,
        current_status: clean_status.map(|s| s.to_string()),
        current_project_id: query.project_id,
        current_service_id: query.service_id,
        current_page: page,
        total_pages,
        total_count,
    })
}

pub async fn agents_view(
    State(ctx): State<WebContext>,
) -> Result<AgentsTemplate, AppError> {
    let agents = ctx.agent_service.list_agents().await?;
    Ok(AgentsTemplate { agents })
}

pub async fn secrets_view(
    State(ctx): State<WebContext>,
) -> Result<SecretsTemplate, AppError> {
    let secrets = ctx.secret_service.list_secrets_summary().await?;
    let projects = ctx.project_service.list_projects().await?;
    let services = ctx.project_service.list_all_services().await?;
    Ok(SecretsTemplate { secrets, projects, services })
}

pub async fn users_view(
    user: AuthenticatedUser,
    State(ctx): State<WebContext>,
) -> Result<axum::response::Response, AppError> {
    use axum::response::IntoResponse;
    if user.role != "admin" && user.role != "super_admin" {
        return Ok(axum::response::Redirect::to("/").into_response());
    }

    let (users, _, _, _) = ctx
        .user_service
        .list_users(crate::modules::user::dto::ListUsersQuery {
            limit: Some(100),
            ..Default::default()
        })
        .await?;
    let active_users_count = users.iter().filter(|u| u.is_active).count();
    let active_super_admins_count = users
        .iter()
        .filter(|u| u.is_active && u.role == "super_admin")
        .count();
    let roles = ctx.rbac_service.list_roles().await?;
    let projects = ctx.project_service.list_projects().await?;
    let services = ctx.project_service.list_all_services().await?;

    Ok(UsersTemplate {
        users,
        roles,
        projects,
        services,
        current_user_id: user.id,
        active_users_count,
        active_super_admins_count,
    }
    .into_response())
}

pub async fn mcp_access_view(
    user: AuthenticatedUser,
    State(ctx): State<WebContext>,
) -> Result<McpTemplate, AppError> {
    let tokens = ctx.mcp_service.list_tokens_for_user(&user).await?;
    let all_tools = mcp_catalog_items();
    let read_tools = all_tools.iter().filter(|t| t.scope == "read").cloned().collect();
    let write_tools = all_tools.iter().filter(|t| t.scope == "write").cloned().collect();
    let can_create_write = matches!(user.role.as_str(), "developer" | "admin" | "super_admin");

    Ok(McpTemplate {
        tokens,
        read_tools,
        write_tools,
        can_create_write,
    })
}

fn extract_cookie_value(headers: &axum::http::HeaderMap, names: &[&str]) -> Option<String> {
    headers
        .get(axum::http::header::COOKIE)
        .and_then(|h| h.to_str().ok())
        .and_then(|cookie_str| {
            cookie_str.split(';').find_map(|pair| {
                let mut kv = pair.trim().splitn(2, '=');
                let k = kv.next()?;
                let v = kv.next()?;
                if names.contains(&k) && !v.is_empty() {
                    Some(v.to_string())
                } else {
                    None
                }
            })
        })
}

pub async fn login_view(
    State(ctx): State<WebContext>,
    headers: axum::http::HeaderMap,
) -> axum::response::Response {
    use axum::response::IntoResponse;

    let access_token = extract_cookie_value(&headers, &["access_token", "token"]);
    let secret = crate::pkg::auth::jwt::get_jwt_secret();

    if let Some(t) = access_token {
        if crate::pkg::auth::jwt::verify_access_token(&t, &secret).is_ok() {
            return axum::response::Redirect::to("/").into_response();
        }
    }

    // If access token expired but refresh token is still valid, refresh transparently and redirect
    if let Some(refresh_token) = extract_cookie_value(&headers, &["refresh_token"]) {
        let ua = headers
            .get(axum::http::header::USER_AGENT)
            .and_then(|v| v.to_str().ok());
        let ip = headers
            .get("x-forwarded-for")
            .or_else(|| headers.get("x-real-ip"))
            .and_then(|v| v.to_str().ok());

        if let Ok(auth_res) = ctx.auth_service.refresh(&refresh_token, ua, ip).await {
            let mut resp = axum::response::Redirect::to("/").into_response();
            let access_cookie = create_access_cookie(&auth_res.tokens.access_token, false);
            let refresh_cookie = create_refresh_cookie(&auth_res.tokens.refresh_token, false);
            if let Ok(v) = axum::http::HeaderValue::from_str(&access_cookie.to_string()) {
                resp.headers_mut().append(axum::http::header::SET_COOKIE, v);
            }
            if let Ok(v) = axum::http::HeaderValue::from_str(&refresh_cookie.to_string()) {
                resp.headers_mut().append(axum::http::header::SET_COOKIE, v);
            }
            return resp;
        }
    }

    LoginTemplate.into_response()
}

pub async fn web_auth_middleware(
    State(ctx): State<WebContext>,
    mut req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    use axum::response::IntoResponse;

    let access_token = extract_cookie_value(req.headers(), &["access_token", "token"]);
    let secret = crate::pkg::auth::jwt::get_jwt_secret();

    let is_valid = match access_token {
        Some(t) => crate::pkg::auth::jwt::verify_access_token(&t, &secret).is_ok(),
        None => false,
    };

    if is_valid {
        return next.run(req).await;
    }

    // Attempt seamless server-side session refresh if refresh_token cookie is present
    if let Some(refresh_token) = extract_cookie_value(req.headers(), &["refresh_token"]) {
        let ua = req
            .headers()
            .get(axum::http::header::USER_AGENT)
            .and_then(|v| v.to_str().ok())
            .map(ToString::to_string);
        let ip = req
            .headers()
            .get("x-forwarded-for")
            .or_else(|| req.headers().get("x-real-ip"))
            .and_then(|v| v.to_str().ok())
            .map(ToString::to_string);

        if let Ok(auth_res) = ctx
            .auth_service
            .refresh(&refresh_token, ua.as_deref(), ip.as_deref())
            .await
        {
            if let Ok(auth_header) = axum::http::HeaderValue::from_str(&format!(
                "Bearer {}",
                auth_res.tokens.access_token
            )) {
                req.headers_mut()
                    .insert(axum::http::header::AUTHORIZATION, auth_header);
            }

            let mut resp = next.run(req).await;
            let access_cookie = create_access_cookie(&auth_res.tokens.access_token, false);
            let refresh_cookie = create_refresh_cookie(&auth_res.tokens.refresh_token, false);
            if let Ok(v) = axum::http::HeaderValue::from_str(&access_cookie.to_string()) {
                resp.headers_mut().append(axum::http::header::SET_COOKIE, v);
            }
            if let Ok(v) = axum::http::HeaderValue::from_str(&refresh_cookie.to_string()) {
                resp.headers_mut().append(axum::http::header::SET_COOKIE, v);
            }
            return resp;
        }
    }

    let path = req.uri().path();
    let redirect_url = if path != "/" {
        format!("/login?return_to={}", path)
    } else {
        "/login".to_string()
    };
    axum::response::Redirect::to(&redirect_url).into_response()
}

pub fn web_router(ctx: WebContext) -> Router {
    let protected = Router::new()
        .route("/", get(dashboard_view))
        .route("/projects", get(projects_view))
        .route("/pipelines", get(pipelines_history_view))
        .route("/pipelines/:id", get(pipeline_detail_view))
        .route("/agents", get(agents_view))
        .route("/secrets", get(secrets_view))
        .route("/users", get(users_view))
        .route("/mcp-access", get(mcp_access_view))
        .layer(axum::middleware::from_fn_with_state(
            ctx.clone(),
            web_auth_middleware,
        ));

    let public = Router::new().route("/login", get(login_view));

    Router::new()
        .merge(protected)
        .merge(public)
        .with_state(ctx)
}
