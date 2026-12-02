//! Coding-agent CLIs used as AI providers: Codex (`codex exec --json`) and the
//! Agent Client Protocol agents (OpenCode, Antigravity, Grok Build).
//! Claude Code keeps its own stream-json runner in `commands.rs`. Every agent
//! reaches the database through Selekt's HTTP MCP server, so tool calls and
//! results are reported by `mcp_server`, not parsed from agent output.

use serde::Serialize;
use serde_json::{json, Value};
use tauri::ipc::Channel;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

use crate::recorder::SharedRecorder;
use crate::types::{AiStreamEvent, TokenUsage};

pub struct Agent {
    pub id: &'static str,
    pub bin: &'static str,
    /// `None` for agents that are not ACP (Claude Code, Codex).
    pub acp_args: Option<&'static [&'static str]>,
    pub login: &'static str,
}

pub const AGENTS: &[Agent] = &[
    Agent { id: "claude-cli", bin: "claude", acp_args: None, login: "claude auth login" },
    Agent { id: "codex", bin: "codex", acp_args: None, login: "codex login" },
    Agent { id: "opencode", bin: "opencode", acp_args: Some(&["acp"]), login: "opencode auth login" },
    Agent { id: "antigravity", bin: "agy", acp_args: Some(&["acp"]), login: "agy" },
    Agent { id: "grok", bin: "grok", acp_args: Some(&["agent", "stdio"]), login: "grok login" },
];

pub fn agent(id: &str) -> Option<&'static Agent> {
    AGENTS.iter().find(|a| a.id == id)
}

/// True for every CLI agent other than Claude Code (which has its own runner).
pub fn is_generic_agent(id: &str) -> bool {
    id != "claude-cli" && agent(id).is_some()
}

/// Resolve a CLI binary. GUI apps on macOS start with a minimal PATH, so the
/// usual per-user install dirs are checked after PATH.
pub fn find_binary(bin: &str) -> Option<String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let path = std::env::var("PATH").unwrap_or_default();
    let extra = [
        ".local/bin", ".opencode/bin", ".grok/bin", ".claude/local",
        ".bun/bin", ".npm-global/bin", ".volta/bin", "bin",
    ];
    std::env::split_paths(&path)
        .chain(extra.iter().map(|d| std::path::Path::new(&home).join(d)))
        .chain(["/opt/homebrew/bin", "/usr/local/bin"].map(std::path::PathBuf::from))
        .map(|d| d.join(bin))
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().into_owned())
}

fn locate(id: &str) -> Result<(&'static Agent, String), String> {
    let a = agent(id).ok_or_else(|| format!("Unknown agent: {}", id))?;
    let path = find_binary(a.bin)
        .ok_or_else(|| format!("`{}` not found. Install it, then run `{}`.", a.bin, a.login))?;
    Ok((a, path))
}

/// Empty scratch dir the agents run in, so they never see a real project. Claude Code
/// and Codex file their sessions under it, so resumes must run here too.
pub(crate) fn work_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join("selekt-agent");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn send(on_event: Option<&Channel<AiStreamEvent>>, ev: AiStreamEvent) {
    if let Some(ch) = on_event {
        let _ = ch.send(ev);
    }
}

/// Which provider-side session a turn runs in.
#[derive(Debug, Clone, Copy)]
pub enum Session<'a> {
    /// A one-off call nothing will resume (titles, SQL generation).
    Ephemeral,
    /// A new session the next turn can resume.
    Start,
    /// Continue this provider session id.
    Resume(&'a str),
}

pub struct Reply {
    pub text: String,
    pub usage: TokenUsage,
    /// The provider session id to resume next turn (`None` for ephemeral turns).
    pub session: Option<String>,
}

/// Run one turn. Deltas stream to `on_event`, and text and thinking go to `recorder`
/// (tool calls reach it through the MCP server). A resumed session already holds the
/// system prompt and history, so `prompt` is just the new message.
#[allow(clippy::too_many_arguments)]
pub async fn run(
    id: &str,
    model: Option<&str>,
    system_prompt: &str,
    prompt: &str,
    mcp_url: Option<&str>,
    on_event: Option<&Channel<AiStreamEvent>>,
    session: Session<'_>,
    recorder: Option<&SharedRecorder>,
) -> Result<Reply, String> {
    let (a, path) = locate(id)?;
    let model = model.filter(|m| !m.trim().is_empty());
    log::info!("[AI] Agent {} ({}) model={:?} mcp={} session={:?}", id, path, model, mcp_url.is_some(), session);
    match a.acp_args {
        Some(args) => {
            let mut acp = Acp::spawn(a, &path, args, on_event.cloned(), recorder.cloned())?;
            let result = acp.turn(model, system_prompt, prompt, mcp_url, session).await;
            acp.finish(result).await
        }
        None => run_codex(&path, model, system_prompt, prompt, mcp_url, on_event, session, recorder).await,
    }
}

