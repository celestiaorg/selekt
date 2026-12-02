//! OpenAI-compatible `/chat/completions` client. Streams when the turn has an
//! event channel and runs Selekt's tools in-process.

use serde_json::{json, Value};
use tauri::ipc::Channel;

use super::tools::{self, truncate_utf8};
use super::{send, AgentModel, ProviderConfig, ProviderStatus, Turn};
use crate::app_db::LlmMessageWithContents;
use crate::recorder::SharedRecorder;
use crate::types::{AiStreamEvent, TokenUsage};

const DEFAULT_BASE: &str = "https://api.openai.com/v1";

fn base_url<'a>(cfg: &ProviderConfig<'a>) -> &'a str {
    cfg.base_url.unwrap_or(DEFAULT_BASE).trim_end_matches('/')
}

#[derive(Default)]
struct Reply {
    content: String,
    /// `(id, name, arguments)`
    tool_calls: Vec<(String, String, String)>,
    usage: TokenUsage,
}

impl Reply {
    fn message(&self) -> Value {
        let mut msg = json!({"role": "assistant"});
        if !self.content.is_empty() {
            msg["content"] = json!(self.content);
        }
        if !self.tool_calls.is_empty() {
            msg["tool_calls"] = self.tool_calls.iter()
                .map(|(id, name, args)| json!({"id": id, "type": "function", "function": {"name": name, "arguments": args}}))
                .collect();
        }
        msg
    }
}

pub(super) async fn run(cfg: &ProviderConfig<'_>, turn: &Turn<'_>) -> Result<super::Reply, String> {
    let mut usage = TokenUsage::default();
    let done = |text: String, usage: TokenUsage| super::Reply {
        text,
        usage,
        session: None,
    };
    let streaming = turn.on_event.is_some();
    let finish = turn.tools.as_ref().and_then(|s| s.toolset.finish());
    let (default_model, temperature) = if streaming {
        ("gpt-4o", 0.3)
    } else {
        ("gpt-4o-mini", 0.2)
    };
    let model = cfg.model.unwrap_or(default_model);
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(if finish.is_some() {
            30
        } else {
            120
        }))
        .build()
        .map_err(|e| e.to_string())?;
    let url = format!("{}/chat/completions", base_url(cfg));

    let mut messages = vec![json!({"role": "system", "content": turn.system})];
    messages.extend(history_to_openai(turn.history));
    messages.push(json!({"role": "user", "content": turn.prompt}));
    let tools: Vec<Value> = turn
        .tools
        .iter()
        .flat_map(|s| s.toolset.tools())
        .chain(finish.map(|f| &f.tool))
        .map(tools::Tool::to_openai)
        .collect();
    let max_rounds = if finish.is_some() { 6 } else { 50 };

    let mut text = String::new();
    for round in 0..max_rounds {
        log::info!(
            "[AI] OpenAI round {}/{} (model={})",
            round + 1,
            max_rounds,
            model
        );
        let mut body = json!({"model": model, "messages": messages, "temperature": temperature});
        if streaming {
            body["stream"] = json!(true);
            body["stream_options"] = json!({"include_usage": true});
        }
        if !tools.is_empty() {
            body["tools"] = json!(tools);
        }
        let reply = complete(
            &http,
            &url,
            cfg.api_key,
            &body,
            turn.on_event,
            turn.recorder,
        )
        .await?;
        usage += reply.usage;
        text.push_str(&reply.content);
        messages.push(reply.message());
        let Some(scope) = turn.tools.as_ref().filter(|_| !reply.tool_calls.is_empty()) else {
            return Ok(done(
                if finish.is_some() {
                    reply.content
                } else {
                    text
                },
                usage,
            ));
        };

        for (id, name, args) in &reply.tool_calls {
            let input: Value = serde_json::from_str(args).unwrap_or_else(|e| {
                log::warn!(
                    "[AI] Failed to parse tool input for '{}': {} (raw: '{}')",
                    name,
                    e,
                    args
                );
                json!({})
            });
            if finish.is_some_and(|f| f.tool.name == name) {
                return Ok(done(input.to_string(), usage));
            }
            log::info!("[AI] Tool call: {} (id={})", name, id);
            send(
                turn.on_event,
                AiStreamEvent::ToolCall {
                    name: name.clone(),
                    input: args.clone(),
                },
            );
            if let Some(r) = turn.recorder {
                r.lock().unwrap().tool_use(id, name, input.clone());
            }
            let start = std::time::Instant::now();
            let result = tools::execute(
                scope.app,
                scope.connection_id,
                scope.toolset,
                name,
                &input,
                turn.on_event,
            )
            .await;
            let is_error = result.is_err();
            let result = result.unwrap_or_else(|e| format!("Error: {}", e));
            if let Some(r) = turn.recorder {
                r.lock().unwrap().tool_result(id, &result, is_error);
            }
            log::info!(
                "[AI] Tool '{}' completed in {}ms ({} bytes)",
                name,
                start.elapsed().as_millis(),
                result.len()
            );
            send(
                turn.on_event,
                AiStreamEvent::ToolResult {
                    name: name.clone(),
                    summary: truncate_utf8(&result, 200),
                },
            );
            let content = if finish.is_some() {
                truncate_utf8(&result, 4000)
            } else {
                result
            };
            messages.push(json!({"role": "tool", "tool_call_id": id, "content": content}));
        }
        if round + 1 < max_rounds {
            send(turn.on_event, AiStreamEvent::Thinking);
        }
    }

    let Some(finish) = finish else {
        log::warn!("[AI] OpenAI hit tool round limit ({})", max_rounds);
        send(
            turn.on_event,
            AiStreamEvent::ToolLimitReached { rounds: max_rounds },
        );
        return Ok(done(text, usage));
    };
    let body = json!({
        "model": model,
        "messages": messages,
        "tools": tools,
        "tool_choice": {"type": "function", "function": {"name": finish.tool.name}},
        "temperature": temperature,
    });
    match complete(&http, &url, cfg.api_key, &body, None, None).await {
        Ok(reply) => match reply.tool_calls.first() {
            Some((_, _, args)) => {
                let answer = serde_json::from_str(args)
                    .unwrap_or_else(|_| json!({}))
                    .to_string();
                Ok(done(answer, usage))
            }
            None => Err(finish.exhausted.to_string()),
        },
        Err(_) => Err(finish.exhausted.to_string()),
    }
}

