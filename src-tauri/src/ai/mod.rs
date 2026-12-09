//! AI providers behind one entry point, [`run`]. A provider is an id plus a
//! [`Protocol`]; features build a [`Turn`] and never look at the provider.

mod acp;
mod claude;
mod codex;
mod features;
mod openai;
mod prompts;
pub mod tools;

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};
use tokio::process::{Child, Command};

use crate::app_db::{AppDb, LlmMessage, LlmMessageContent, LlmMessageWithContents};
use crate::recorder::SharedRecorder;
use crate::types::{AiStreamEvent, TokenUsage};

pub use features::*;
use tools::{truncate_utf8, SelektTools, Toolset};

use std::sync::Arc;

use saddler::error::classify;
use saddler::mcp::Registration;
use saddler::providers::acp::{builtin_agent, AcpConfig, AcpProvider};
use saddler::providers::claude::{ClaudeConfig, ClaudeProvider};
use saddler::providers::codex::{CodexConfig, CodexProvider};
use saddler::providers::compatible::{
    CompatibleApi, CompatibleConfig, CompatibleHarness, CompatibleProvider,
};
use saddler::{
    EventSink, OutputSchema, ProviderError, ToolHost, ToolTransport, TurnContext, TurnRequest,
    TurnResult,
};
use tokio_util::sync::CancellationToken;

/// The provider id of OpenAI-compatible endpoints; their config comes with each request.
pub const COMPATIBLE: &str = "openai";

/// The agent providers (built once) and the MCP server their turns reach Selekt's tools on.
pub struct Ai {
    agents: Vec<Arc<dyn saddler::Provider>>,
    mcp: saddler::mcp::Server,
}

impl Ai {
    /// `data_dir` holds Codex's home and the ACP agents' caches.
    pub async fn start(data_dir: &std::path::Path) -> Result<Self, String> {
        let home = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default());
        let claude = ClaudeProvider::new(ClaudeConfig {
            projects_dir: home.join(".claude/projects"),
            turn_pid_dir: data_dir.join("claude-turns"),
            ..Default::default()
        });
        claude.reap_stale_turns().await;
        let mut agents: Vec<Arc<dyn saddler::Provider>> = vec![
            Arc::new(claude),
            Arc::new(CodexProvider::new(CodexConfig {
                home: data_dir.join("codex-home"),
                ..Default::default()
            })),
        ];
        for id in ["opencode", "antigravity", "grok"] {
            agents.push(Arc::new(AcpProvider::new(AcpConfig {
                agent: builtin_agent(id).ok_or_else(|| format!("unknown ACP agent {id}"))?,
                cache_dir: Some(data_dir.join("acp")),
                ..Default::default()
            })));
        }
        let mcp = saddler::mcp::Server::new();
        mcp.start().await.map_err(|e| e.to_string())?;
        log::info!("[MCP] Server listening on port {}", mcp.port());
        Ok(Self { agents, mcp })
    }

    /// The provider for `cfg`. Unknown ids are OpenAI-compatible endpoints.
    pub fn provider(&self, cfg: &ProviderConfig) -> Arc<dyn saddler::Provider> {
        let id = match cfg.provider {
            "claude-cli" => "claude-code",
            id => id,
        };
        self.agents
            .iter()
            .find(|p| p.id() == id)
            .cloned()
            .unwrap_or_else(|| Arc::new(compatible(cfg.api_key, cfg.base_url)))
    }

    /// The request and context for a turn of `provider` in Selekt's agent dir, limited
    /// to `tools` (none when unset). Keep the registration until the turn ends.
    pub fn prepare(
        &self,
        provider: &dyn saddler::Provider,
        mut req: TurnRequest,
        tools: Option<SelektTools>,
        sink: Arc<dyn EventSink>,
    ) -> (TurnRequest, TurnContext, Option<Registration>) {
        let mut cx = TurnContext::new(CancellationToken::new(), sink);
        let in_process = provider.caps().tool_transport == ToolTransport::InProcess;
        req.cwd = work_dir();
        if !in_process {
            // No built-in tools (Bash, Read, ...): only Selekt's.
            req.tools = Some(String::new());
        }
        req.allowed_tools = Some(
            tools
                .as_ref()
                .map_or_else(Vec::new, |t| t.toolset.allowed()),
        );
        let mut reg = None;
        if let Some(t) = tools {
            let host: Arc<dyn ToolHost> = Arc::new(t);
            if in_process {
                cx.tools = Some(host);
            } else {
                let (mcp, r) =
                    self.mcp
                        .register(tools::SERVER, host, req.allowed_tools.clone(), None);
                req.host_mcp = Some(mcp);
                reg = Some(r);
            }
        }
        (req, cx, reg)
    }
}

