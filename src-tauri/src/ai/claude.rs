//! Claude Code (`claude -p --output-format stream-json`). It reaches the
//! database through Selekt's MCP server; this runner records the blocks
//! Claude Code reports, tool calls included, as they happen.

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use super::tools::{self, truncate_utf8};
use super::{drain_stderr, output, send, spawn, AgentModel, Reply, Session, Turn};
use crate::mcp_server::McpSession;
use crate::types::{AiStreamEvent, TokenUsage};

/// Write a temporary MCP config file for this session.
fn write_mcp_config(mcp: &McpSession) -> Result<std::path::PathBuf, String> {
    let config = json!({
        "mcpServers": {
            "selekt": {
                "type": "http",
                "url": mcp.url,
            }
        }
    });

    let tmp_dir = std::env::temp_dir().join("selekt-mcp");
    std::fs::create_dir_all(&tmp_dir).map_err(|e| format!("Failed to create temp dir: {}", e))?;
    let config_path = tmp_dir.join(format!("mcp-{}.json", mcp.key));
    std::fs::write(&config_path, serde_json::to_string_pretty(&config).unwrap())
        .map_err(|e| format!("Failed to write MCP config: {}", e))?;
    Ok(config_path)
}

const FC_OPEN: &str = "<function_calls>";
const FC_CLOSE: &str = "</function_calls>";

/// Incrementally strips Claude's text-based `<function_calls> … </function_calls>`
/// tool-call XML out of a streaming text response so the raw markup is never
/// shown to the user. `push` returns only the prose that is safe to display now;
/// bytes that might be the start of an `<function_calls>` marker are held back
/// until more text arrives.
#[derive(Default)]
struct ToolXmlFilter {
    pending: String,
    in_block: bool,
}

impl ToolXmlFilter {
    fn push(&mut self, chunk: &str) -> String {
        self.pending.push_str(chunk);
        let mut out = String::new();
        loop {
            if self.in_block {
                if let Some(pos) = self.pending.find(FC_CLOSE) {
                    self.pending.drain(..pos + FC_CLOSE.len());
                    self.in_block = false;
                } else {
                    break;
                }
            } else if let Some(pos) = self.pending.find(FC_OPEN) {
                out.push_str(&self.pending[..pos]);
                self.pending.drain(..pos + FC_OPEN.len());
                self.in_block = true;
            } else {
                let hold = tail_prefix_len(&self.pending, FC_OPEN);
                let emit_to = self.pending.len() - hold;
                out.push_str(&self.pending[..emit_to]);
                self.pending.drain(..emit_to);
                break;
            }
        }
        out
    }

    fn finish(&mut self) -> String {
        if self.in_block {
            self.pending.clear();
            String::new()
        } else {
            std::mem::take(&mut self.pending)
        }
    }
}

/// Number of trailing bytes of `buf` that form a prefix of `marker` (so an
/// incremental parser can hold them back in case the marker is split across
/// chunks). `marker` must be ASCII.
fn tail_prefix_len(buf: &str, marker: &str) -> usize {
    let max = marker.len().min(buf.len());
    for k in (1..=max).rev() {
        let tail = &buf.as_bytes()[buf.len() - k..];
        if marker.as_bytes().starts_with(tail) {
            return k;
        }
    }
    0
}

/// Split assistant text into the visible prose (with `<function_calls>` blocks
/// removed) and the list of parsed tool calls `(tool_name, input_json)`.
fn strip_tool_call_xml(text: &str) -> (String, Vec<(String, Value)>) {
    let mut prose = String::new();
    let mut calls: Vec<(String, Value)> = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(FC_OPEN) {
        prose.push_str(&rest[..start]);
        let after = &rest[start + FC_OPEN.len()..];
        match after.find(FC_CLOSE) {
            Some(end) => {
                parse_invokes(&after[..end], &mut calls);
                rest = &after[end + FC_CLOSE.len()..];
            }
            None => {
                parse_invokes(after, &mut calls);
                rest = "";
                break;
            }
        }
    }
    prose.push_str(rest);
    (prose, calls)
}

