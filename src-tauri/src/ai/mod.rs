//! AI on saddler: the agent providers are built once in [`Ai`]; OpenAI-compatible
//! endpoints are built per request from the user's settings. Features build a
//! `TurnRequest` and never branch on the provider, only on its capabilities.

pub mod chat;
mod features;
pub mod legacy;
#[cfg(test)]
mod live;
mod prompts;
pub mod tools;

use std::sync::Arc;

use saddler::error::classify;
use saddler::mcp::Registration;
use saddler::providers::acp::{builtin_agent, AcpConfig, AcpProvider};
use saddler::providers::claude::{ClaudeConfig, ClaudeProvider};
use saddler::providers::codex::{CodexConfig, CodexProvider};
use saddler::providers::compatible::{
    CompatibleApi, CompatibleConfig, CompatibleHarness, CompatibleProvider,
};
use saddler::session::Sessions;
use saddler::store::sqlite::SqliteStore;
use saddler::{
    OutputSchema, Provider, ProviderError, ToolHost, ToolTransport, TurnContext, TurnRequest,
    TurnResult,
};
use serde::Serialize;
use tauri::{AppHandle, Manager};
use tokio_util::sync::CancellationToken;

pub use chat::ai_assist_stream;
pub use features::*;
use tools::{SelektTools, Toolset};

/// The provider id of OpenAI-compatible endpoints; their config comes with each request.
pub const COMPATIBLE: &str = "openai";

/// Table prefix of saddler's session store inside Selekt's database.
pub const STORE_PREFIX: &str = "saddler_";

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

/// A turn's tools: what it may call, and who runs the calls.
pub type Tools = (Toolset, Arc<dyn ToolHost>);

/// Selekt's tools on `connection_id`; UI actions go to `ui`.
pub fn selekt_tools(
    app: &AppHandle,
    connection_id: &str,
    toolset: Toolset,
    ui: Option<tauri::ipc::Channel<crate::types::AiStreamEvent>>,
) -> Tools {
    let host = SelektTools {
        app: app.clone(),
        connection_id: connection_id.into(),
        toolset,
        ui,
    };
    (toolset, Arc::new(host))
}

/// The agent providers, the MCP server their turns reach Selekt's tools on, and the
/// chat sessions.
pub struct Ai {
    agents: Vec<Arc<dyn Provider>>,
    mcp: saddler::mcp::Server,
    pub sessions: Sessions,
}

impl Ai {
    /// `data_dir` holds Codex's home and the ACP agents' caches; `conn` is Selekt's
    /// database, which also holds the chat transcripts.
    pub async fn start(
        data_dir: &std::path::Path,
        conn: Arc<std::sync::Mutex<rusqlite::Connection>>,
    ) -> Result<Self, String> {
        let home = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default());
        let claude = ClaudeProvider::new(ClaudeConfig {
            projects_dir: home.join(".claude/projects"),
            replace_system_prompt: true,
            turn_pid_dir: data_dir.join("claude-turns"),
            ..Default::default()
        });
        claude.reap_stale_turns().await;
        let mut agents: Vec<Arc<dyn Provider>> = vec![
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
                idle_timeout: Some(std::time::Duration::from_secs(600)),
                ..Default::default()
            })));
        }
        let store = SqliteStore::open(conn, STORE_PREFIX)
            .await
            .map_err(|e| e.to_string())?;
        let mcp = saddler::mcp::Server::new();
        mcp.start().await.map_err(|e| e.to_string())?;
        log::info!("[MCP] Server listening on port {}", mcp.port());
        Ok(Self {
            agents,
            mcp,
            sessions: Sessions::new(Arc::new(store)),
        })
    }

    pub fn agent(&self, id: &str) -> Option<Arc<dyn Provider>> {
        let id = if id == "claude-cli" {
            "claude-code"
        } else {
            id
        };
        self.agents.iter().find(|p| p.id() == id).cloned()
    }

    /// The provider for `cfg`. Unknown ids are OpenAI-compatible endpoints.
    pub fn provider(&self, cfg: &ProviderConfig) -> Arc<dyn Provider> {
        self.agent(cfg.provider)
            .unwrap_or_else(|| Arc::new(compatible(cfg.api_key, cfg.base_url)))
    }

    /// `req` set up for `provider` in Selekt's agent dir, limited to `tools` (none when
    /// unset). Keep the registration until the turn ends.
    pub fn prepare(
        &self,
        provider: &dyn Provider,
        mut req: TurnRequest,
        tools: Option<Tools>,
        cx: &mut TurnContext,
    ) -> (TurnRequest, Option<Registration>) {
        let in_process = provider.caps().tool_transport == ToolTransport::InProcess;
        req.cwd = work_dir();
        if !in_process {
            // No built-in tools (Bash, Read, ...): only Selekt's.
            req.tools = Some(String::new());
        }
        req.allowed_tools = Some(tools.as_ref().map_or_else(Vec::new, |(t, _)| t.allowed()));
        let Some((_, host)) = tools else {
            return (req, None);
        };
        if in_process {
            cx.tools = Some(host);
            return (req, None);
        }
        let (mcp, reg) = self
            .mcp
            .register(tools::SERVER, host, req.allowed_tools.clone(), None);
        req.host_mcp = Some(mcp);
        (req, Some(reg))
    }
}