/// An OpenAI-compatible `/chat/completions` endpoint. Selekt's base URLs end in `/v1`.
fn compatible(api_key: &str, base_url: Option<&str>) -> CompatibleHarness {
    let base = base_url
        .unwrap_or("https://api.openai.com")
        .trim()
        .trim_end_matches('/');
    CompatibleHarness::new(CompatibleConfig {
        provider: CompatibleProvider {
            id: COMPATIBLE.into(),
            name: "OpenAI-compatible".into(),
            base_url: base.strip_suffix("/v1").unwrap_or(base).into(),
            api_key: api_key.into(),
            api: CompatibleApi::ChatCompletions,
            ..Default::default()
        },
    })
}

/// A turn's outcome as the message to show when it failed.
pub fn outcome(r: Result<TurnResult, ProviderError>) -> Result<TurnResult, String> {
    match r {
        Ok(r) if !r.is_error || r.subtype == "error_max_turns" => Ok(r),
        Ok(r) => Err(classify(None, &r).0),
        Err(e) => Err(classify(Some(&e), &e.partial).0),
    }
}

/// One turn nothing resumes (titles, fixes, SQL generation). With `tools`, Selekt's
/// tools on that connection; a toolset with a [`tools::Finish`] answers as JSON text.
pub async fn one_shot(
    app: &AppHandle,
    cfg: &ProviderConfig<'_>,
    system: &str,
    prompt: &str,
    tools: Option<(&str, Toolset)>,
) -> Result<String, String> {
    let ai = app.state::<Ai>();
    let provider = ai.provider(cfg);
    let finish = tools.and_then(|(_, t)| t.finish());
    let structured = provider.caps().structured_output;
    let mut req = TurnRequest {
        model: cfg.model.unwrap_or_default().into(),
        system_prompt: system.into(),
        prompt: prompt.into(),
        ephemeral: true,
        skip_thinking: tools.is_none(),
        max_turns: if finish.is_some() { 10 } else { 0 },
        ..Default::default()
    };
    req.flags = provider.oneshot_flags(&req.model);
    match finish {
        Some(f) if structured => {
            req.output_schema = Some(OutputSchema {
                name: f.tool.name.into(),
                schema: f.tool.schema(),
            })
        }
        Some(f) => req.prompt = format!("{prompt}\n\n{}", f.text_hint),
        None => {}
    }
    let host = tools.map(|(connection_id, toolset)| SelektTools {
        app: app.clone(),
        connection_id: connection_id.into(),
        toolset,
        ui: None,
        recorder: None,
    });
    let (req, cx, _reg) = ai.prepare(&*provider, req, host, Arc::new(|_| {}));
    log::info!("[AI] one-shot {} model={:?}", provider.id(), req.model);
    let r = outcome(provider.run_turn(req, cx).await)?;
    match (r.subtype.as_str(), finish, r.structured_output) {
        ("error_max_turns", Some(f), _) => Err(f.exhausted.into()),
        (_, _, Some(answer)) => Ok(answer.to_string()),
        _ => Ok(r.text),
    }
}

pub enum Protocol {
    /// Claude Code's `-p --output-format stream-json`.
    ClaudeStreamJson,
    /// `codex exec --json`.
    Codex,
    /// Agent Client Protocol over stdio, started with these arguments.
    Acp(&'static [&'static str]),
    /// OpenAI-compatible `/chat/completions` over HTTP.
    OpenAi,
}

pub struct Provider {
    pub id: &'static str,
    pub bin: &'static str,
    pub login: &'static str,
    pub protocol: Protocol,
}

