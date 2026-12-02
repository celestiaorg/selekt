use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};
use tokio::sync::Mutex;

use crate::ai::tools::{self, truncate_utf8, Tool, Toolset};
use crate::recorder::SharedRecorder;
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

/// Per-conversation context needed by the MCP handler to execute tools.
/// Stored in a shared map keyed by a per-conversation id, so concurrent chats
/// on the same connection don't overwrite each other.
pub struct McpConversationContext {
    connection_id: String,
    toolset: Toolset,
    on_event: tauri::ipc::Channel<AiStreamEvent>,
    app_handle: tauri::AppHandle,
    /// Records tool calls into the chat for agents whose own stream does not carry
    /// them (Codex, ACP). `None` when the stream does (Claude Code) or nothing persists.
    recorder: Option<SharedRecorder>,
}

pub type ConversationMapHandle = Arc<Mutex<HashMap<String, Arc<McpConversationContext>>>>;

#[derive(Clone)]
struct McpState {
    conversations: ConversationMapHandle,
}

/// A conversation registered with the MCP server for one agent turn: the
/// agent reaches `toolset` on `connection_id` at `url`. Call `close` when the
/// turn ends.
pub struct McpSession {
    pub key: String,
    pub url: String,
    conversations: ConversationMapHandle,
}

impl McpSession {
    pub async fn open(
        app: &AppHandle,
        connection_id: &str,
        toolset: Toolset,
        on_event: Option<&Channel<AiStreamEvent>>,
        recorder: Option<SharedRecorder>,
    ) -> Self {
        let state = app.state::<crate::McpServerState>();
        let conversations = state.conversations.clone();
        let key = uuid::Uuid::new_v4().to_string();
        let ctx = McpConversationContext {
            connection_id: connection_id.to_string(),
            toolset,
            on_event: on_event
                .cloned()
                .unwrap_or_else(|| Channel::new(|_| Ok(()))),
            app_handle: app.clone(),
            recorder,
        };
        conversations
            .lock()
            .await
            .insert(key.clone(), Arc::new(ctx));
        Self {
            url: format!("http://{}/mcp/{}", state.addr, key),
            key,
            conversations,
        }
    }

    pub async fn close(self) {
        self.conversations.lock().await.remove(&self.key);
    }
}

/// Start the MCP HTTP server. Returns the bound address and the conversation map
/// for registering/unregistering contexts.
pub async fn start_mcp_server() -> Result<(SocketAddr, ConversationMapHandle), String> {
    let conversations: ConversationMapHandle = Arc::new(Mutex::new(HashMap::new()));
    let state = McpState {
        conversations: conversations.clone(),
    };

    let app = Router::new()
        .route("/mcp/{key}", post(handle_mcp_post))
        .route("/mcp/{key}", get(handle_mcp_get))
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
    Path(_key): Path<String>,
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
    Path(key): Path<String>,
    State(state): State<McpState>,
    _headers: HeaderMap,
    Json(request): Json<JsonRpcRequest>,
) -> impl IntoResponse {
    log::info!(
        "[MCP] POST /mcp/{} method={} id={:?}",
        key,
        request.method,
        request.id
    );

    let id = request.id.unwrap_or(serde_json::Value::Null);

    let response = match request.method.as_str() {
        "initialize" => JsonRpcResponse::success(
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
        ),

        "notifications/initialized" | "notifications/cancelled" => {
            return (StatusCode::ACCEPTED, "").into_response();
        }

        "tools/list" => {
            let toolset = state
                .conversations
                .lock()
                .await
                .get(&key)
                .map(|ctx| ctx.toolset);
            let tools: Vec<_> = toolset
                .into_iter()
                .flat_map(Toolset::tools)
                .map(Tool::to_mcp)
                .collect();
            JsonRpcResponse::success(id, serde_json::json!({ "tools": tools }))
        }

        "tools/call" => {
            let tool_name = request.params["name"].as_str().unwrap_or("").to_string();
            let arguments = request
                .params
                .get("arguments")
                .cloned()
                .unwrap_or(serde_json::json!({}));

            log::info!(
                "[MCP] tools/call: {} args={}",
                tool_name,
                serde_json::to_string(&arguments).unwrap_or_default()
            );

            let conversations = state.conversations.lock().await;
            let ctx = conversations.get(&key).cloned();
            drop(conversations);

            let tool_use_id = request.params["_meta"]["toolUseId"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| format!("mcp-{}", uuid::Uuid::now_v7()));
            let recorder = ctx.as_ref().and_then(|c| c.recorder.clone());
            if let Some(ref ctx) = ctx {
                let _ = ctx.on_event.send(crate::types::AiStreamEvent::ToolCall {
                    name: tool_name.clone(),
                    input: arguments.to_string(),
                });
            }
            if let Some(r) = &recorder {
                r.lock()
                    .unwrap()
                    .tool_use(&tool_use_id, &tool_name, arguments.clone());
            }

            let result = if let Some(ref ctx) = ctx {
                tools::execute(
                    &ctx.app_handle,
                    &ctx.connection_id,
                    ctx.toolset,
                    &tool_name,
                    &arguments,
                    Some(&ctx.on_event),
                )
                .await
            } else {
                Err(format!("No active conversation {}", key))
            };

            if let Some(ref ctx) = ctx {
                let (summary, full_result, is_err) = match &result {
                    Ok(text) => (truncate_utf8(text, 200), text.clone(), false),
                    Err(e) => {
                        let msg = format!("Error: {}", e);
                        (msg.clone(), msg, true)
                    }
                };
                let _ = ctx.on_event.send(crate::types::AiStreamEvent::ToolResult {
                    name: tool_name.clone(),
                    summary,
                });
                if let Some(r) = &recorder {
                    r.lock()
                        .unwrap()
                        .tool_result(&tool_use_id, &full_result, is_err);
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