/// An OpenAI-compatible `/chat/completions` endpoint.
fn compatible(api_key: &str, base_url: Option<&str>) -> CompatibleHarness {
    CompatibleHarness::new(CompatibleConfig {
        provider: CompatibleProvider {
            id: COMPATIBLE.into(),
            name: "OpenAI-compatible".into(),
            base_url: base_url.unwrap_or("https://api.openai.com").trim().into(),
            api_key: api_key.trim().into(),
            api: CompatibleApi::ChatCompletions,
            ..Default::default()
        },
    })
}

/// Empty scratch dir the agents run in, so they never see a real project.
fn work_dir() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join("selekt-agent");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// A turn's outcome, or the message to show when it failed. Running out of turns is
/// not a failure: the result carries what was done.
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
    let tools =
        tools.map(|(connection_id, toolset)| selekt_tools(app, connection_id, toolset, None));
    app.state::<Ai>().one_shot(cfg, system, prompt, tools).await
}

impl Ai {
    pub async fn one_shot(
        &self,
        cfg: &ProviderConfig<'_>,
        system: &str,
        prompt: &str,
        tools: Option<Tools>,
    ) -> Result<String, String> {
        let provider = self.provider(cfg);
        let finish = tools.as_ref().and_then(|(t, _)| t.finish());
        let req = one_shot_request(&*provider, cfg, system, prompt, finish);
        let mut cx = TurnContext::new(CancellationToken::new(), Arc::new(|_| {}));
        let (req, _registration) = self.prepare(&*provider, req, tools, &mut cx);
        log::info!("[AI] one-shot {} model={:?}", provider.id(), req.model);
        let r = outcome(provider.run_turn(req, cx).await)?;
        one_shot_answer(r, finish)
    }
}

/// Asks for the answer as structured output where the provider has it, else as JSON
/// text.
fn one_shot_request(
    provider: &dyn Provider,
    cfg: &ProviderConfig,
    system: &str,
    prompt: &str,
    finish: Option<&tools::Finish>,
) -> TurnRequest {
    let model = cfg.model.unwrap_or_default();
    let mut req = TurnRequest {
        model: model.into(),
        flags: provider.oneshot_flags(model),
        system_prompt: system.into(),
        prompt: prompt.into(),
        ephemeral: true,
        skip_thinking: finish.is_none(),
        ..Default::default()
    };
    if let Some(f) = finish {
        req.max_turns = 10;
        if provider.caps().structured_output {
            req.output_schema = Some(OutputSchema {
                name: f.tool.name.into(),
                schema: f.tool.schema(),
            });
        } else {
            req.prompt = format!("{prompt}\n\n{}", f.text_hint);
        }
    }
    req
}