pub const PROVIDERS: &[Provider] = &[
    Provider {
        id: "claude-cli",
        bin: "claude",
        login: "claude auth login",
        protocol: Protocol::ClaudeStreamJson,
    },
    Provider {
        id: "codex",
        bin: "codex",
        login: "codex login",
        protocol: Protocol::Codex,
    },
    Provider {
        id: "opencode",
        bin: "opencode",
        login: "opencode auth login",
        protocol: Protocol::Acp(&["acp"]),
    },
    Provider {
        id: "antigravity",
        bin: "agy",
        login: "agy",
        protocol: Protocol::Acp(&["acp"]),
    },
    Provider {
        id: "grok",
        bin: "grok",
        login: "grok login",
        protocol: Protocol::Acp(&["agent", "stdio"]),
    },
    Provider {
        id: "openai",
        bin: "",
        login: "",
        protocol: Protocol::OpenAi,
    },
];

pub fn provider(id: &str) -> Option<&'static Provider> {
    PROVIDERS.iter().find(|p| p.id == id)
}

/// The provider for `id`; unknown ids are OpenAI-compatible endpoints.
pub fn resolve(id: &str) -> &'static Provider {
    provider(id).unwrap_or_else(|| provider("openai").expect("openai provider"))
}

pub struct ProviderConfig<'a> {
    pub provider: &'a str,
    pub api_key: &'a str,
    pub model: Option<&'a str>,
    pub base_url: Option<&'a str>,
}

impl<'a> ProviderConfig<'a> {
    pub fn new(
        provider: &'a str,
        api_key: &'a str,
        model: &'a Option<String>,
        base_url: &'a Option<String>,
    ) -> Self {
        let set = |s: &'a Option<String>| s.as_deref().filter(|s| !s.trim().is_empty());
        Self {
            provider,
            api_key,
            model: set(model),
            base_url: set(base_url),
        }
    }
}

/// Database tools exposed to a turn.
pub struct ToolScope<'a> {
    pub app: &'a AppHandle,
    pub connection_id: &'a str,
    pub toolset: Toolset,
}

/// Which provider-side session a turn runs in. Only agents keep one;
/// OpenAI-compatible endpoints get the full history every turn.
#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub enum Session<'a> {
    /// A one-off call nothing will resume (titles, SQL generation).
    Ephemeral,
    /// A new session the next turn can resume.
    Start,
    /// Continue this provider session id.
    Resume(&'a str),
}

pub struct Turn<'a> {
    pub system: &'a str,
    pub prompt: &'a str,
    pub history: &'a [LlmMessageWithContents],
    pub tools: Option<ToolScope<'a>>,
    /// Streams deltas, tool calls and UI actions when set.
    pub on_event: Option<&'a Channel<AiStreamEvent>>,
    /// Records the turn into the chat when set.
    pub recorder: Option<&'a SharedRecorder>,
    pub session: Session<'a>,
}

pub struct Reply {
    pub text: String,
    pub usage: TokenUsage,
    /// The provider session id to resume next turn (`None` for ephemeral turns
    /// and OpenAI-compatible endpoints).
    pub session: Option<String>,
}

/// True for providers that keep the conversation themselves and can resume it.
pub fn keeps_session(id: &str) -> bool {
    !matches!(resolve(id).protocol, Protocol::OpenAi)
}

