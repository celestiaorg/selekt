//! Agent Client Protocol agents (OpenCode, Antigravity, Grok Build) over
//! stdio. Tool calls go to Selekt's MCP server; anything else is rejected.

use serde_json::{json, Value};
use tauri::ipc::Channel;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

use super::{drain_stderr, send, spawn, work_dir, AgentModel, Provider, Reply, Session};
use crate::recorder::SharedRecorder;
use crate::types::{AiStreamEvent, TokenUsage};

/// Run one ACP turn. Deltas stream to `on_event`, and text and thinking go to
/// `recorder` (tool calls reach it through the MCP server). A resumed session
/// already holds the system prompt and history, so `prompt` is just the new message.
#[allow(clippy::too_many_arguments)]
pub(super) async fn run(
    agent: &'static Provider,
    path: &str,
    args: &[&str],
    model: Option<&str>,
    system_prompt: &str,
    prompt: &str,
    mcp_url: Option<&str>,
    on_event: Option<&Channel<AiStreamEvent>>,
    session: Session<'_>,
    recorder: Option<&SharedRecorder>,
) -> Result<Reply, String> {
    let mut acp = Acp::spawn(agent, path, args, on_event.cloned(), recorder.cloned())?;
    let result = acp
        .turn(model, system_prompt, prompt, mcp_url, session)
        .await;
    acp.finish(result).await
}

struct Acp {
    agent: &'static Provider,
    child: Child,
    stdin: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
    stderr: tokio::task::JoinHandle<String>,
    next_id: u64,
    text: String,
    on_event: Option<Channel<AiStreamEvent>>,
    /// `session/load` replays the old conversation as updates; they are not this turn's.
    replaying: bool,
    recorder: Option<SharedRecorder>,
}

/// Selekt's MCP tool names, used to auto-approve only Selekt tool calls.
fn selekt_tool_names() -> Vec<String> {
    super::tools::TOOLS
        .iter()
        .map(|t| t.name.to_string())
        .collect()
}

impl Acp {
    fn spawn(
        agent: &'static Provider,
        path: &str,
        args: &[&str],
        on_event: Option<Channel<AiStreamEvent>>,
        recorder: Option<SharedRecorder>,
    ) -> Result<Self, String> {
        let mut cmd = Command::new(path);
        cmd.args(args);
        if agent.id == "opencode" {
            // OpenCode allows every tool by default; keep it read-only.
            cmd.env(
                "OPENCODE_CONFIG_CONTENT",
                r#"{"permission":{"edit":"deny","bash":"deny","webfetch":"deny"}}"#,
            );
        }
        let mut child = spawn(cmd, std::process::Stdio::piped())?;
        let stdin = child.stdin.take().ok_or("no stdin")?;
        let stderr = drain_stderr(&mut child);
        let lines = BufReader::new(child.stdout.take().ok_or("no stdout")?).lines();
        Ok(Self {
            agent,
            child,
            stdin,
            lines,
            stderr,
            next_id: 0,
            text: String::new(),
            on_event,
            replaying: false,
            recorder,
        })
    }

