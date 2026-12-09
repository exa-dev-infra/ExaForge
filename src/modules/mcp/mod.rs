pub mod dto;
pub mod handler;
pub mod repository;
pub mod service;
pub mod stdio;
pub mod tools;

use axum::{
    routing::{delete, get, post},
    Router,
};
use std::sync::Arc;

use self::{
    handler::{
        create_token_handler, list_tokens_handler, mcp_delete_handler, mcp_get_handler,
        mcp_post_handler, revoke_token_handler,
    },
    service::McpService,
};

/// Public Streamable HTTP MCP endpoint (`/mcp`), authenticated by MCP Bearer token.
pub fn mcp_protocol_router(service: Arc<McpService>) -> Router {
    Router::new()
        .route(
            "/mcp",
            post(mcp_post_handler)
                .get(mcp_get_handler)
                .delete(mcp_delete_handler),
        )
        .with_state(service)
}

/// Authenticated REST API endpoints for managing MCP tokens (`/api/v1/mcp/tokens`).
pub fn mcp_tokens_router(service: Arc<McpService>) -> Router {
    Router::new()
        .route("/tokens", get(list_tokens_handler).post(create_token_handler))
        .route("/tokens/:id", delete(revoke_token_handler))
        .with_state(service)
}