/// Run one turn. For toolsets with a [`Finish`], the reply text is the answer as JSON.
pub async fn run(cfg: &ProviderConfig<'_>, turn: &Turn<'_>) -> Result<Reply, String> {
    let p = resolve(cfg.provider);
    if let Protocol::OpenAi = p.protocol {
        return openai::run(cfg, turn).await;
    }
    let path = find_binary(p.bin)
        .ok_or_else(|| format!("`{}` not found. Install it, then run `{}`.", p.bin, p.login))?;
    log::info!(
        "[AI] {} ({}) model={:?} tools={:?}",
        p.id,
        path,
        cfg.model,
        turn.tools.as_ref().map(|s| s.toolset)
    );
    // Claude Code's stream carries its tool calls; other agents' calls are recorded
    // by the MCP server.
    let mcp_recorder = match p.protocol {
        Protocol::ClaudeStreamJson => None,
        _ => turn.recorder.cloned(),
    };
    let mcp = turn.tools.as_ref().map(|s| {
        let host = std::sync::Arc::new(tools::SelektTools {
            app: s.app.clone(),
            connection_id: s.connection_id.to_string(),
            toolset: s.toolset,
            ui: turn.on_event.cloned(),
            recorder: mcp_recorder,
        });
        s.app
            .state::<Ai>()
            .mcp
            .register(tools::SERVER, host, Some(s.toolset.allowed()), None)
    });
    let url = mcp.as_ref().map(|(m, _)| m.url.as_str());
    let prompt = agent_prompt(turn);
    let result = match p.protocol {
        Protocol::ClaudeStreamJson => claude::run(&path, cfg.model, turn, &prompt, url).await,
        Protocol::Codex => {
            codex::run(
                &path,
                cfg.model,
                turn.system,
                &prompt,
                url,
                turn.on_event,
                turn.session,
                turn.recorder,
            )
            .await
        }
        Protocol::Acp(args) => {
            acp::run(
                p,
                &path,
                args,
                cfg.model,
                turn.system,
                &prompt,
                url,
                turn.on_event,
                turn.session,
                turn.recorder,
            )
            .await
        }
        Protocol::OpenAi => unreachable!("handled above"),
    };
    drop(mcp);
    result
}

/// A resumed agent session already holds the history; a new one gets the
/// transcript inline. Agents are asked for JSON when the toolset's answer tool
/// is not theirs to call.
fn agent_prompt(turn: &Turn) -> String {
    let mut prompt = turn.prompt.to_string();
    if let Some(f) = turn.tools.as_ref().and_then(|s| s.toolset.finish()) {
        prompt = format!("{}\n\n{}", prompt, f.text_hint);
    }
    match turn.session {
        Session::Resume(_) => prompt,
        _ => with_transcript(turn.history, &prompt),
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

impl AgentModel {
    fn new(value: &str, label: &str) -> Self {
        AgentModel {
            value: value.into(),
            label: label.into(),
        }
    }
}

/// Install state, sign-in and model list for one provider. `api_key` and
/// `base_url` only apply to the OpenAI-compatible provider.
pub async fn provider_status(id: &str, api_key: &str, base_url: &str) -> ProviderStatus {
    let Some(p) = provider(id) else {
        return ProviderStatus {
            detail: Some(format!("Unknown provider {}", id)),
            ..Default::default()
        };
    };
    if let Protocol::OpenAi = p.protocol {
        return openai::status(api_key, base_url).await;
    }
    let mut st = ProviderStatus {
        login: p.login.into(),
        ..Default::default()
    };
    let Some(path) = find_binary(p.bin) else {
        return st;
    };
    st.installed = true;
    st.path = Some(path.clone());
    let signed_out = || format!("Not signed in. Run `{}` in a terminal.", p.login);
    let result = match p.protocol {
        Protocol::ClaudeStreamJson => claude::status(&path, signed_out).await,
        Protocol::Codex => codex::status(&path, signed_out).await.map(|m| (None, m)),
        Protocol::Acp(args) => acp::models(p, &path, args).await.map(|m| (None, m)),
        Protocol::OpenAi => unreachable!("handled above"),
    };
    match result {
        Ok((detail, models)) => {
            st.connected = true;
            st.detail = detail;
            st.models = models;
        }
        Err(e) => st.detail = Some(e),
    }
    st
}

// ─── Agent processes ───

/// Resolve a CLI binary. GUI apps on macOS start with a minimal PATH, so the
/// usual per-user install dirs are checked after PATH.
pub fn find_binary(bin: &str) -> Option<String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let path = std::env::var("PATH").unwrap_or_default();
    let extra = [
        ".local/bin",
        ".opencode/bin",
        ".grok/bin",
        ".claude/local",
        ".bun/bin",
        ".npm-global/bin",
        ".volta/bin",
        "bin",
    ];
    std::env::split_paths(&path)
        .chain(extra.iter().map(|d| std::path::Path::new(&home).join(d)))
        .chain(["/opt/homebrew/bin", "/usr/local/bin"].map(std::path::PathBuf::from))
        .map(|d| d.join(bin))
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().into_owned())
}

/// Empty scratch dir the agents run in, so they never see a real project. Claude Code
/// and Codex file their sessions under it, so resumes must run here too.
fn work_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join("selekt-agent");
    let _ = std::fs::create_dir_all(&dir);
    dir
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

