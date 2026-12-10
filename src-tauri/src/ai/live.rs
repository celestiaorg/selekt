//! Live smoke against the installed agents and an OpenAI-compatible endpoint, through
//! the same chat and one-shot paths the commands use, with Selekt's read tools on a
//! SQLite database:
//!
//! `SELEKT_LIVE=1 cargo test live_providers -- --ignored --nocapture`
//!
//! `SELEKT_LIVE_ONLY=codex,grok` narrows the run. The compatible endpoint is
//! `SELEKT_LIVE_BASE_URL` (default LM Studio, `http://localhost:1234/v1`),
//! `SELEKT_LIVE_KEY` and `SELEKT_LIVE_MODEL`. `SELEKT_LIVE_MODEL_<ID>` (e.g.
//! `SELEKT_LIVE_MODEL_CLAUDE_CODE=haiku`) picks an agent's model.

use std::sync::{Arc, Mutex};

use saddler::{ToolCallMeta, ToolHost, ToolOutcome, ToolSpec, TurnRequest};
use serde_json::Value;
use tauri::ipc::Channel;

use super::chat::{chat_turn, create_session};
use super::prompts::build_generate_sql_system_prompt;
use super::tools::{read_tool, Toolset};
use super::{parse_generate_fallback, Ai, ProviderConfig, Tools};
use crate::app_db::{AppDb, StoredConnection};
use crate::db::{DbKind, SharedDbManager};
use crate::types::{AiStreamEvent, ConnectionConfig};

const CONN: &str = "live";

/// Selekt's read tools without the app around them.
struct ReadTools(SharedDbManager);

#[async_trait::async_trait]
impl ToolHost for ReadTools {
    fn tools(&self, _allowed: Option<&[String]>) -> Vec<ToolSpec> {
        Toolset::Generate.tools().map(|t| t.spec()).collect()
    }

    async fn call(&self, name: &str, args: &str, _meta: ToolCallMeta) -> ToolOutcome {
        let name = name.rsplit("__").next().unwrap_or(name);
        let input: Value = serde_json::from_str(args).unwrap_or_default();
        let result = match crate::db::get_conn(&self.0, CONN).await {
            Ok(conn) => read_tool(&conn, name, &input).await,
            Err(e) => Err(e),
        };
        let (text, is_error) = match result {
            Ok(t) => (t, false),
            Err(e) => (format!("Error: {e}"), true),
        };
        ToolOutcome {
            text,
            is_error,
            ..Default::default()
        }
    }
}

struct Live {
    ai: Ai,
    app_db: AppDb,
    db: SharedDbManager,
    dir: std::path::PathBuf,
}

