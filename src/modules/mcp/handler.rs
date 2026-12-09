use axum::{
    extract::{Path, State},
    http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::Value;
use std::sync::Arc;
use uuid::Uuid;

use crate::pkg::{
    auth::jwt::AuthenticatedUser,
    errors::AppError,
    response::BaseResponse,
    validation::ValidatedJson,
};
use super::{
    dto::{CreateMcpTokenRequest, JsonRpcRequest, JsonRpcResponse},
    service::McpService,
};

const HEADER_MCP_SESSION_ID: HeaderName = HeaderName::from_static("mcp-session-id");

fn extract_mcp_token(headers: &HeaderMap) -> Option<String> {
    if let Some(auth) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(stripped) = auth.strip_prefix("Bearer ") {
            let trimmed = stripped.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }

    if let Some(alt) = headers.get("x-mcp-token").and_then(|v| v.to_str().ok()) {
        let trimmed = alt.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }

    None
}

fn attach_session_header(headers: &HeaderMap, resp: &mut Response) {
    let session_id = headers
        .get(&HEADER_MCP_SESSION_ID)
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.trim().is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| Uuid::new_v4().to_string());

    if let Ok(val) = HeaderValue::from_str(&session_id) {
        resp.headers_mut().insert(HEADER_MCP_SESSION_ID, val);
    }
}

/// Streamable HTTP MCP Endpoint: POST /mcp
pub async fn mcp_post_handler(
    State(service): State<Arc<McpService>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let raw_token = match extract_mcp_token(&headers) {
        Some(t) => t,
        None => {
            return (
                StatusCode::UNAUTHORIZED,
                Json(JsonRpcResponse::err(
                    Value::Null,
                    -32001,
                    "Unauthorized: Provide 'Authorization: Bearer <mcp_token>' header",
                    None,
                )),
            )
                .into_response();
        }
    };

    let token = match service.authenticate_token(&raw_token).await {
        Ok(t) => t,
        Err(err) => {
            return (
                StatusCode::UNAUTHORIZED,
                Json(JsonRpcResponse::err(
                    Value::Null,
                    -32001,
                    format!("Unauthorized: {}", err),
                    None,
                )),
            )
                .into_response();
        }
    };

    let parsed: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(JsonRpcResponse::err(
                    Value::Null,
                    -32700,
                    format!("Parse error: {}", e),
                    None,
                )),
            )
                .into_response();
        }
    };

    // Handle JSON-RPC batch array or single request
    if let Value::Array(items) = parsed {
        if items.is_empty() {
            return (
                StatusCode::BAD_REQUEST,
                Json(JsonRpcResponse::err(
                    Value::Null,
                    -32600,
                    "Invalid Request: empty batch",
                    None,
                )),
            )
                .into_response();
        }

        let mut responses = Vec::new();
        for item in items {
            match serde_json::from_value::<JsonRpcRequest>(item) {
                Ok(rpc_req) => {
                    if let Some(res) = service.handle_jsonrpc(&token, rpc_req).await {
                        responses.push(res);
                    }
                }
                Err(e) => {
                    responses.push(JsonRpcResponse::err(
                        Value::Null,
                        -32600,
                        format!("Invalid Request: {}", e),
                        None,
                    ));
                }
            }
        }

        if responses.is_empty() {
            let mut resp = StatusCode::ACCEPTED.into_response();
            attach_session_header(&headers, &mut resp);
            return resp;
        }

        let mut resp = (StatusCode::OK, Json(responses)).into_response();
        attach_session_header(&headers, &mut resp);
        return resp;
    }

    let rpc_req: JsonRpcRequest = match serde_json::from_value(parsed) {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(JsonRpcResponse::err(
                    Value::Null,
                    -32600,
                    format!("Invalid Request: {}", e),
                    None,
                )),
            )
                .into_response();
        }
    };

    match service.handle_jsonrpc(&token, rpc_req).await {
        Some(rpc_resp) => {
            let mut resp = (StatusCode::OK, Json(rpc_resp)).into_response();
            attach_session_header(&headers, &mut resp);
            resp
        }
        None => {
            let mut resp = StatusCode::ACCEPTED.into_response();
            attach_session_header(&headers, &mut resp);
            resp
        }
    }
}

/// Streamable HTTP MCP Endpoint: GET /mcp (server does not open unsolicited SSE streams)
pub async fn mcp_get_handler() -> Response {
    (
        StatusCode::METHOD_NOT_ALLOWED,
        [(header::ALLOW, "POST, DELETE")],
    )
        .into_response()
}

/// Streamable HTTP MCP Endpoint: DELETE /mcp (session close)
pub async fn mcp_delete_handler() -> Response {
    StatusCode::NO_CONTENT.into_response()
}

// ============================================================================
// REST API Handlers for MCP Token Management (/api/v1/mcp/tokens)
// ============================================================================

pub async fn list_tokens_handler(
    State(service): State<Arc<McpService>>,
    user: AuthenticatedUser,
) -> Result<impl IntoResponse, AppError> {
    let tokens = service.list_tokens_for_user(&user).await?;
    Ok(BaseResponse::success(tokens, "MCP tokens retrieved successfully"))
}

pub async fn create_token_handler(
    State(service): State<Arc<McpService>>,
    user: AuthenticatedUser,
    ValidatedJson(payload): ValidatedJson<CreateMcpTokenRequest>,
) -> Result<impl IntoResponse, AppError> {
    let created = service.create_token(user.id, payload).await?;
    Ok(BaseResponse::created(
        created,
        "MCP access token created successfully",
    ))
}

pub async fn revoke_token_handler(
    State(service): State<Arc<McpService>>,
    user: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<impl IntoResponse, AppError> {
    service.revoke_token(id, &user).await?;
    Ok(BaseResponse::success(
        true,
        "MCP access token revoked successfully",
    ))
}