async fn output(path: &str, args: &[&str]) -> Result<std::process::Output, String> {
    let fut = Command::new(path)
        .args(args)
        .current_dir(work_dir())
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    tokio::time::timeout(std::time::Duration::from_secs(20), fut)
        .await
        .map_err(|_| "Timed out".to_string())?
        .map_err(|e| e.to_string())
}

pub(crate) fn send(on_event: Option<&Channel<AiStreamEvent>>, ev: AiStreamEvent) {
    if let Some(ch) = on_event {
        let _ = ch.send(ev);
    }
}

/// Convert loaded LLM thread messages into XML format for Claude CLI.
pub(crate) fn history_to_claude_cli_xml(messages: &[LlmMessageWithContents]) -> String {
    if messages.is_empty() {
        return String::new();
    }
    let mut parts = vec![
        "This conversation started earlier; continue from the history below. Do not re-greet."
            .to_string(),
        "<conversation_history>".to_string(),
    ];
    for msg in messages {
        parts.push(format!("<message role=\"{}\">", msg.role));
        for c in &msg.contents {
            let parsed: serde_json::Value = serde_json::from_str(&c.content).unwrap_or_default();
            match c.content_type.as_str() {
                "text" => {
                    if let Some(t) = parsed["text"].as_str() {
                        parts.push(t.to_string());
                    }
                }
                "tool_use" => {
                    let name = parsed["name"].as_str().unwrap_or("?");
                    let input = &parsed["input"];
                    parts.push(format!("[Tool call: {} — {}]", name, input));
                }
                "tool_result" => {
                    let content = parsed["content"].as_str().unwrap_or("");
                    parts.push(format!("[Tool result: {}]", truncate_utf8(content, 500)));
                }
                _ => {}
            }
        }
        parts.push("</message>".to_string());
    }
    parts.push("</conversation_history>".to_string());
    parts.join("\n")
}

/// The new message for a fresh provider session: the chat so far, then the message.
/// A provider switch, a fork, or a lost provider session all land here.
pub(crate) fn with_transcript(messages: &[LlmMessageWithContents], user_message: &str) -> String {
    let history = history_to_claude_cli_xml(messages);
    if history.is_empty() {
        user_message.to_string()
    } else {
        format!("{}\n\n{}", history, user_message)
    }
}