// ─── Codex ───

fn toml_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

async fn run_codex(
    path: &str,
    model: Option<&str>,
    system_prompt: &str,
    prompt: &str,
    mcp_url: Option<&str>,
    on_event: Option<&Channel<AiStreamEvent>>,
    session: Session<'_>,
    recorder: Option<&SharedRecorder>,
) -> Result<Reply, String> {
    let record = |f: &dyn Fn(&mut crate::recorder::TurnRecorder)| {
        if let Some(r) = recorder {
            f(&mut r.lock().unwrap());
        }
    };
    let mut cmd = Command::new(path);
    cmd.arg("exec");
    if let Session::Resume(_) = session {
        // `exec resume` takes no -s/-C: the sandbox goes through config, the cwd through spawn.
        cmd.arg("resume");
    }
    cmd.args(["--json", "--skip-git-repo-check"])
        .args(["-c", r#"sandbox_mode="read-only""#, "-c", r#"approval_policy="never""#])
        .arg("-c").arg(format!("developer_instructions={}", toml_str(system_prompt)));
    if let Session::Ephemeral = session {
        cmd.arg("--ephemeral");
    }
    if let Some(m) = model {
        cmd.arg("-m").arg(m);
    }
    if let Some(url) = mcp_url {
        cmd.arg("-c").arg(format!("mcp_servers.selekt.url={}", toml_str(url)))
            .args(["-c", r#"mcp_servers.selekt.default_tools_approval_mode="approve""#]);
    }
    cmd.arg("--");
    if let Session::Resume(id) = session {
        cmd.arg(id);
    }
    cmd.arg(prompt);
    let mut child = spawn(cmd, std::process::Stdio::null())?;
    let stderr = drain_stderr(&mut child);
    let mut lines = BufReader::new(child.stdout.take().ok_or("no stdout")?).lines();

    let mut text = String::new();
    let mut usage = TokenUsage::default();
    let mut thread = match session {
        Session::Resume(id) => Some(id.to_string()),
        _ => None,
    };
    let mut error: Option<String> = None;
    while let Some(line) = lines.next_line().await.map_err(|e| e.to_string())? {
        let Ok(ev) = serde_json::from_str::<Value>(&line) else { continue };
        let item = &ev["item"];
        match (ev["type"].as_str().unwrap_or(""), item["type"].as_str().unwrap_or("")) {
            ("item.completed", "agent_message") => {
                let mut chunk = item["text"].as_str().unwrap_or("").to_string();
                if !text.is_empty() && !chunk.is_empty() {
                    let sep = if text.ends_with("\n\n") { "" } else if text.ends_with('\n') { "\n" } else { "\n\n" };
                    chunk.insert_str(0, sep);
                }
                text.push_str(&chunk);
                record(&|r| r.text(&chunk));
                send(on_event, AiStreamEvent::Delta { content: chunk });
            }
            ("item.started", "reasoning") => send(on_event, AiStreamEvent::Thinking),
            ("item.completed", "reasoning") => {
                let thought = item["text"].as_str().unwrap_or("").to_string();
                record(&|r| r.thinking(&thought));
            }
            ("thread.started", _) => thread = ev["thread_id"].as_str().map(str::to_string).or(thread),
            ("turn.failed", _) => error = ev["error"]["message"].as_str().map(str::to_string),
            // Transient stream errors are retried; only the turn's outcome counts.
            ("error", _) => error = ev["message"].as_str().map(str::to_string),
            ("turn.completed", _) => {
                error = None;
                usage += TokenUsage::codex(&ev["usage"]);
            }
            _ => {}
        }
    }
    let status = child.wait().await.map_err(|e| e.to_string())?;
    let stderr = stderr.await.unwrap_or_default();
    if let Some(e) = error {
        return Err(format!("Codex: {}", e));
    }
    if !status.success() {
        return Err(format!("Codex exited with {}: {}", status, stderr.trim()));
    }
    let session = if let Session::Ephemeral = session { None } else { thread };
    Ok(Reply { text, usage, session })
}

fn spawn(mut cmd: Command, stdin: std::process::Stdio) -> Result<Child, String> {
    cmd.current_dir(work_dir())
        .stdin(stdin)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Failed to start agent: {}", e))
}

fn drain_stderr(child: &mut Child) -> tokio::task::JoinHandle<String> {
    let stderr = child.stderr.take();
    tokio::spawn(async move {
        let mut buf = String::new();
        if let Some(mut s) = stderr {
            use tokio::io::AsyncReadExt;
            let _ = s.read_to_string(&mut buf).await;
        }
        buf
    })
}

// ─── ACP (OpenCode, Antigravity, Grok Build) ───

struct Acp {
    agent: &'static Agent,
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
    serde_json::from_str::<Vec<Value>>(crate::commands::AI_TOOLS_ANTHROPIC)
        .unwrap_or_default()
        .iter()
        .filter_map(|t| t["name"].as_str().map(str::to_string))
        .collect()
}

impl Acp {
    fn spawn(
        agent: &'static Agent,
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
        Ok(Self { agent, child, stdin, lines, stderr, next_id: 0, text: String::new(), on_event, replaying: false, recorder })
    }

    async fn write(&mut self, msg: Value) -> Result<(), String> {
        let mut line = msg.to_string();
        line.push('\n');
        self.stdin.write_all(line.as_bytes()).await.map_err(|e| e.to_string())
    }

    /// Send a request and pump messages until its response arrives.
    async fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.next_id += 1;
        let id = self.next_id;
        self.write(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})).await?;
        loop {
            let line = self.lines.next_line().await.map_err(|e| e.to_string())?
                .ok_or_else(|| format!("{} exited during {}", self.agent.bin, method))?;
            let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
            match (msg.get("method").and_then(Value::as_str), msg.get("id")) {
                (Some(m), Some(req_id)) => {
                    let reply = if m == "session/request_permission" { permission_reply(&msg["params"]) } else { Value::Null };
                    self.write(json!({"jsonrpc": "2.0", "id": req_id, "result": reply})).await?;
                }
                (Some("session/update"), None) => self.on_update(&msg["params"]["update"]),
                (_, Some(v)) if v.as_u64() == Some(id) => {
                    return match msg.get("error") {
                        Some(e) => Err(e["data"]["message"].as_str()
                            .or_else(|| e["message"].as_str())
                            .unwrap_or("ACP error").to_string()),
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
                    send(self.on_event.as_ref(), AiStreamEvent::Delta { content: t.to_string() });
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
    async fn new_session(&mut self, init: &Value, mcp_url: Option<&str>, auth: bool) -> Result<Value, String> {
        let servers: Vec<Value> = mcp_url
            .map(|url| json!({"type": "http", "name": "selekt", "url": url, "headers": []}))
            .into_iter().collect();
        let params = json!({"cwd": work_dir(), "mcpServers": servers});
        match self.request("session/new", params.clone()).await {
            Err(e) if e.to_lowercase().contains("auth") && !auth => {
                Err(format!("Not signed in. Run `{}` in a terminal.", self.agent.login))
            }
            Err(e) if e.to_lowercase().contains("auth") => {
                let method = init["authMethods"][0]["id"].clone();
                let login = self.agent.login;
                tokio::time::timeout(
                    std::time::Duration::from_secs(15),
                    self.request("authenticate", json!({"methodId": method})),
                ).await
                    .map_err(|_| format!("Not signed in. Run `{}` in a terminal.", login))?
                    .map_err(|e| format!("{} (run `{}` in a terminal)", e, login))?;
                self.request("session/new", params).await
            }
            r => r,
        }
    }

    /// Reopens `id` with `session/resume`, else `session/load` (its replay muted).
    async fn reopen_session(&mut self, init: &Value, id: &str, mcp_url: Option<&str>) -> Result<Value, String> {
        let servers: Vec<Value> = mcp_url
            .map(|url| json!({"type": "http", "name": "selekt", "url": url, "headers": []}))
            .into_iter().collect();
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
            Session::Resume(id) => (self.reopen_session(&init, id, mcp_url).await?, prompt.to_string()),
            _ => (self.new_session(&init, mcp_url, true).await?, format!("{}\n\n{}", system_prompt, prompt)),
        };
        let sid = session["sessionId"].clone();
        if let Some(m) = model {
            match model_option(&session) {
                Some(o) if o["currentValue"].as_str() == Some(m) => {}
                Some(o) if option_values(o).any(|v| v == m) || !session["models"].is_object() => {
                    self.request("session/set_config_option",
                        json!({"sessionId": sid, "configId": o["id"], "value": m})).await?;
                }
                _ if session["models"]["currentModelId"].as_str() != Some(m) => {
                    self.request("session/set_model", json!({"sessionId": sid, "modelId": m})).await?;
                }
                _ => {}
            }
        }
        let done = self.request("session/prompt", json!({
            "sessionId": sid,
            "prompt": [{"type": "text", "text": text}],
        })).await?;
        // Grok reports usage only under `_meta`.
        let usage = if done["usage"].is_object() { &done["usage"] } else { &done["_meta"]["usage"] };
        Ok((TokenUsage::acp(usage), sid.as_str().unwrap_or_default().to_string()))
    }

    async fn finish(mut self, result: Result<(TokenUsage, String), String>) -> Result<Reply, String> {
        let _ = self.child.kill().await;
        let stderr = self.stderr.await.unwrap_or_default();
        match result {
            Ok((usage, sid)) => Ok(Reply { text: self.text, usage, session: Some(sid).filter(|s| !s.is_empty()) }),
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
    let is_ours = |label: &str| names.iter().any(|n| {
        label.strip_suffix(n.as_str())
            .is_some_and(|prefix| {
                prefix.is_empty()
                    || (prefix.ends_with(is_sep)
                        && prefix.chars().all(|c| c.is_alphanumeric() || is_sep(c))
                        && prefix.split(is_sep).filter(|s| !s.is_empty()).last() == Some("selekt"))
            })
    });
    let call = &params["toolCall"];
    let risky = matches!(call["kind"].as_str(), Some("execute" | "edit" | "delete" | "move" | "fetch"));
    let ours = !risky && ["title", "name"].iter().any(|k| call[k].as_str().is_some_and(is_ours));
    let wanted: &[&str] = if ours { &["allow_once", "allow_always"] } else { &["reject_once", "reject_always"] };
    let option = params["options"].as_array().into_iter().flatten()
        .find(|o| wanted.contains(&o["kind"].as_str().unwrap_or("")));
    match option {
        Some(o) => json!({"outcome": {"outcome": "selected", "optionId": o["optionId"]}}),
        None => json!({"outcome": {"outcome": "cancelled"}}),
    }
}

// ─── Settings: status and model lists ───

#[derive(Serialize, Default)]
pub struct ProviderStatus {
    pub installed: bool,
    pub connected: bool,
    pub path: Option<String>,
    /// Signed-in account, or why the provider is not usable.
    pub detail: Option<String>,
    pub login: String,
    pub models: Vec<AgentModel>,
}

#[derive(Serialize)]
pub struct AgentModel {
    pub value: String,
    pub label: String,
}

fn model(value: &str, label: &str) -> AgentModel {
    AgentModel { value: value.into(), label: label.into() }
}

/// Claude Code accepts family aliases that always track the newest model.
fn claude_models() -> Vec<AgentModel> {
    vec![
        model("sonnet", "Sonnet (latest)"),
        model("opus", "Opus (latest)"),
        model("fable", "Fable (latest)"),
        model("haiku", "Haiku (latest)"),
        model("claude-fable-5-2", "Claude Fable 5.2"),
        model("claude-opus-5-5", "Claude Opus 5.5"),
        model("claude-sonnet-5-5", "Claude Sonnet 5.5"),
        model("claude-haiku-5-5", "Claude Haiku 5.5"),
    ]
}

async fn output(path: &str, args: &[&str]) -> Result<std::process::Output, String> {
    let fut = Command::new(path).args(args).current_dir(work_dir())
        .stdin(std::process::Stdio::null()).kill_on_drop(true).output();
    tokio::time::timeout(std::time::Duration::from_secs(20), fut).await
        .map_err(|_| "Timed out".to_string())?
        .map_err(|e| e.to_string())
}

/// Install state, sign-in and model list for one provider. `api_key` and
/// `base_url` only apply to the OpenAI-compatible provider.
pub async fn provider_status(id: &str, api_key: &str, base_url: &str) -> ProviderStatus {
    if id == "openai" {
        return openai_status(api_key, base_url).await;
    }
    let Some(a) = agent(id) else {
        return ProviderStatus { detail: Some(format!("Unknown provider {}", id)), ..Default::default() };
    };
    let mut st = ProviderStatus { login: a.login.into(), ..Default::default() };
    let Some(path) = find_binary(a.bin) else { return st };
    st.installed = true;
    st.path = Some(path.clone());
    let result: Result<(), String> = async {
        match id {
            "claude-cli" => {
                let out = output(&path, &["auth", "status"]).await?;
                let json: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
                if !out.status.success() || json["loggedIn"] == false {
                    return Err(format!("Not signed in. Run `{}` in a terminal.", a.login));
                }
                st.detail = json["email"].as_str().map(|e| format!("Signed in as {}", e));
                st.models = claude_models();
            }
            "codex" => {
                if !output(&path, &["login", "status"]).await?.status.success() {
                    return Err(format!("Not signed in. Run `{}` in a terminal.", a.login));
                }
                let out = output(&path, &["debug", "models"]).await?;
                let json: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
                let mut listed: Vec<&Value> = json["models"].as_array().into_iter().flatten()
                    .filter(|m| m["visibility"] == "list").collect();
                listed.sort_by_key(|m| m["priority"].as_i64().unwrap_or(i64::MAX));
                st.models = listed.iter().filter_map(|m| {
                    let slug = m["slug"].as_str()?;
                    Some(model(slug, m["display_name"].as_str().unwrap_or(slug)))
                }).collect();
            }
            _ => st.models = models(id).await?,
        }
        Ok(())
    }.await;
    match result {
        Ok(()) => st.connected = true,
        Err(e) => st.detail = Some(e),
    }
    st
}

async fn openai_status(api_key: &str, base_url: &str) -> ProviderStatus {
    let mut st = ProviderStatus { installed: true, ..Default::default() };
    if api_key.trim().is_empty() && base_url.trim().is_empty() {
        st.detail = Some("Add an API key or base URL".into());
        return st;
    }
    let base = if base_url.trim().is_empty() { "https://api.openai.com/v1" } else { base_url.trim() };
    let mut req = reqwest::Client::new()
        .get(format!("{}/models", base.trim_end_matches('/')))
        .timeout(std::time::Duration::from_secs(15));
    if !api_key.trim().is_empty() {
        req = req.bearer_auth(api_key.trim());
    }
    let result = async {
        let resp = req.send().await.map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            return Err(format!("{}: {}", resp.status(), resp.text().await.unwrap_or_default()));
        }
        resp.json::<Value>().await.map_err(|e| e.to_string())
    }.await;
    match result {
        Ok(json) => {
            st.connected = true;
            st.detail = Some(base.to_string());
            let mut ids: Vec<&str> = json["data"].as_array().into_iter().flatten()
                .filter_map(|m| m["id"].as_str()).collect();
            ids.sort_unstable();
            st.models = ids.into_iter().map(|id| model(id, id)).collect();
        }
        Err(e) => st.detail = Some(truncate(&e, 300)),
    }
    st
}

fn truncate(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// Models an ACP agent offers, read from a throwaway session.
async fn models(id: &str) -> Result<Vec<AgentModel>, String> {
    let (a, path) = locate(id)?;
    let Some(args) = a.acp_args else { return Ok(Vec::new()) };
    let mut acp = Acp::spawn(a, &path, args, None, None)?;
    let probe = async {
        let init = acp.initialize().await?;
        acp.new_session(&init, None, false).await
    };
    let session = tokio::time::timeout(std::time::Duration::from_secs(45), probe).await
        .map_err(|_| "Timed out listing models".to_string())?;
    let _ = acp.child.kill().await;
    let session = session?;
    let pick = |v: &Value, id: &str, name: &str| AgentModel {
        value: v[id].as_str().unwrap_or("").to_string(),
        label: v[name].as_str().or(v[id].as_str()).unwrap_or("").to_string(),
    };
    let from_option: Vec<AgentModel> = model_option(&session)
        .map(|o| o["options"].as_array().into_iter().flatten().map(|v| pick(v, "value", "name")).collect())
        .unwrap_or_default();
    let from_models: Vec<AgentModel> = session["models"]["availableModels"].as_array().into_iter().flatten()
        .map(|v| pick(v, "modelId", "name")).collect();
    Ok(if from_models.len() > from_option.len() { from_models } else { from_option })
}

/// The session's `model` config option (OpenCode, Antigravity), if any.
fn model_option(session: &Value) -> Option<&Value> {
    session["configOptions"].as_array()?.iter()
        .find(|o| o["id"] == "model" || o["category"] == "model")
}

fn option_values(o: &Value) -> impl Iterator<Item = &str> {
    o["options"].as_array().into_iter().flatten().filter_map(|v| v["value"].as_str())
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
        let pick = |call| super::permission_reply(&json!({"toolCall": call, "options": options}))["outcome"]["optionId"].clone();
        assert_eq!(pick(json!({"title": "selekt_list_tables"})), "a");
        assert_eq!(pick(json!({"name": "mcp_selekt_run_readonly_query"})), "a");
        assert_eq!(pick(json!({"title": "describe_table", "kind": "other"})), "a");
        assert_eq!(pick(json!({"title": "rm -rf /", "kind": "execute"})), "r");
        assert_eq!(pick(json!({"title": "psql -c 'drop table x' #list_tables", "kind": "execute"})), "r");
        assert_eq!(pick(json!({"title": "not_list_tables_really"})), "r");
        assert_eq!(pick(json!({"name": "mcp_neon_run_sql"})), "r");
        assert_eq!(pick(json!({"title": "supabase_list_tables"})), "r");
        assert_eq!(pick(json!({"title": "mcp__selekt__list_tables", "kind": "execute"})), "r");
        assert_eq!(pick(json!({"title": "mcp__selekt__list_tables"})), "a");
        assert_eq!(pick(json!({"title": "bash", "rawInput": {"command": "selekt_list_tables"}})), "r");
        let none = super::permission_reply(&json!({"toolCall": {"title": "bash"}, "options": []}));
        assert_eq!(none["outcome"]["outcome"], "cancelled");
    }

    /// Live check against the installed agents (needs sign-in and network):
    /// `SELEKT_TEST_MCP=http://127.0.0.1:47811/mcp cargo test agents -- --ignored --nocapture`
    /// with an MCP server exposing `list_tables` at that URL. `SELEKT_TEST_AGENT` and
    /// `SELEKT_TEST_MODEL` narrow the run to one agent and model.
    /// `cargo test provider_statuses -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn live_provider_statuses() {
        for id in super::AGENTS.iter().map(|a| a.id).chain(["openai"]) {
            let st = super::provider_status(id, "", "").await;
            let first: Vec<&str> = st.models.iter().take(3).map(|m| m.value.as_str()).collect();
            println!("{id}: installed={} connected={} detail={:?} models={} {:?}",
                st.installed, st.connected, st.detail, st.models.len(), first);
        }
    }

    #[tokio::test]
    #[ignore]
    async fn live_agents() {
        let mcp = std::env::var("SELEKT_TEST_MCP").ok();
        let only = std::env::var("SELEKT_TEST_AGENT").ok();
        for a in super::AGENTS.iter().filter(|a| super::is_generic_agent(a.id)) {
            if only.as_deref().is_some_and(|o| o != a.id) || super::find_binary(a.bin).is_none() {
                continue;
            }
            let prompt = if mcp.is_some() {
                "Call the list_tables tool once and reply with the table names only."
            } else {
                "Reply with exactly: pong"
            };
            let model = std::env::var("SELEKT_TEST_MODEL").ok();
            let log: std::sync::Arc<std::sync::Mutex<Vec<String>>> = Default::default();
            let sink = log.clone();
            let rec = crate::recorder::TurnRecorder::new(0, move |_, role, blocks| {
                sink.lock().unwrap().push(format!("{role}: {}", serde_json::to_string(blocks).unwrap()));
            }).shared();
            let first = super::run(a.id, model.as_deref(), "Be terse.", prompt, mcp.as_deref(), None, super::Session::Start, Some(&rec)).await;
            rec.lock().unwrap().flush();
            println!("{} recorded: {:?}", a.id, log.lock().unwrap());
            let first = match first {
                Ok(r) => r,
                Err(e) => { println!("{}: {e}", a.id); continue; }
            };
            println!("{}: {:?} {:?} session={:?}", a.id, first.text, first.usage, first.session);
            let Some(sid) = first.session.as_deref() else { continue };
            let again = super::run(a.id, model.as_deref(), "Be terse.", "What exactly did you reply last time?",
                mcp.as_deref(), None, super::Session::Resume(sid), None).await;
            println!("{} resumed: {:?}", a.id, again.map(|r| (r.text, r.usage, r.session)));
            let gone = super::run(a.id, model.as_deref(), "Be terse.", "hi", mcp.as_deref(), None,
                super::Session::Resume("00000000-0000-7000-8000-000000000000"), None).await;
            println!("{} missing session: {:?}", a.id, gone.map(|r| r.text));
        }
    }
}
