use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::db::SharedDbManager;
use crate::types::AiStreamEvent;

// JSON-RPC 2.0 types for MCP protocol

#[derive(Debug, Deserialize)]
struct JsonRpcRequest {
    #[allow(dead_code)]
    jsonrpc: String,
    id: Option<serde_json::Value>,
    method: String,
    #[serde(default)]
    params: serde_json::Value,
}

#[derive(Debug, Serialize)]
struct JsonRpcResponse {
    jsonrpc: String,
    id: serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<JsonRpcError>,
}

#[derive(Debug, Serialize)]
struct JsonRpcError {
    code: i64,
    message: String,
}

impl JsonRpcResponse {
    fn success(id: serde_json::Value, result: serde_json::Value) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id,
            result: Some(result),
            error: None,
        }
    }

    fn error(id: serde_json::Value, code: i64, message: String) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id,
            result: None,
            error: Some(JsonRpcError { code, message }),
        }
    }
}

// MCP tool schema definition

fn build_mcp_tools() -> Vec<serde_json::Value> {
    let tools_json: Vec<serde_json::Value> =
        serde_json::from_str(crate::commands::AI_TOOLS_ANTHROPIC).unwrap();
    tools_json
        .into_iter()
        .map(|t| {
            serde_json::json!({
                "name": t["name"],
                "description": t["description"],
                "inputSchema": t["input_schema"],
            })
        })
        .collect()
}

/// A tool result captured by the MCP server for persistence.
#[derive(Debug, Clone)]
pub struct CapturedToolResult {
    pub tool_use_id: String,
    pub tool_name: String,
    pub content: String,
    pub is_error: bool,
}

/// Per-conversation context needed by the MCP handler to execute tools.
/// Stored in a shared map keyed by connection_id.
pub struct McpConversationContext {
    pub on_event: tauri::ipc::Channel<AiStreamEvent>,
    pub app_handle: tauri::AppHandle,
    pub tool_results: std::sync::Mutex<Vec<CapturedToolResult>>,
}

pub type ConversationMapHandle = Arc<Mutex<HashMap<String, Arc<McpConversationContext>>>>;

#[derive(Clone)]
struct McpState {
    db: SharedDbManager,
    conversations: ConversationMapHandle,
}

/// Register a conversation context so the MCP server can dispatch UI actions
/// and tool results for this connection_id.
pub async fn register_conversation(
    conversations: &ConversationMapHandle,
    connection_id: &str,
    ctx: McpConversationContext,
) {
    let mut map = conversations.lock().await;
    map.insert(connection_id.to_string(), Arc::new(ctx));
}

/// Remove the conversation context when the Claude CLI session ends.
pub async fn unregister_conversation(conversations: &ConversationMapHandle, connection_id: &str) {
    let mut map = conversations.lock().await;
    map.remove(connection_id);
}

/// Start the MCP HTTP server. Returns the bound address and the conversation map
/// for registering/unregistering contexts.
pub async fn start_mcp_server(
    db: SharedDbManager,
) -> Result<(SocketAddr, ConversationMapHandle), String> {
    let conversations: ConversationMapHandle = Arc::new(Mutex::new(HashMap::new()));
    let state = McpState {
        db,
        conversations: conversations.clone(),
    };

    let app = Router::new()
        .route("/mcp/{connection_id}", post(handle_mcp_post))
        .route("/mcp/{connection_id}", get(handle_mcp_get))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("Failed to bind MCP server: {}", e))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("Failed to get MCP server address: {}", e))?;

    log::info!("[MCP] Server starting on {}", addr);

    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app).await {
            log::error!("[MCP] Server error: {}", e);
        }
    });

    Ok((addr, conversations))
}