async fn setup() -> Live {
    let dir = std::env::temp_dir().join(format!("selekt-live-{}", uuid::Uuid::now_v7()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("pets.db");
    rusqlite::Connection::open(&file)
        .unwrap()
        .execute_batch(
            "CREATE TABLE pets (name TEXT, species TEXT);
             INSERT INTO pets VALUES ('Miso', 'cat'), ('Rex', 'dog'), ('Zephyr', 'axolotl'), ('Bolt', 'dog');",
        )
        .unwrap();
    let db = crate::db::create_db_manager();
    let config = ConnectionConfig {
        id: CONN.into(),
        name: "pets".into(),
        host: String::new(),
        port: 0,
        database: String::new(),
        user: String::new(),
        password: String::new(),
        ssl_mode: String::new(),
        color: None,
        db_type: DbKind::Sqlite,
        file_path: Some(file.to_string_lossy().into()),
        ssh_config: None,
    };
    db.lock().await.connect(&config).await.unwrap();
    let app_db = AppDb::open(&dir.join("selekt.db")).unwrap();
    app_db
        .save_connection(&StoredConnection {
            id: CONN.into(),
            name: "pets".into(),
            host: String::new(),
            port: 0,
            database: String::new(),
            username: String::new(),
            ssl_mode: String::new(),
            color: None,
            db_type: DbKind::Sqlite,
            file_path: config.file_path.clone(),
            ssh_config: None,
        })
        .unwrap();
    let ai = Ai::start(&dir, app_db.shared_conn()).await.unwrap();
    Live {
        ai,
        app_db,
        db,
        dir,
    }
}

struct Endpoint {
    id: &'static str,
    model: String,
    api_key: String,
    base_url: Option<String>,
}

impl Endpoint {
    fn cfg(&self) -> ProviderConfig<'_> {
        ProviderConfig {
            provider: self.id,
            api_key: &self.api_key,
            model: Some(self.model.as_str()).filter(|m| !m.is_empty()),
            base_url: self.base_url.as_deref(),
        }
    }
}

fn endpoint(id: &'static str) -> Endpoint {
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let key = format!("SELEKT_LIVE_MODEL_{}", id.to_uppercase().replace('-', "_"));
    if id == super::COMPATIBLE {
        return Endpoint {
            id,
            model: env("SELEKT_LIVE_MODEL").unwrap_or_else(|| "qwen/qwen4-35b-a3b".into()),
            api_key: env("SELEKT_LIVE_KEY").unwrap_or_default(),
            base_url: Some(
                env("SELEKT_LIVE_BASE_URL").unwrap_or_else(|| "http://localhost:1234/v1".into()),
            ),
        };
    }
    let default = if id == "claude-code" { "haiku" } else { "" };
    Endpoint {
        id,
        model: env(&key).unwrap_or_else(|| default.into()),
        api_key: String::new(),
        base_url: None,
    }
}

/// The turn's reply and the tools it called.
async fn ask(
    live: &Live,
    e: &Endpoint,
    session: &str,
    prompt: &str,
    context: Option<&str>,
) -> (String, Vec<String>) {
    let events: Arc<Mutex<Vec<Value>>> = Arc::default();
    let sink = events.clone();
    let ch: Channel<AiStreamEvent> = Channel::new(move |body| {
        if let tauri::ipc::InvokeResponseBody::Json(j) = body {
            sink.lock().unwrap().push(serde_json::from_str(&j).unwrap());
        }
        Ok(())
    });
    let tools: Tools = (Toolset::Generate, Arc::new(ReadTools(live.db.clone())));
    let req = TurnRequest {
        system_prompt: "You answer questions about the user's SQLite database. Use the tools to look things up; never guess.".into(),
        prompt: prompt.into(),
        turn_append_prompt: super::prompts::context_block(context),
        ..Default::default()
    };
    let r = chat_turn(&live.ai, &e.cfg(), Some(session), req, Some(tools), &ch).await;
    let events = events.lock().unwrap();
    let called = events
        .iter()
        .filter(|e| e["event"] == "ToolCall")
        .map(|e| e["data"]["name"].as_str().unwrap_or_default().to_string())
        .collect();
    let streamed: String = events
        .iter()
        .filter(|e| e["event"] == "Delta")
        .filter_map(|e| e["data"]["content"].as_str())
        .collect();
    (
        r.map(|_| streamed).unwrap_or_else(|e| format!("ERROR {e}")),
        called,
    )
}

/// Session files the CLIs keep of their own, to check one-shots leave none.
fn cli_history(live: &Live) -> usize {
    let home = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default());
    let mut roots: Vec<std::path::PathBuf> = std::fs::read_dir(home.join(".claude/projects"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|d| d.path())
        .filter(|p| p.to_string_lossy().contains("selekt-agent"))
        .collect();
    roots.push(live.dir.join("codex-home/sessions"));
    roots.iter().map(|r| count_files(r)).sum()
}

fn count_files(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|d| {
            let p = d.path();
            if p.is_dir() {
                count_files(&p)
            } else {
                1
            }
        })
        .sum()
}