/// Parse `<invoke name="tool"><parameter name="p">value</parameter>…</invoke>`
/// entries out of the body of a `<function_calls>` block.
fn parse_invokes(block: &str, calls: &mut Vec<(String, Value)>) {
    let mut rest = block;
    while let Some(s) = rest.find("<invoke") {
        let after = &rest[s..];
        let name = extract_xml_attr(after, "name").unwrap_or_default();
        let (body, next) = match after.find("</invoke>") {
            Some(e) => (&after[..e], &after[e + "</invoke>".len()..]),
            None => (after, ""),
        };
        let mut obj = serde_json::Map::new();
        let mut pbody = body;
        while let Some(ps) = pbody.find("<parameter") {
            let pafter = &pbody[ps..];
            let pname = extract_xml_attr(pafter, "name").unwrap_or_default();
            let Some(gt) = pafter.find('>') else { break };
            let vstart = &pafter[gt + 1..];
            let Some(pe) = vstart.find("</parameter>") else {
                break;
            };
            if !pname.is_empty() {
                obj.insert(pname, Value::String(unescape_xml(vstart[..pe].trim())));
            }
            pbody = &vstart[pe + "</parameter>".len()..];
        }
        if !name.is_empty() {
            calls.push((name, Value::Object(obj)));
        }
        if next.is_empty() {
            break;
        }
        rest = next;
    }
}

/// Extract an attribute value from an opening XML tag, e.g. `name="foo"`.
fn extract_xml_attr(s: &str, attr: &str) -> Option<String> {
    let needle = format!("{}=\"", attr);
    let i = s.find(&needle)?;
    let after = &s[i + needle.len()..];
    let end = after.find('"')?;
    Some(after[..end].to_string())
}