/// Helper to persist a message with content blocks to the app DB.
pub(crate) fn persist_llm_message(
    app_db: &AppDb,
    session_id: &str,
    idx: i64,
    role: &str,
    model_id: &str,
    contents: &[(String, serde_json::Value)], // (type, content_json)
) -> String {
    let uid = uuid::Uuid::now_v7().to_string();
    let msg = LlmMessage {
        uid: uid.clone(),
        session_id: session_id.to_string(),
        idx,
        role: role.to_string(),
        model_id: model_id.to_string(),
        input_tokens: 0,
        output_tokens: 0,
        cache_creation_input_tokens: 0,
        cache_read_input_tokens: 0,
        created_at: String::new(),
    };
    let content_rows: Vec<LlmMessageContent> = contents
        .iter()
        .enumerate()
        .map(|(i, (ctype, cjson))| LlmMessageContent {
            uid: uuid::Uuid::now_v7().to_string(),
            message_uid: uid.clone(),
            idx: i as i64,
            content_type: ctype.clone(),
            content: cjson.to_string(),
        })
        .collect();
    if let Err(e) = app_db.save_llm_message(&msg, &content_rows) {
        log::error!("[AI] Failed to persist message: {}", e);
    }
    uid
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_ids_resolve() {
        for id in [
            "claude-cli",
            "codex",
            "opencode",
            "antigravity",
            "grok",
            "openai",
        ] {
            assert_eq!(resolve(id).id, id);
        }
        assert!(matches!(
            resolve("claude-cli").protocol,
            Protocol::ClaudeStreamJson
        ));
        assert!(matches!(resolve("codex").protocol, Protocol::Codex));
        assert!(matches!(
            resolve("opencode").protocol,
            Protocol::Acp(["acp"])
        ));
        assert!(matches!(
            resolve("grok").protocol,
            Protocol::Acp(["agent", "stdio"])
        ));
        assert!(matches!(resolve("openai").protocol, Protocol::OpenAi));
        for unknown in ["", "anthropic", "ollama"] {
            assert_eq!(resolve(unknown).id, "openai");
            assert!(provider(unknown).is_none());
        }
    }

    /// `cargo test live_provider_statuses -- --ignored --nocapture`
    #[tokio::test]
    #[ignore]
    async fn live_provider_statuses() {
        for p in PROVIDERS {
            let st = provider_status(p.id, "", "").await;
            let first: Vec<&str> = st.models.iter().take(3).map(|m| m.value.as_str()).collect();
            println!(
                "{}: installed={} connected={} detail={:?} models={} {:?}",
                p.id,
                st.installed,
                st.connected,
                st.detail,
                st.models.len(),
                first
            );
        }
    }

    /// Live check against the installed Codex and ACP agents (needs sign-in and network):
    /// `SELEKT_TEST_MCP=http://127.0.0.1:47811/mcp cargo test live_agents -- --ignored --nocapture`
    /// with an MCP server exposing `list_tables` at that URL. `SELEKT_TEST_AGENT` and
    /// `SELEKT_TEST_MODEL` narrow the run to one agent and model.
    #[tokio::test]
    #[ignore]
    async fn live_agents() {
        let mcp = std::env::var("SELEKT_TEST_MCP").ok();
        let only = std::env::var("SELEKT_TEST_AGENT").ok();
        let model = std::env::var("SELEKT_TEST_MODEL").ok();
        let prompt = if mcp.is_some() {
            "Call the list_tables tool once and reply with the table names only."
        } else {
            "Reply with exactly: pong"
        };
        for p in PROVIDERS {
            let Some(path) =
                find_binary(p.bin).filter(|_| only.as_deref().is_none_or(|o| o == p.id))
            else {
                continue;
            };
            let turn = |prompt: &str, resume: Option<&str>, rec: Option<&SharedRecorder>| {
                let (path, model, mcp, prompt) =
                    (path.clone(), model.clone(), mcp.clone(), prompt.to_string());
                let (resume, rec) = (resume.map(str::to_string), rec.cloned());
                async move {
                    let (model, mcp, rec) = (model.as_deref(), mcp.as_deref(), rec.as_ref());
                    let session = resume.as_deref().map_or(Session::Start, Session::Resume);
                    match p.protocol {
                        Protocol::Codex => Some(
                            codex::run(&path, model, "Be terse.", &prompt, mcp, None, session, rec)
                                .await,
                        ),
                        Protocol::Acp(args) => Some(
                            acp::run(
                                p,
                                &path,
                                args,
                                model,
                                "Be terse.",
                                &prompt,
                                mcp,
                                None,
                                session,
                                rec,
                            )
                            .await,
                        ),
                        Protocol::ClaudeStreamJson | Protocol::OpenAi => None,
                    }
                }
            };
            let log: std::sync::Arc<std::sync::Mutex<Vec<String>>> = Default::default();
            let sink = log.clone();
            let rec = crate::recorder::TurnRecorder::new(0, move |_, role, blocks| {
                sink.lock().unwrap().push(format!(
                    "{role}: {}",
                    serde_json::to_string(blocks).unwrap()
                ));
            })
            .shared();
            let Some(first) = turn(prompt, None, Some(&rec)).await else {
                continue;
            };
            rec.lock().unwrap().flush();
            println!("{} recorded: {:?}", p.id, log.lock().unwrap());
            let first = match first {
                Ok(r) => r,
                Err(e) => {
                    println!("{}: {e}", p.id);
                    continue;
                }
            };
            println!(
                "{}: {:?} {:?} session={:?}",
                p.id, first.text, first.usage, first.session
            );
            let Some(sid) = first.session.as_deref() else {
                continue;
            };
            let again = turn("What exactly did you reply last time?", Some(sid), None)
                .await
                .unwrap();
            println!(
                "{} resumed: {:?}",
                p.id,
                again.map(|r| (r.text, r.usage, r.session))
            );
            let gone = turn("hi", Some("00000000-0000-7000-8000-000000000000"), None)
                .await
                .unwrap();
            println!("{} missing session: {:?}", p.id, gone.map(|r| r.text));
        }
    }

    fn request(schema: &str, table: Option<&str>) -> crate::types::AiRequest {
        crate::types::AiRequest {
            prompt: "count users".into(),
            schema_context: "TABLES IN DATABASE: users".into(),
            current_query: Some("select 1".into()),
            error_message: None,
            query_result_preview: Some(String::new()),
            active_view: Some("content".into()),
            active_table: table.map(Into::into),
            active_schema: Some(schema.into()),
            session_id: None,
            connection_id: None,
            provider: "claude-cli".into(),
            api_key: String::new(),
            model: None,
            base_url: None,
            db_type: Default::default(),
        }
    }

    #[test]
    fn system_prompt_ignores_what_the_user_is_viewing() {
        use prompts::{build_ai_prompts, with_context};
        let (sys_a, ctx_a) = build_ai_prompts(
            &request("public", Some("users")),
            Some("CREATE TABLE users ()"),
        );
        let (sys_b, ctx_b) = build_ai_prompts(&request("sales", None), None);
        let (user_a, user_b) = (
            with_context("count users", ctx_a.as_deref()),
            with_context("count users", ctx_b.as_deref()),
        );
        assert_eq!(sys_a, sys_b, "cacheable across turns");
        assert!(user_a.starts_with("count users\n\n<context>\nSelected schema: public\n\nViewing: content (table: users)"), "{user_a}");
        assert!(
            user_a.contains("CREATE TABLE users ()") && user_a.contains("```sql\nselect 1\n```")
        );
        assert!(!user_a.contains("results"), "empty fields are skipped");
        assert!(
            user_b.contains("Selected schema: sales\n\nViewing: content\n\n"),
            "{user_b}"
        );
    }

    #[test]
    fn recorded_turn_replays_as_sent() {
        use prompts::with_context;
        let db = std::sync::Arc::new(AppDb::open(std::path::Path::new(":memory:")).unwrap());
        db.save_connection(&crate::app_db::StoredConnection {
            id: "c".into(),
            name: "n".into(),
            host: String::new(),
            port: 5432,
            database: String::new(),
            username: String::new(),
            ssl_mode: "prefer".into(),
            color: None,
            db_type: Default::default(),
            file_path: None,
            ssh_config: None,
        })
        .unwrap();
        db.create_session("s", "c", None).unwrap();
        let sink_db = db.clone();
        let mut r = crate::recorder::TurnRecorder::new(0, move |idx, role, blocks| {
            persist_llm_message(&sink_db, "s", idx, role, "openai/m", blocks);
        });
        r.prompt("count users", Some("Selected schema: public"));
        r.thinking("plan");
        r.text("Checking.");
        r.tool_use(
            "call_1",
            "run_sql",
            serde_json::json!({"sql": "select count(*) from users"}),
        );
        r.tool_result("call_1", "42", false);
        r.text("There are 42 users.");
        drop(r);

        let rows = db.load_thread_messages("s").unwrap();
        let kinds: Vec<Vec<&str>> = rows
            .iter()
            .map(|m| m.contents.iter().map(|c| c.content_type.as_str()).collect())
            .collect();
        assert_eq!(
            kinds,
            [
                vec!["text", "context"],
                vec!["thinking", "text", "tool_use"],
                vec!["tool_result"],
                vec!["text"]
            ]
        );

        let openai = openai::history_to_openai(&rows);
        assert_eq!(
            openai[0]["content"],
            with_context("count users", Some("Selected schema: public"))
        );
        assert_eq!(openai[1]["content"], "Checking.");
        assert_eq!(openai[1]["tool_calls"][0]["id"], "call_1");
        assert_eq!(
            openai[2],
            serde_json::json!({"role": "tool", "tool_call_id": "call_1", "content": "42"})
        );
        assert_eq!(openai[3]["content"], "There are 42 users.");
        assert_eq!(openai.len(), 4);

        let transcript = with_transcript(&rows, "next");
        assert!(transcript.contains("count users") && transcript.contains("[Tool result: 42]"));
        assert!(
            !transcript.contains("plan") && !transcript.contains("Selected schema"),
            "no thinking or stale context"
        );
    }
}