/// Reasoning text in a chat-completions delta: `reasoning_content` (DeepSeek, Qwen,
/// vLLM) or `reasoning` (OpenRouter, Ollama).
fn reasoning_delta(delta: &Value) -> Option<&str> {
    delta["reasoning_content"]
        .as_str()
        .or_else(|| delta["reasoning"].as_str())
        .filter(|t| !t.is_empty())
}

/// One `/chat/completions` request. Streams text deltas to `on_event` and
/// text and thinking to `recorder` when set.
async fn complete(
    http: &reqwest::Client,
    url: &str,
    api_key: &str,
    body: &Value,
    on_event: Option<&Channel<AiStreamEvent>>,
    recorder: Option<&SharedRecorder>,
) -> Result<Reply, String> {
    let record = |f: &dyn Fn(&mut crate::recorder::TurnRecorder)| {
        if let Some(r) = recorder {
            f(&mut r.lock().unwrap());
        }
    };
    let mut resp = http
        .post(url)
        .header("Authorization", format!("Bearer {}", api_key))
        .json(body)
        .send()
        .await
        .map_err(|e| {
            log::error!("[AI] OpenAI request failed: {}", e);
            format!("Request failed: {}", e)
        })?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        log::error!("[AI] OpenAI API error ({}): {}", status, text);
        return Err(format!("OpenAI API error: {}", text));
    }

    let mut reply = Reply::default();
    let Some(ch) = on_event else {
        let json: Value = resp
            .json()
            .await
            .map_err(|e| format!("Parse error: {}", e))?;
        if let Some(error) = json.get("error") {
            return Err(format!("API error: {}", error));
        }
        let message = &json["choices"][0]["message"];
        reply.usage = TokenUsage::openai(&json["usage"]);
        reply.content = message["content"].as_str().unwrap_or("").to_string();
        record(&|r| r.text(&reply.content));
        reply.tool_calls = message["tool_calls"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|tc| {
                (
                    tc["id"].as_str().unwrap_or("").to_string(),
                    tc["function"]["name"].as_str().unwrap_or("").to_string(),
                    tc["function"]["arguments"]
                        .as_str()
                        .unwrap_or("{}")
                        .to_string(),
                )
            })
            .collect();
        return Ok(reply);
    };

    let mut buf = String::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
        buf.push_str(&String::from_utf8_lossy(&chunk));
        while let Some(pos) = buf.find('\n') {
            let line: String = buf.drain(..=pos).collect();
            let Some(data) = line.trim().strip_prefix("data: ") else {
                continue;
            };
            let Ok(json) = serde_json::from_str::<Value>(data) else {
                continue;
            };
            if json["usage"].is_object() {
                reply.usage += TokenUsage::openai(&json["usage"]);
            }
            let delta = &json["choices"][0]["delta"];
            if let Some(t) = reasoning_delta(delta) {
                record(&|r| r.thinking(t));
            }
            if let Some(t) = delta["content"].as_str().filter(|t| !t.is_empty()) {
                reply.content.push_str(t);
                record(&|r| r.text(t));
                let _ = ch.send(AiStreamEvent::Delta {
                    content: t.to_string(),
                });
            }
            for tc in delta["tool_calls"].as_array().into_iter().flatten() {
                let idx = tc["index"].as_u64().unwrap_or(0) as usize;
                if reply.tool_calls.len() <= idx {
                    reply.tool_calls.resize(idx + 1, Default::default());
                }
                let call = &mut reply.tool_calls[idx];
                if let Some(id) = tc["id"].as_str() {
                    call.0 = id.to_string();
                }
                call.1
                    .push_str(tc["function"]["name"].as_str().unwrap_or(""));
                call.2
                    .push_str(tc["function"]["arguments"].as_str().unwrap_or(""));
            }
        }
    }
    Ok(reply)
}