fn unescape_xml(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// Run one Claude Code turn. The reply text is the structured answer as JSON
/// when the toolset has a [`super::tools::Finish`].
pub(super) async fn run(
    path: &str,
    model: Option<&str>,
    turn: &Turn<'_>,
    prompt: &str,
    mcp: Option<&McpSession>,
) -> Result<Reply, String> {
    let record = |f: &dyn Fn(&mut crate::recorder::TurnRecorder)| {
        if let Some(r) = turn.recorder {
            f(&mut r.lock().unwrap());
        }
    };
    let mut claude_session = match turn.session {
        Session::Resume(id) => id.to_string(),
        _ => uuid::Uuid::now_v7().to_string(),
    };
    let mut cmd = Command::new(path);
    cmd.arg("-p")
        .arg(prompt)
        .arg("--system-prompt")
        .arg(turn.system)
        .args([
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
        ]);
    match turn.session {
        Session::Ephemeral => cmd.arg("--no-session-persistence"),
        Session::Start => cmd.arg("--session-id").arg(&claude_session),
        Session::Resume(_) => cmd.arg("--resume").arg(&claude_session),
    };
    cmd.args(["--disable-slash-commands", "--max-turns", "50"]);

    if let Some(m) = model {
        cmd.arg("--model").arg(m);
    }

    // Lock Claude Code down to a pure harness for the app: `--tools ""` disables
    // the entire built-in tool set (Bash, Read, Edit, WebFetch, ToolSearch, …)
    // so the model can only use the tools we hand it. Without a DB connection
    // that means no tools at all (plain Q&A); with one, only the selekt MCP
    // tools configured below.
    cmd.arg("--tools").arg("");

    if let Some(mcp) = mcp {
        let mcp_config_path = write_mcp_config(mcp)?;
        // Claude Code 2.1.x flipped "tool search" on by default: MCP tool
        // definitions are DEFERRED and only surfaced on demand via the built-in
        // `ToolSearch` tool instead of being loaded upfront. But `--tools ""`
        // (above) disables ToolSearch, so the selekt tools became impossible to
        // discover and the model narrated `<function_calls>` XML as plain text
        // instead of invoking them. `ENABLE_TOOL_SEARCH=false` restores the
        // pre-upgrade behavior of loading all MCP tool definitions upfront so
        // the model calls them directly — verified against Claude Code 2.1.198.
        // See https://code.claude.com/docs/en/agent-sdk/tool-search
        cmd.env("ENABLE_TOOL_SEARCH", "false");
        // `mcp__selekt` is the documented server-scope allow rule, which
        // auto-approves every selekt tool in non-interactive (`-p`) mode.
        cmd.arg("--mcp-config")
            .arg(&mcp_config_path)
            .arg("--strict-mcp-config")
            .arg("--allowedTools")
            .arg("mcp__selekt");
    }

    if let Some(f) = turn.tools.as_ref().and_then(|s| s.toolset.finish()) {
        cmd.arg("--json-schema").arg(f.tool.schema().to_string());
    }

    log::info!(
        "[AI] Spawning Claude CLI: {} session={:?} --tools ''{}",
        path,
        turn.session,
        if mcp.is_some() {
            " --mcp-config <path> --strict-mcp-config --allowedTools mcp__selekt"
        } else {
            ""
        }
    );
    let mut child = spawn(cmd, std::process::Stdio::null())?;
    let stderr_task = drain_stderr(&mut child);
    let mut lines = BufReader::new(child.stdout.take().ok_or("Failed to capture stdout")?).lines();

    let on_event = turn.on_event;
    let mut full_content = String::new();
    let mut usage = TokenUsage::default();
    let mut structured: Option<String> = None;
    let mut last_error: Option<String> = None;

    // Guards against the model narrating tool calls as raw `<function_calls>` XML
    // text (which happens when the MCP tools aren't available). The filter hides
    // that markup from the live stream; `assistant_text_full` accumulates the
    // complete turn text so we can parse and actually execute those tool calls.
    let mut xml_filter = ToolXmlFilter::default();
    let mut assistant_text_full = String::new();
    let mut streamed_any_text = false;

    while let Some(line) = lines.next_line().await.map_err(|e| e.to_string())? {
        if line.trim().is_empty() {
            continue;
        }

        log::debug!("[AI] Claude CLI stdout: {}", truncate_utf8(&line, 500));

        let json: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                log::warn!(
                    "[AI] Claude CLI non-JSON output: {} (parse err: {})",
                    truncate_utf8(&line, 200),
                    e
                );
                continue;
            }
        };

        match json["type"].as_str().unwrap_or("") {
            "stream_event" => {
                // Partial streaming events (text_delta, thinking_delta, etc.)
                if let Some(delta) = json.get("event").and_then(|e| e.get("delta")) {
                    match delta["type"].as_str().unwrap_or("") {
                        "text_delta" => {
                            if let Some(text) = delta["text"].as_str() {
                                streamed_any_text = true;
                                let visible = xml_filter.push(text);
                                if !visible.is_empty() {
                                    full_content.push_str(&visible);
                                    record(&|r| r.streamed());
                                    send(on_event, AiStreamEvent::Delta { content: visible });
                                }
                            }
                        }
                        "thinking_delta" => send(on_event, AiStreamEvent::Thinking),
                        _ => {}
                    }
                }
            }

            "assistant" => {
                // Each event carries complete blocks in stream order.
                for block in json["message"]["content"].as_array().into_iter().flatten() {
                    match block["type"].as_str().unwrap_or("") {
                        "text" => {
                            let text = block["text"].as_str().unwrap_or("");
                            assistant_text_full.push_str(text);
                            // Record and (as a fallback) display only the prose,
                            // never the raw `<function_calls>` tool-call markup.
                            let (prose, _) = strip_tool_call_xml(text);
                            if !streamed_any_text && !prose.is_empty() {
                                full_content.push_str(&prose);
                                send(
                                    on_event,
                                    AiStreamEvent::Delta {
                                        content: prose.clone(),
                                    },
                                );
                            }
                            if !prose.trim().is_empty() {
                                record(&|r| r.text(&prose));
                            }
                        }
                        "thinking" => {
                            let thinking = block["thinking"].as_str().unwrap_or("");
                            let sig = block["signature"].as_str().unwrap_or("");
                            record(&|r| r.signed_thinking(thinking, sig));
                        }
                        "redacted_thinking" => {
                            record(&|r| r.raw("redacted_thinking", json!({"data": block["data"]})))
                        }
                        "tool_use" => {
                            let name = block["name"].as_str().unwrap_or("unknown");
                            let name = name.strip_prefix("mcp__selekt__").unwrap_or(name);
                            record(&|r| {
                                r.tool_use(
                                    block["id"].as_str().unwrap_or(""),
                                    name,
                                    block["input"].clone(),
                                )
                            });
                        }
                        _ => {}
                    }
                }
            }

            "user" => {
                // Tool results, keyed by the tool_use id they answer.
                for block in json["message"]["content"].as_array().into_iter().flatten() {
                    if block["type"] != "tool_result" {
                        continue;
                    }
                    let content = match &block["content"] {
                        Value::String(s) => s.clone(),
                        Value::Array(parts) => parts
                            .iter()
                            .filter_map(|p| p["text"].as_str())
                            .collect::<Vec<_>>()
                            .join("\n"),
                        other => other.to_string(),
                    };
                    let id = block["tool_use_id"].as_str().unwrap_or("");
                    let is_error = block["is_error"].as_bool().unwrap_or(false);
                    record(&|r| r.tool_result(id, &content, is_error));
                }
            }

            "result" => {
                let subtype = json["subtype"].as_str().unwrap_or("");
                log::info!("[AI] Claude CLI result: subtype={}", subtype);
                usage += TokenUsage::anthropic(&json["usage"]);
                if subtype == "error" {
                    let error_msg = json["error"]
                        .as_str()
                        .or_else(|| json["result"].as_str())
                        .unwrap_or("Unknown Claude CLI error")
                        .to_string();
                    log::error!("[AI] Claude CLI error result: {}", error_msg);
                    last_error = Some(error_msg);
                }
                if let Some(result_text) = json["result"].as_str() {
                    if !result_text.is_empty() && full_content.is_empty() {
                        let (prose, _) = strip_tool_call_xml(result_text);
                        full_content.push_str(&prose);
                    }
                }
                if let Some(answer) = json.get("structured_output").filter(|v| v.is_object()) {
                    structured = Some(answer.to_string());
                }
            }

            "system" => match json["subtype"].as_str() {
                Some("api_retry") => send(on_event, AiStreamEvent::Thinking),
                Some("init") => {
                    if let Some(id) = json["session_id"].as_str() {
                        claude_session = id.to_string();
                    }
                }
                _ => {}
            },

            _ => {}
        }
    }

    // Flush any prose the streaming filter held back (partial-marker tail).
    let trailing = xml_filter.finish();
    if !trailing.is_empty() {
        full_content.push_str(&trailing);
        record(&|r| r.streamed());
        send(on_event, AiStreamEvent::Delta { content: trailing });
    }

    // Fallback: if the model narrated tool calls as `<function_calls>` XML text
    // (because the MCP tools weren't available to it), execute them here so they
    // render as real tool-call blocks with results instead of leaking as text.
    if let Some(scope) = &turn.tools {
        let (_, text_tool_calls) = strip_tool_call_xml(&assistant_text_full);
        if !text_tool_calls.is_empty() {
            log::warn!(
                "[AI] Claude CLI narrated {} tool call(s) as text; executing directly (MCP tools were not used)",
                text_tool_calls.len()
            );
            for (name, input) in &text_tool_calls {
                let tool_id = format!("txt-{}", uuid::Uuid::now_v7());
                record(&|r| r.tool_use(&tool_id, name, input.clone()));
                send(
                    on_event,
                    AiStreamEvent::ToolCall {
                        name: name.clone(),
                        input: input.to_string(),
                    },
                );
                let result = tools::execute(
                    scope.app,
                    scope.connection_id,
                    scope.toolset,
                    name,
                    input,
                    on_event,
                )
                .await
                .unwrap_or_else(|e| format!("Error: {}", e));
                send(
                    on_event,
                    AiStreamEvent::ToolResult {
                        name: name.clone(),
                        summary: truncate_utf8(&result, 200),
                    },
                );
                record(&|r| r.tool_result(&tool_id, &result, result.starts_with("Error: ")));
            }
        }
    }

    let status = child.wait().await.map_err(|e| e.to_string())?;
    let stderr_output = stderr_task.await.unwrap_or_default();

    if !stderr_output.is_empty() {
        log::warn!("[AI] Claude CLI stderr: {}", stderr_output);
    }

    if let Some(err) = last_error {
        return Err(err);
    }

    if !status.success() {
        let msg = if !stderr_output.is_empty() {
            format!(
                "Claude CLI exited with code {}: {}",
                status.code().unwrap_or(-1),
                stderr_output.trim()
            )
        } else {
            format!("Claude CLI exited with code {}. Check that claude is authenticated (run `claude auth status` in your terminal).", status.code().unwrap_or(-1))
        };
        return Err(msg);
    }

    let session = match turn.session {
        Session::Ephemeral => None,
        _ => Some(claude_session),
    };
    Ok(Reply {
        text: structured.unwrap_or(full_content),
        usage,
        session,
    })
}

/// Signed-in account and the model aliases Claude Code accepts.
pub(super) async fn status(
    path: &str,
    signed_out: impl Fn() -> String,
) -> Result<(Option<String>, Vec<AgentModel>), String> {
    let out = output(path, &["auth", "status"]).await?;
    let json: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    if !out.status.success() || json["loggedIn"] == false {
        return Err(signed_out());
    }
    let detail = json["email"]
        .as_str()
        .map(|e| format!("Signed in as {}", e));
    // Family aliases always track the newest model.
    let models = [
        ("sonnet", "Sonnet (latest)"),
        ("opus", "Opus (latest)"),
        ("fable", "Fable (latest)"),
        ("haiku", "Haiku (latest)"),
        ("claude-fable-5-2", "Claude Fable 5.2"),
        ("claude-opus-5-5", "Claude Opus 5.5"),
        ("claude-sonnet-5-5", "Claude Sonnet 5.5"),
        ("claude-haiku-5-5", "Claude Haiku 5.5"),
    ];
    Ok((
        detail,
        models.iter().map(|(v, l)| AgentModel::new(v, l)).collect(),
    ))
}
