use axum::{
    body::Body,
    http::{header, Method, Request, StatusCode},
};
use std::sync::Arc;
use tower::ServiceExt;
use uuid::Uuid;

use exaforge::{
    build_app,
    config::AppConfig,
    pkg::{
        auth::jwt::{generate_token_pair, get_jwt_secret},
        realtime::RealtimeHub,
    },
};

fn build_test_router() -> axum::Router {
    let mut cfg = AppConfig::from_env();
    cfg.idempotency_enabled = false;
    let pool = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://postgres:postgres@localhost:5432/exaforge_test")
        .expect("lazy pool");
    let hub = Arc::new(RealtimeHub::default());
    build_app(cfg, pool, hub)
}

fn bearer_for_role(role: &str) -> String {
    let secret = get_jwt_secret();
    let pair = generate_token_pair(
        &Uuid::new_v4(),
        &format!("{}@exaforge.local", role),
        role,
        &secret,
        15,
    )
    .expect("generate jwt");
    format!("Bearer {}", pair.access_token)
}

#[tokio::test]
async fn test_unauthenticated_api_and_mcp_endpoints_are_blocked() {
    let app = build_test_router();

    let endpoints = vec![
        (Method::GET, "/api/v1/projects"),
        (Method::POST, "/api/v1/projects"),
        (Method::GET, "/api/v1/pipelines"),
        (Method::GET, "/api/v1/secrets"),
        (Method::POST, "/api/v1/secrets"),
        (Method::GET, "/api/v1/agents"),
        (Method::POST, "/api/v1/agents"),
        (Method::GET, "/api/v1/users"),
        (Method::POST, "/api/v1/users"),
        (Method::POST, "/api/v1/auth/register"),
        (Method::GET, "/api/v1/mcp/tokens"),
        (Method::POST, "/api/v1/mcp/tokens"),
        (Method::GET, "/api/v1/rbac/roles"),
        (Method::POST, "/api/v1/realtime/broadcast"),
        (Method::GET, "/api/v1/realtime/sse"),
        (Method::POST, "/mcp"),
    ];

    for (method, uri) in endpoints {
        let req = Request::builder()
            .method(method.clone())
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .unwrap();

        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::UNAUTHORIZED,
            "Expected 401 UNAUTHORIZED for {} {}, got {}",
            method,
            uri,
            resp.status()
        );
    }
}

#[tokio::test]
async fn test_unauthenticated_web_dashboard_redirects_to_login() {
    let app = build_test_router();

    for path in ["/", "/projects", "/pipelines", "/agents", "/secrets", "/users", "/mcp-access"] {
        let req = Request::builder()
            .method(Method::GET)
            .uri(path)
            .body(Body::empty())
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert!(
            resp.status().is_redirection(),
            "Expected redirect for {}, got {}",
            path,
            resp.status()
        );
        let loc = resp.headers().get(header::LOCATION).unwrap().to_str().unwrap();
        assert!(loc.starts_with("/login"), "Expected redirect to /login, got {}", loc);
    }

    let login_req = Request::builder()
        .method(Method::GET)
        .uri("/login")
        .body(Body::empty())
        .unwrap();
    let login_resp = app.oneshot(login_req).await.unwrap();
    assert_eq!(login_resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_viewer_cannot_perform_write_or_mint_write_mcp_token() {
    let app = build_test_router();
    let viewer_auth = bearer_for_role("viewer");

    let blocked_for_viewer = vec![
        (
            Method::POST,
            "/api/v1/projects",
            r#"{"name":"Test","slug":"test"}"#,
        ),
        (
            Method::POST,
            "/api/v1/secrets",
            r#"{"scope_type":"global","key":"FOO","value":"bar"}"#,
        ),
        (
            Method::POST,
            "/api/v1/agents",
            r#"{"name":"runner","tags":["linux"]}"#,
        ),
        (
            Method::POST,
            "/api/v1/mcp/tokens",
            r#"{"name":"escalate","scope":"write"}"#,
        ),
        (
            Method::POST,
            "/api/v1/auth/register",
            r#"{"name":"Hacker","email":"h@x.com","password":"password123"}"#,
        ),
    ];

    for (method, uri, body) in blocked_for_viewer {
        let req = Request::builder()
            .method(method.clone())
            .uri(uri)
            .header(header::AUTHORIZATION, &viewer_auth)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::FORBIDDEN,
            "Expected 403 FORBIDDEN for viewer on {} {}, got {}",
            method,
            uri,
            resp.status()
        );
    }
}

#[tokio::test]
async fn test_developer_cannot_perform_admin_actions() {
    let app = build_test_router();
    let dev_auth = bearer_for_role("developer");

    let admin_only = vec![
        (Method::GET, "/api/v1/users", ""),
        (Method::DELETE, "/api/v1/projects/demo-slug", ""),
        (
            Method::POST,
            "/api/v1/agents",
            r#"{"name":"runner","tags":["linux"]}"#,
        ),
        (
            Method::POST,
            "/api/v1/auth/register",
            r#"{"name":"New","email":"n@x.com","password":"password123"}"#,
        ),
        (
            Method::POST,
            "/api/v1/realtime/broadcast",
            r#"{"message":"hi"}"#,
        ),
    ];

    for (method, uri, body) in admin_only {
        let req = Request::builder()
            .method(method.clone())
            .uri(uri)
            .header(header::AUTHORIZATION, &dev_auth)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::FORBIDDEN,
            "Expected 403 FORBIDDEN for developer on {} {}, got {}",
            method,
            uri,
            resp.status()
        );
    }
}