/// Convert loaded LLM thread messages into OpenAI-compatible message format, rebuilt
/// as they were sent (prompts with their `<context>`) so endpoint prefix caches hit.
/// Thinking stays out: chat-completions endpoints don't take it back.
pub(super) fn history_to_openai(messages: &[LlmMessageWithContents]) -> Vec<Value> {
    let mut result = Vec::new();
    for msg in messages {
        match msg.role.as_str() {
            "user" => {
                let first_type = msg
                    .contents
                    .first()
                    .map(|c| c.content_type.as_str())
                    .unwrap_or("");
                if first_type == "tool_result" {
                    for c in &msg.contents {
                        if c.content_type == "tool_result" {
                            let parsed: Value =
                                serde_json::from_str(&c.content).unwrap_or_default();
                            let tool_call_id = parsed["toolUseId"].as_str().unwrap_or_default();
                            let content = parsed["content"].as_str().unwrap_or_default();
                            result.push(json!({"role": "tool", "tool_call_id": tool_call_id, "content": content}));
                        }
                    }
                } else {
                    let field = |kind: &str| {
                        msg.contents
                            .iter()
                            .filter(|c| c.content_type == kind)
                            .filter_map(|c| {
                                serde_json::from_str::<Value>(&c.content).ok()?["text"]
                                    .as_str()
                                    .map(str::to_string)
                            })
                            .collect::<Vec<_>>()
                            .join("\n")
                    };
                    let (text, context) = (field("text"), field("context"));
                    if !text.is_empty() {
                        let content = super::prompts::with_context(
                            &text,
                            Some(context.as_str()).filter(|c| !c.is_empty()),
                        );
                        result.push(json!({"role": "user", "content": content}));
                    }
                }
            }
            "assistant" => {
                let mut text_parts = Vec::new();
                let mut tool_calls = Vec::new();
                for c in &msg.contents {
                    let parsed: Value = serde_json::from_str(&c.content).unwrap_or_default();
                    match c.content_type.as_str() {
                        "text" => {
                            if let Some(t) = parsed["text"].as_str() {
                                if !t.is_empty() {
                                    text_parts.push(t.to_string());
                                }
                            }
                        }
                        "tool_use" => {
                            let id = parsed["id"].as_str().unwrap_or_default();
                            let name = parsed["name"].as_str().unwrap_or_default();
                            let input = &parsed["input"];
                            tool_calls.push(json!({
                                "id": id, "type": "function",
                                "function": {"name": name, "arguments": input.to_string()}
                            }));
                        }
                        _ => {}
                    }
                }
                if text_parts.is_empty() && tool_calls.is_empty() {
                    continue;
                }
                let mut entry = json!({"role": "assistant"});
                if !text_parts.is_empty() {
                    entry["content"] = Value::String(text_parts.join("\n"));
                }
                if !tool_calls.is_empty() {
                    entry["tool_calls"] = Value::Array(tool_calls);
                }
                result.push(entry);
            }
            _ => {}
        }
    }
    result
}
/// Reachability and model list for an OpenAI-compatible endpoint.
pub(super) async fn status(api_key: &str, base_url: &str) -> ProviderStatus {
    let mut st = ProviderStatus {
        installed: true,
        ..Default::default()
    };
    if api_key.trim().is_empty() && base_url.trim().is_empty() {
        st.detail = Some("Add an API key or base URL".into());
        return st;
    }
    let base = if base_url.trim().is_empty() {
        DEFAULT_BASE
    } else {
        base_url.trim()
    };
    let mut req = reqwest::Client::new()
        .get(format!("{}/models", base.trim_end_matches('/')))
        .timeout(std::time::Duration::from_secs(15));
    if !api_key.trim().is_empty() {
        req = req.bearer_auth(api_key.trim());
    }
    let result = async {
        let resp = req.send().await.map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!(
                "{}: {}",
                resp.status(),
                resp.text().await.unwrap_or_default()
            ));
        }
        resp.json::<Value>().await.map_err(|e| e.to_string())
    }
    .await;
    match result {
        Ok(json) => {
            st.connected = true;
            st.detail = Some(base.to_string());
            let mut ids: Vec<&str> = json["data"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|m| m["id"].as_str())
                .collect();
            ids.sort_unstable();
            st.models = ids.into_iter().map(|id| AgentModel::new(id, id)).collect();
        }
        Err(e) => st.detail = Some(e.chars().take(300).collect()),
    }
    st
}