async fn handle_mcp_get(
    Path(_connection_id): Path<String>,
    _headers: HeaderMap,
    State(_state): State<McpState>,
) -> impl IntoResponse {
    // SSE endpoint for server-initiated messages.
    // Claude CLI may open this but we don't need to push anything proactively.
    // Return 200 with an empty SSE stream that stays open.
    let stream = async_stream::stream! {
        // Keep-alive: yield nothing, just hold the connection
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            yield Ok::<_, std::convert::Infallible>(
                axum::response::sse::Event::default().comment("keepalive")
            );
        }
    };
    axum::response::sse::Sse::new(stream)
}

async fn handle_mcp_post(
    Path(connection_id): Path<String>,
    State(state): State<McpState>,
    _headers: HeaderMap,
    Json(request): Json<JsonRpcRequest>,
) -> impl IntoResponse {
    log::info!(
        "[MCP] POST /mcp/{} method={} id={:?}",
        connection_id,
        request.method,
        request.id
    );

    let id = request.id.unwrap_or(serde_json::Value::Null);

    let response = match request.method.as_str() {
        "initialize" => {
            JsonRpcResponse::success(
                id,
                serde_json::json!({
                    "protocolVersion": "2025-03-26",
                    "capabilities": {
                        "tools": {}
                    },
                    "serverInfo": {
                        "name": "selekt",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            )
        }

        "notifications/initialized" | "notifications/cancelled" => {
            return (StatusCode::ACCEPTED, "").into_response();
        }

        "tools/list" => {
            let tools = build_mcp_tools();
            JsonRpcResponse::success(id, serde_json::json!({ "tools": tools }))
        }

        "tools/call" => {
            let tool_name = request.params["name"]
                .as_str()
                .unwrap_or("")
                .to_string();
            let arguments = request.params.get("arguments").cloned()
                .unwrap_or(serde_json::json!({}));

            log::info!(
                "[MCP] tools/call: {} args={}",
                tool_name,
                serde_json::to_string(&arguments).unwrap_or_default()
            );

            let conversations = state.conversations.lock().await;
            let ctx = conversations.get(&connection_id).cloned();
            drop(conversations);

            if let Some(ref ctx) = ctx {
                let _ = ctx.on_event.send(crate::types::AiStreamEvent::ToolCall {
                    name: tool_name.clone(),
                    input: arguments.to_string(),
                });
            }

            let result = if let Some(ref ctx) = ctx {
                crate::commands::execute_tool_public(
                    &ctx.app_handle,
                    &state.db,
                    &connection_id,
                    &tool_name,
                    &arguments,
                    &ctx.on_event,
                )
                .await
            } else {
                Err(format!(
                    "No active conversation for connection {}",
                    connection_id
                ))
            };

            if let Some(ref ctx) = ctx {
                let (summary, full_result, is_err) = match &result {
                    Ok(text) => (crate::commands::truncate_utf8_public(text, 200), text.clone(), false),
                    Err(e) => { let msg = format!("Error: {}", e); (msg.clone(), msg, true) }
                };
                let _ = ctx.on_event.send(crate::types::AiStreamEvent::ToolResult {
                    name: tool_name.clone(),
                    summary,
                });
                // Capture for persistence by the Claude CLI handler
                let tool_use_id = request.params.get("_meta")
                    .and_then(|m| m.get("toolUseId"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if let Ok(mut buf) = ctx.tool_results.lock() {
                    buf.push(CapturedToolResult {
                        tool_use_id,
                        tool_name: tool_name.clone(),
                        content: crate::commands::truncate_utf8_public(&full_result, 2000),
                        is_error: is_err,
                    });
                }
            }

            match result {
                Ok(text) => JsonRpcResponse::success(
                    id,
                    serde_json::json!({
                        "content": [{"type": "text", "text": text}]
                    }),
                ),
                Err(e) => JsonRpcResponse::success(
                    id,
                    serde_json::json!({
                        "content": [{"type": "text", "text": format!("Error: {}", e)}],
                        "isError": true
                    }),
                ),
            }
        }

        "ping" => JsonRpcResponse::success(id, serde_json::json!({})),

        _ => JsonRpcResponse::error(id, -32601, format!("Method not found: {}", request.method)),
    };

    Json(response).into_response()
}