    async fn write(&mut self, msg: Value) -> Result<(), String> {
        let mut line = msg.to_string();
        line.push('\n');
        self.stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|e| e.to_string())
    }

    /// Send a request and pump messages until its response arrives.
    async fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.next_id += 1;
        let id = self.next_id;
        self.write(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
            .await?;
        loop {
            let line = self
                .lines
                .next_line()
                .await
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("{} exited during {}", self.agent.bin, method))?;
            let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            match (msg.get("method").and_then(Value::as_str), msg.get("id")) {
                (Some(m), Some(req_id)) => {
                    let reply = if m == "session/request_permission" {
                        permission_reply(&msg["params"])
                    } else {
                        Value::Null
                    };
                    self.write(json!({"jsonrpc": "2.0", "id": req_id, "result": reply}))
                        .await?;
                }
                (Some("session/update"), None) => self.on_update(&msg["params"]["update"]),
                (_, Some(v)) if v.as_u64() == Some(id) => {
                    return match msg.get("error") {
                        Some(e) => Err(e["data"]["message"]
                            .as_str()
                            .or_else(|| e["message"].as_str())
                            .unwrap_or("ACP error")
                            .to_string()),
                        None => Ok(msg["result"].clone()),
                    };
                }
                _ => {}
            }
        }
    }

    fn on_update(&mut self, update: &Value) {
        if self.replaying {
            return;
        }
        match update["sessionUpdate"].as_str() {
            Some("agent_message_chunk") => {
                if let Some(t) = update["content"]["text"].as_str() {
                    self.text.push_str(t);
                    if let Some(r) = &self.recorder {
                        r.lock().unwrap().text(t);
                    }
                    send(
                        self.on_event.as_ref(),
                        AiStreamEvent::Delta {
                            content: t.to_string(),
                        },
                    );
                }
            }
            Some("agent_thought_chunk") => {
                if let (Some(r), Some(t)) = (&self.recorder, update["content"]["text"].as_str()) {
                    r.lock().unwrap().thinking(t);
                }
                send(self.on_event.as_ref(), AiStreamEvent::Thinking)
            }
            _ => {}
        }
    }

    async fn initialize(&mut self) -> Result<Value, String> {
        self.request("initialize", json!({
            "protocolVersion": 1,
            "clientCapabilities": {"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false},
        })).await
    }

    /// `session/new`, signing in with the agent's first auth method when it asks
    /// and `auth` is set.
    async fn new_session(
        &mut self,
        init: &Value,
        mcp_url: Option<&str>,
        auth: bool,
    ) -> Result<Value, String> {
        let servers: Vec<Value> = mcp_url
            .map(|url| json!({"type": "http", "name": "selekt", "url": url, "headers": []}))
            .into_iter()
            .collect();
        let params = json!({"cwd": work_dir(), "mcpServers": servers});
        match self.request("session/new", params.clone()).await {
            Err(e) if e.to_lowercase().contains("auth") && !auth => Err(format!(
                "Not signed in. Run `{}` in a terminal.",
                self.agent.login
            )),
            Err(e) if e.to_lowercase().contains("auth") => {
                let method = init["authMethods"][0]["id"].clone();
                let login = self.agent.login;
                tokio::time::timeout(
                    std::time::Duration::from_secs(15),
                    self.request("authenticate", json!({"methodId": method})),
                )
                .await
                .map_err(|_| format!("Not signed in. Run `{}` in a terminal.", login))?
                .map_err(|e| format!("{} (run `{}` in a terminal)", e, login))?;
                self.request("session/new", params).await
            }
            r => r,
        }
    }

    /// Reopens `id` with `session/resume`, else `session/load` (its replay muted).
    async fn reopen_session(
        &mut self,
        init: &Value,
        id: &str,
        mcp_url: Option<&str>,
    ) -> Result<Value, String> {
        let servers: Vec<Value> = mcp_url
            .map(|url| json!({"type": "http", "name": "selekt", "url": url, "headers": []}))
            .into_iter()
            .collect();
        let params = json!({"sessionId": id, "cwd": work_dir(), "mcpServers": servers});
        let caps = &init["agentCapabilities"];
        let mut session = if caps["sessionCapabilities"]["resume"].is_object() {
            self.request("session/resume", params).await?
        } else if caps["loadSession"].as_bool() == Some(true) {
            self.replaying = true;
            let loaded = self.request("session/load", params).await;
            self.replaying = false;
            loaded?
        } else {
            return Err(format!("{} cannot resume sessions", self.agent.bin));
        };
        if !session["sessionId"].is_string() {
            session["sessionId"] = json!(id);
        }
        Ok(session)
    }

    async fn turn(
        &mut self,
        model: Option<&str>,
        system_prompt: &str,
        prompt: &str,
        mcp_url: Option<&str>,
        want: Session<'_>,
    ) -> Result<(TokenUsage, String), String> {
        let init = self.initialize().await?;
        let (session, text) = match want {
            Session::Resume(id) => (
                self.reopen_session(&init, id, mcp_url).await?,
                prompt.to_string(),
            ),
            _ => (
                self.new_session(&init, mcp_url, true).await?,
                format!("{}\n\n{}", system_prompt, prompt),
            ),
        };
        let sid = session["sessionId"].clone();
        if let Some(m) = model {
            match model_option(&session) {
                Some(o) if o["currentValue"].as_str() == Some(m) => {}
                Some(o) if option_values(o).any(|v| v == m) || !session["models"].is_object() => {
                    self.request(
                        "session/set_config_option",
                        json!({"sessionId": sid, "configId": o["id"], "value": m}),
                    )
                    .await?;
                }
                _ if session["models"]["currentModelId"].as_str() != Some(m) => {
                    self.request("session/set_model", json!({"sessionId": sid, "modelId": m}))
                        .await?;
                }
                _ => {}
            }
        }
        let done = self
            .request(
                "session/prompt",
                json!({
                    "sessionId": sid,
                    "prompt": [{"type": "text", "text": text}],
                }),
            )
            .await?;
        // Grok reports usage only under `_meta`.
        let usage = if done["usage"].is_object() {
            &done["usage"]
        } else {
            &done["_meta"]["usage"]
        };
        Ok((
            TokenUsage::acp(usage),
            sid.as_str().unwrap_or_default().to_string(),
        ))
    }

    async fn finish(
        mut self,
        result: Result<(TokenUsage, String), String>,
    ) -> Result<Reply, String> {
        let _ = self.child.kill().await;
        let stderr = self.stderr.await.unwrap_or_default();
        match result {
            Ok((usage, sid)) => Ok(Reply {
                text: self.text,
                usage,
                session: Some(sid).filter(|s| !s.is_empty()),
            }),
            Err(e) => {
                if !stderr.trim().is_empty() {
                    log::warn!("[AI] {} stderr: {}", self.agent.bin, stderr.trim());
                }
                Err(e)
            }
        }
    }
}