async fn smoke(live: &Live, e: &Endpoint, other: &Endpoint) -> Vec<(&'static str, bool, String)> {
    let mut out = Vec::new();
    let mut check = |name: &'static str, ok: bool, detail: String| out.push((name, ok, detail));
    let chat = create_session(&live.ai, &live.app_db, CONN, None)
        .await
        .unwrap();

    let (reply, called) = ask(
        live,
        e,
        &chat.id,
        "What is the name of the axolotl in the pets table? Reply with just the name.",
        None,
    )
    .await;
    check(
        "tool call",
        reply.contains("Zephyr") && !called.is_empty(),
        format!("{called:?} {reply:?}"),
    );
    let store = live.ai.sessions.store();
    let handle = store
        .get_session(&chat.id.as_str().into())
        .await
        .unwrap()
        .unwrap()
        .provider_ref;

    let (reply, _) = ask(
        live,
        e,
        &chat.id,
        "Which name did you just give me? Reply with just the name, no tools.",
        None,
    )
    .await;
    let after = store
        .get_session(&chat.id.as_str().into())
        .await
        .unwrap()
        .unwrap()
        .provider_ref;
    check(
        "resume",
        reply.contains("Zephyr"),
        format!("handle {handle:?} → {after:?}, {reply:?}"),
    );

    let (reply, _) = ask(
        live,
        other,
        &chat.id,
        "Which species did I ask about first? Reply with one word, no tools.",
        None,
    )
    .await;
    check(
        "switch",
        reply.to_lowercase().contains("axolotl"),
        format!("to {}: {reply:?}", other.id),
    );

    let t = store.transcript(&chat.id.as_str().into()).await.unwrap();
    let second_prompt = t
        .iter()
        .position(|m| {
            m.content.iter().any(|b| {
                b.as_text()
                    .is_some_and(|p| p.text.starts_with("Which name"))
            })
        })
        .unwrap();
    let fork =
        super::chat::fork_session(&live.ai, &live.app_db, &chat.id, &t[second_prompt - 1].id)
            .await
            .unwrap();
    let (reply, _) = ask(
        live,
        e,
        &fork.id,
        "Which species did I ask about? Reply with one word, no tools.",
        None,
    )
    .await;
    let fork_len = store
        .transcript(&fork.id.as_str().into())
        .await
        .unwrap()
        .len();
    check(
        "fork",
        reply.to_lowercase().contains("axolotl") && fork_len == second_prompt + 2,
        format!("{fork_len} messages, {reply:?}"),
    );

    let tools: Tools = (Toolset::Generate, Arc::new(ReadTools(live.db.clone())));
    let listing = crate::db::get_conn(&live.db, CONN)
        .await
        .unwrap()
        .table_overview()
        .await
        .unwrap();
    let system = build_generate_sql_system_prompt(&listing, DbKind::Sqlite);
    let sql = live
        .ai
        .one_shot(&e.cfg(), &system, "names of all the dogs", Some(tools))
        .await
        .and_then(|t| parse_generate_fallback(&t));
    check(
        "generate SQL",
        sql.as_ref()
            .is_ok_and(|r| r.sql.to_lowercase().contains("pets")),
        format!("{sql:?}"),
    );

    let before = cli_history(live);
    let title = live
        .ai
        .one_shot(
            &e.cfg(),
            super::CHAT_TITLE_SYSTEM,
            &super::chat_title_prompt("How many dogs are in my pets table?"),
            None,
        )
        .await;
    let left = cli_history(live) - before;
    check(
        "title",
        title
            .as_ref()
            .is_ok_and(|t| (1..=8).contains(&t.split_whitespace().count()))
            && left == 0,
        format!("{title:?}, {left} new CLI session files"),
    );
    let chat = create_session(&live.ai, &live.app_db, CONN, None)
        .await
        .unwrap();
    let (reply, _) = ask(
        live,
        e,
        &chat.id,
        "Which table am I viewing right now? Reply with just the table name, no tools.",
        Some("Viewing: content (table: vet_visits)"),
    )
    .await;
    let stored = store.transcript(&chat.id.as_str().into()).await.unwrap()[0].content[0]
        .as_text()
        .unwrap()
        .text;
    check(
        "turn context",
        reply.contains("vet_visits") && !stored.contains("vet_visits"),
        format!("{reply:?}, stored {stored:?}"),
    );
    out
}

#[tokio::test]
#[ignore]
async fn live_providers() {
    if std::env::var_os("SELEKT_LIVE").is_none() {
        return;
    }
    let only = std::env::var("SELEKT_LIVE_ONLY").ok();
    let live = setup().await;
    let ids = [
        "claude-code",
        "codex",
        "opencode",
        "antigravity",
        "grok",
        super::COMPATIBLE,
    ];
    let mut failed = Vec::new();
    for id in ids {
        if only
            .as_deref()
            .is_some_and(|o| !o.split(',').any(|x| x == id))
        {
            continue;
        }
        let st = super::provider_status(&live.ai, id, "", "http://localhost:1234/v1").await;
        if !st.connected {
            println!("{id}: skipped ({:?})", st.detail);
            continue;
        }
        let other = if id == "claude-code" {
            "codex"
        } else {
            "claude-code"
        };
        for (check, ok, detail) in smoke(&live, &endpoint(id), &endpoint(other)).await {
            println!("{id} {check}: {} {detail}", if ok { "ok" } else { "FAIL" });
            if !ok {
                failed.push(format!("{id} {check}"));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&live.dir);
    assert!(failed.is_empty(), "{failed:?}");
}