fn one_shot_answer(r: TurnResult, finish: Option<&tools::Finish>) -> Result<String, String> {
    match (finish, r.structured_output) {
        (Some(f), _) if r.subtype == "error_max_turns" => Err(f.exhausted.into()),
        (_, Some(answer)) => Ok(answer.to_string()),
        _ => Ok(r.text),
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

/// Install state, sign-in and model list for one provider. `api_key` and
/// `base_url` only apply to the OpenAI-compatible provider.
pub async fn provider_status(ai: &Ai, id: &str, api_key: &str, base_url: &str) -> ProviderStatus {
    let base_url = Some(base_url).filter(|b| !b.trim().is_empty());
    let provider = match ai.agent(id) {
        Some(p) => p,
        None if id != COMPATIBLE => {
            return ProviderStatus {
                detail: Some(format!("Unknown provider {id}")),
                ..Default::default()
            }
        }
        None if api_key.trim().is_empty() && base_url.is_none() => {
            return ProviderStatus {
                installed: true,
                detail: Some("Add an API key or base URL".into()),
                ..Default::default()
            }
        }
        None => Arc::new(compatible(api_key, base_url)),
    };
    let st = provider.status().await;
    let mut out = ProviderStatus {
        installed: st.installed,
        connected: st.authenticated,
        path: Some(st.path).filter(|p| !p.is_empty()),
        detail: [st.error, st.account, st.email, st.login_method]
            .into_iter()
            .find(|s| !s.trim().is_empty()),
        login: st.login_hint,
        models: Vec::new(),
    };
    if !out.connected {
        if !out.login.is_empty() {
            let why = out.detail.take().unwrap_or_else(|| "Not signed in".into());
            out.detail = Some(format!(
                "{}. Run `{}` in a terminal.",
                why.trim_end_matches('.'),
                out.login
            ));
        }
        return out;
    }
    match provider.models().await {
        Ok(models) => {
            let prefix = format!("{}/", provider.id());
            out.models = models
                .into_iter()
                .map(|m| AgentModel {
                    value: m
                        .model_ref
                        .strip_prefix(&prefix)
                        .unwrap_or(&m.model_ref)
                        .to_string(),
                    label: m.label,
                })
                .collect();
        }
        Err(e) => out.detail = Some(e.message),
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use saddler::testing::ScriptedProvider;

    #[test]
    fn compatible_endpoints_take_the_base_url_as_given() {
        let p = compatible(" sk ", None);
        assert_eq!(p.id(), "openai");
        assert_eq!(p.config().base_url, "https://api.openai.com");
        assert_eq!(p.config().api_key, "sk");
        let gemini = "https://generativelanguage.googleapis.com/v1beta/openai";
        assert_eq!(compatible("", Some(gemini)).config().base_url, gemini);
    }

    fn cfg<'a>() -> ProviderConfig<'a> {
        ProviderConfig {
            provider: "x",
            api_key: "",
            model: Some("m"),
            base_url: None,
        }
    }

    #[test]
    fn structured_answers_and_the_json_text_fallback() {
        let generate = Toolset::Generate.finish();
        let schema_turn = ScriptedProvider::new(vec![]).imitating(Arc::new(compatible("", None)));
        let req = one_shot_request(&schema_turn, &cfg(), "sys", "count users", generate);
        assert_eq!(req.output_schema.as_ref().unwrap().name, "resolve_query");
        assert_eq!(req.prompt, "count users");
        assert!(req.ephemeral && !req.skip_thinking && req.max_turns > 0);

        let acp = AcpProvider::new(AcpConfig {
            agent: builtin_agent("opencode").unwrap(),
            ..Default::default()
        });
        let req = one_shot_request(&acp, &cfg(), "sys", "count users", generate);
        assert!(req.output_schema.is_none(), "ACP has no structured output");
        assert!(req.prompt.starts_with("count users\n\n") && req.prompt.contains("JSON object"));

        let answer = serde_json::json!({"sql": "select 1", "explanation": "one"});
        let structured = TurnResult {
            structured_output: Some(answer.clone()),
            ..Default::default()
        };
        let text = one_shot_answer(structured, generate).unwrap();
        assert_eq!(parse_generate_fallback(&text).unwrap().sql, "select 1");
        let fenced = TurnResult {
            text: format!("```json\n{answer}\n```"),
            ..Default::default()
        };
        let text = one_shot_answer(fenced, generate).unwrap();
        assert_eq!(parse_generate_fallback(&text).unwrap().sql, "select 1");

        let exhausted = TurnResult {
            subtype: "error_max_turns".into(),
            is_error: true,
            ..Default::default()
        };
        assert_eq!(
            one_shot_answer(outcome(Ok(exhausted)).unwrap(), generate),
            Err("Query generation exceeded maximum rounds".into())
        );
        let title = one_shot_request(&acp, &cfg(), "sys", "title", None);
        assert!(title.skip_thinking && title.output_schema.is_none() && title.prompt == "title");
    }

    #[test]
    fn failed_turns_become_messages() {
        let r = TurnResult {
            is_error: true,
            subtype: "error_during_execution".into(),
            text: "boom".into(),
            ..Default::default()
        };
        assert!(outcome(Ok(r)).unwrap_err().contains("boom"));
        let e = ProviderError::failed("no route");
        assert!(outcome(Err(e)).unwrap_err().contains("no route"));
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
            provider: "claude-code".into(),
            api_key: String::new(),
            model: None,
            base_url: None,
            db_type: Default::default(),
        }
    }

    #[test]
    fn system_prompt_ignores_what_the_user_is_viewing() {
        use prompts::{build_ai_prompts, context_block};
        let with_context = |prompt: &str, ctx: Option<&str>| {
            TurnRequest {
                turn_append_prompt: context_block(ctx),
                ..Default::default()
            }
            .with_turn_context(prompt)
        };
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
}