/// Agents may only run Selekt's own tools: those are approved, anything else
/// (shell, edits, fetches, other MCP servers) is rejected. fs and terminal
/// capabilities are off.
fn permission_reply(params: &Value) -> Value {
    let names = selekt_tool_names();
    let is_sep = |c: char| "_-:./".contains(c);
    // A bare tool name, or one namespaced by the `selekt` server (`mcp__selekt__run_sql`).
    let is_ours = |label: &str| {
        names.iter().any(|n| {
            label.strip_suffix(n.as_str()).is_some_and(|prefix| {
                prefix.is_empty()
                    || (prefix.ends_with(is_sep)
                        && prefix.chars().all(|c| c.is_alphanumeric() || is_sep(c))
                        && prefix.split(is_sep).filter(|s| !s.is_empty()).last() == Some("selekt"))
            })
        })
    };
    let call = &params["toolCall"];
    let risky = matches!(
        call["kind"].as_str(),
        Some("execute" | "edit" | "delete" | "move" | "fetch")
    );
    let ours = !risky
        && ["title", "name"]
            .iter()
            .any(|k| call[k].as_str().is_some_and(is_ours));
    let wanted: &[&str] = if ours {
        &["allow_once", "allow_always"]
    } else {
        &["reject_once", "reject_always"]
    };
    let option = params["options"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|o| wanted.contains(&o["kind"].as_str().unwrap_or("")));
    match option {
        Some(o) => json!({"outcome": {"outcome": "selected", "optionId": o["optionId"]}}),
        None => json!({"outcome": {"outcome": "cancelled"}}),
    }
}

/// Models an ACP agent offers, read from a throwaway session.
pub(super) async fn models(
    agent: &'static Provider,
    path: &str,
    args: &[&str],
) -> Result<Vec<AgentModel>, String> {
    let mut acp = Acp::spawn(agent, path, args, None, None)?;
    let probe = async {
        let init = acp.initialize().await?;
        acp.new_session(&init, None, false).await
    };
    let session = tokio::time::timeout(std::time::Duration::from_secs(45), probe)
        .await
        .map_err(|_| "Timed out listing models".to_string())?;
    let _ = acp.child.kill().await;
    let session = session?;
    let pick = |v: &Value, id: &str, name: &str| AgentModel {
        value: v[id].as_str().unwrap_or("").to_string(),
        label: v[name]
            .as_str()
            .or(v[id].as_str())
            .unwrap_or("")
            .to_string(),
    };
    let from_option: Vec<AgentModel> = model_option(&session)
        .map(|o| {
            o["options"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|v| pick(v, "value", "name"))
                .collect()
        })
        .unwrap_or_default();
    let from_models: Vec<AgentModel> = session["models"]["availableModels"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| pick(v, "modelId", "name"))
        .collect();
    Ok(if from_models.len() > from_option.len() {
        from_models
    } else {
        from_option
    })
}

/// The session's `model` config option (OpenCode, Antigravity), if any.
fn model_option(session: &Value) -> Option<&Value> {
    session["configOptions"]
        .as_array()?
        .iter()
        .find(|o| o["id"] == "model" || o["category"] == "model")
}

fn option_values(o: &Value) -> impl Iterator<Item = &str> {
    o["options"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v["value"].as_str())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn permissions_allow_only_selekt_tools() {
        let options = json!([
            {"optionId": "a", "kind": "allow_once"},
            {"optionId": "r", "kind": "reject_once"},
        ]);
        let pick = |call| {
            super::permission_reply(&json!({"toolCall": call, "options": options}))["outcome"]
                ["optionId"]
                .clone()
        };
        assert_eq!(pick(json!({"title": "selekt_list_tables"})), "a");
        assert_eq!(pick(json!({"name": "mcp_selekt_run_readonly_query"})), "a");
        assert_eq!(
            pick(json!({"title": "describe_table", "kind": "other"})),
            "a"
        );
        assert_eq!(pick(json!({"title": "rm -rf /", "kind": "execute"})), "r");
        assert_eq!(
            pick(json!({"title": "psql -c 'drop table x' #list_tables", "kind": "execute"})),
            "r"
        );
        assert_eq!(pick(json!({"title": "not_list_tables_really"})), "r");
        assert_eq!(pick(json!({"name": "mcp_neon_run_sql"})), "r");
        assert_eq!(pick(json!({"title": "supabase_list_tables"})), "r");
        assert_eq!(
            pick(json!({"title": "mcp__selekt__list_tables", "kind": "execute"})),
            "r"
        );
        assert_eq!(pick(json!({"title": "mcp__selekt__list_tables"})), "a");
        assert_eq!(
            pick(json!({"title": "bash", "rawInput": {"command": "selekt_list_tables"}})),
            "r"
        );
        let none = super::permission_reply(&json!({"toolCall": {"title": "bash"}, "options": []}));
        assert_eq!(none["outcome"]["outcome"], "cancelled");
    }
}
