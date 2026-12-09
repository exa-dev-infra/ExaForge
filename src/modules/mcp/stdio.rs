use reqwest::Client;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use super::dto::JsonRpcResponse;

/// Runs a local stdio-to-HTTP MCP bridge that forwards newline-delimited JSON-RPC
/// messages from stdin to a remote ExaForge `/mcp` endpoint and writes responses to stdout.
pub async fn run_stdio_bridge(
    server_url: &str,
    token: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let endpoint = normalize_mcp_url(server_url);
    let client = Client::new();
    let mut session_id: Option<String> = None;

    let stdin = tokio::io::stdin();
    let mut stdout = tokio::io::stdout();
    let mut lines = BufReader::new(stdin).lines();

    while let Some(line) = lines.next_line().await? {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let mut req_builder = client
            .post(&endpoint)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .header("Authorization", format!("Bearer {}", token))
            .body(trimmed.to_string());

        if let Some(ref sid) = session_id {
            req_builder = req_builder.header("Mcp-Session-Id", sid);
        }

        match req_builder.send().await {
            Ok(resp) => {
                if let Some(sid) = resp
                    .headers()
                    .get("mcp-session-id")
                    .and_then(|v| v.to_str().ok())
                {
                    session_id = Some(sid.to_string());
                }

                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();

                // 202 Accepted (notifications) or empty body -> nothing to write to stdout
                if status == reqwest::StatusCode::ACCEPTED || body.trim().is_empty() {
                    continue;
                }

                // Compact to single-line JSON for stdio MCP framing
                let single_line = match serde_json::from_str::<Value>(&body) {
                    Ok(v) => serde_json::to_string(&v).unwrap_or(body),
                    Err(_) => {
                        let err_resp = JsonRpcResponse::err(
                            extract_id(trimmed),
                            -32000,
                            format!("HTTP {} from ExaForge MCP endpoint: {}", status.as_u16(), body),
                            None,
                        );
                        serde_json::to_string(&err_resp)?
                    }
                };

                stdout.write_all(single_line.as_bytes()).await?;
                stdout.write_all(b"\n").await?;
                stdout.flush().await?;
            }
            Err(err) => {
                let err_resp = JsonRpcResponse::err(
                    extract_id(trimmed),
                    -32000,
                    format!("Failed to reach ExaForge MCP endpoint '{}': {}", endpoint, err),
                    None,
                );
                let line_out = serde_json::to_string(&err_resp)?;
                stdout.write_all(line_out.as_bytes()).await?;
                stdout.write_all(b"\n").await?;
                stdout.flush().await?;
            }
        }
    }

    Ok(())
}

pub fn normalize_mcp_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.ends_with("/mcp") {
        trimmed.to_string()
    } else {
        format!("{}/mcp", trimmed)
    }
}

fn extract_id(raw_json: &str) -> Value {
    serde_json::from_str::<Value>(raw_json)
        .ok()
        .and_then(|v| v.get("id").cloned())
        .unwrap_or(Value::Null)
}
