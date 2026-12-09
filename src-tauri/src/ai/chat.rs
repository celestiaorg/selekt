//! The AI chat. Every `chat_session` row has a saddler session with the same id
//! (scope: the connection) that holds its transcript. [`Sessions`](saddler::session::Sessions)
//! decides each turn whether the provider resumes its own session, gets the
//! transcript injected (first turn, provider switch, fork), or rebuilds it from the
//! store (OpenAI-compatible).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use saddler::store::NewSession;
use saddler::{AgentEvent, EventSink, Message, SessionId, TurnContext, TurnRequest};
use serde_json::{json, Value};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tokio_util::sync::CancellationToken;

use super::prompts::*;
use super::tools::{truncate_utf8, Toolset};
use super::{extract_sql_from_response, outcome, selekt_tools, Ai, ProviderConfig, Tools};
use crate::app_db::{AppDb, ChatSession, LlmMessageContent, LlmMessageWithContents};
use crate::db::SharedDbManager;
use crate::types::*;

/// Tool rounds per chat turn, where the provider can cap them.
const MAX_TURNS: u32 = 50;

pub async fn ai_assist_stream(
    app: AppHandle,
    db: State<'_, SharedDbManager>,
    on_event: Channel<AiStreamEvent>,
    request: AiRequest,
) -> Result<(), String> {
    // Build a lightweight schema context: just table names for orientation.
    // The AI uses list_tables / describe_table tools to discover column details.
    // If the user is viewing a specific table, include focused detail for that table + FK neighbors.
    let mut request = request;
    let mut active_table_detail: Option<String> = None;
    if let Some(ref conn_id) = request.connection_id.clone() {
        let active_schema = request
            .active_schema
            .clone()
            .unwrap_or_else(|| "public".to_string());
        let active_table = request.active_table.clone();
        if let Ok((ctx, focused)) = async {
            let conn = crate::db::get_conn(&db, conn_id).await?;
            let listing = conn.table_listing(&active_schema).await?;
            let focused = if let Some(ref tbl) = active_table {
                conn.focused_schema_context(&active_schema, tbl).await.ok()
            } else {
                None
            };
            Ok::<_, String>((build_lightweight_context(&listing), focused))
        }
        .await
        {
            request.schema_context = ctx;
            active_table_detail = focused;
        }
    }

    let (system_prompt, turn_context) = build_ai_prompts(&request, active_table_detail.as_deref());
    let cfg = ProviderConfig::new(
        &request.provider,
        &request.api_key,
        &request.model,
        &request.base_url,
    );
    let session_id = request.session_id.as_deref().filter(|s| !s.is_empty());
    if let Some(id) = session_id {
        let model_id = format!("{}/{}", request.provider, cfg.model.unwrap_or_default());
        let _ = app.state::<AppDb>().set_session_model(id, &model_id);
    }
    let req = TurnRequest {
        system_prompt,
        prompt: with_context(&request.prompt, turn_context.as_deref()),
        display_text: request.prompt.clone(),
        ..Default::default()
    };
    let tools = request
        .connection_id
        .as_deref()
        .map(|c| selekt_tools(&app, c, Toolset::Full, Some(on_event.clone())));
    chat_turn(&app.state::<Ai>(), &cfg, session_id, req, tools, &on_event).await
}

/// Runs one chat turn on `session_id` (unrecorded without one), streaming to `on_event`.
pub async fn chat_turn(
    ai: &Ai,
    cfg: &ProviderConfig<'_>,
    session_id: Option<&str>,
    mut req: TurnRequest,
    tools: Option<Tools>,
    on_event: &Channel<AiStreamEvent>,
) -> Result<(), String> {
    let provider = ai.provider(cfg);
    req.model = cfg.model.unwrap_or_default().into();
    req.include_partials = true;
    req.max_turns = MAX_TURNS;
    let cancel = CancellationToken::new();
    let mut cx = TurnContext::new(cancel.clone(), ui_sink(on_event.clone(), cancel));
    let (req, _registration) = ai.prepare(&*provider, req, tools, &mut cx);
    log::info!(
        "[AI] Chat turn: provider={} session={:?}",
        provider.id(),
        session_id
    );
    let result = match session_id {
        Some(id) => {
            ai.sessions
                .run_turn(&SessionId::from(id), &*provider, req, cx)
                .await
        }
        None => provider.run_turn(req, cx).await,
    };
    match outcome(result) {
        Ok(r) => {
            if r.subtype == "error_max_turns" {
                let _ = on_event.send(AiStreamEvent::ToolLimitReached {
                    rounds: MAX_TURNS as usize,
                });
            }
            let sql = extract_sql_from_response(&r.text);
            let _ = on_event.send(AiStreamEvent::Done {
                content: r.text,
                sql,
            });
            Ok(())
        }
        Err(e) => {
            log::error!("[AI] Chat turn failed: {}", e);
            let _ = on_event.send(AiStreamEvent::Error { message: e.clone() });
            Err(e)
        }
    }
}

/// `mcp__selekt__run_sql` → `run_sql`.
fn tool_name(name: &str) -> &str {
    name.rsplit("__").next().unwrap_or(name)
}

/// Streams a turn's events to the chat UI. The turn is cancelled once the UI is gone.
fn ui_sink(ch: Channel<AiStreamEvent>, cancel: CancellationToken) -> Arc<dyn EventSink> {
    let tools = Mutex::new(HashMap::<String, String>::new());
    let streamed = AtomicBool::new(false);
    Arc::new(move |ev: AgentEvent| {
        if ev.nested() {
            return;
        }
        let out = match ev {
            AgentEvent::TextDelta { text, .. } => {
                streamed.store(true, Ordering::Relaxed);
                AiStreamEvent::Delta { content: text }
            }
            // A complete block repeats its deltas; it only shows when none streamed.
            AgentEvent::Text { text, .. } if !streamed.swap(false, Ordering::Relaxed) => {
                AiStreamEvent::Delta { content: text }
            }
            AgentEvent::ThinkingDelta { .. }
            | AgentEvent::ThinkingTokens { .. }
            | AgentEvent::Notice { .. } => AiStreamEvent::Thinking,
            AgentEvent::Step(s) => {
                let name = tool_name(&s.name).to_string();
                tools.lock().unwrap().insert(s.id, name.clone());
                AiStreamEvent::ToolCall {
                    name,
                    input: s.input,
                }
            }
            AgentEvent::ToolResult(r) => AiStreamEvent::ToolResult {
                name: tools
                    .lock()
                    .unwrap()
                    .remove(&r.id)
                    .unwrap_or_else(|| tool_name(&r.name).to_string()),
                summary: truncate_utf8(&r.text, 200),
            },
            _ => return,
        };
        if ch.send(out).is_err() {
            cancel.cancel();
        }
    })
}

// ─── Chat sessions ───

pub async fn create_session(
    ai: &Ai,
    app_db: &AppDb,
    connection_id: &str,
    model_id: Option<&str>,
) -> Result<ChatSession, String> {
    let id = uuid::Uuid::now_v7().to_string();
    ai.sessions
        .store()
        .create_session(NewSession {
            id: id.as_str().into(),
            scope: connection_id.into(),
            ..Default::default()
        })
        .await
        .map_err(|e| e.to_string())?;
    app_db
        .create_session(&id, connection_id, model_id)
        .map_err(|e| e.to_string())
}

/// A new chat holding `session_id`'s messages through `message_uid`.
pub async fn fork_session(
    ai: &Ai,
    app_db: &AppDb,
    session_id: &str,
    message_uid: &str,
) -> Result<ChatSession, String> {
    let fork = ai
        .sessions
        .fork(&session_id.into(), &message_uid.into())
        .await
        .map_err(|e| e.to_string())?;
    app_db
        .insert_fork(&fork.id, session_id)
        .map_err(|e| e.to_string())
}

pub async fn delete_session(ai: &Ai, app_db: &AppDb, session_id: &str) -> Result<(), String> {
    app_db
        .delete_session(session_id)
        .map_err(|e| e.to_string())?;
    ai.sessions
        .store()
        .delete_session(&session_id.into())
        .await
        .map_err(|e| e.to_string())
}

/// Drops the transcripts of a deleted connection's chats.
pub async fn delete_connection_sessions(ai: &Ai, connection_id: &str) -> Result<(), String> {
    let store = ai.sessions.store();
    for s in store
        .list_sessions(connection_id)
        .await
        .map_err(|e| e.to_string())?
    {
        store
            .delete_session(&s.id)
            .await
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The chat's messages in the shape the chat UI reads.
pub async fn messages(ai: &Ai, session_id: &str) -> Result<Vec<LlmMessageWithContents>, String> {
    let transcript = ai
        .sessions
        .store()
        .transcript(&session_id.into())
        .await
        .map_err(|e| e.to_string())?;
    Ok(ui_messages(transcript))
}

fn ui_messages(transcript: Vec<Message>) -> Vec<LlmMessageWithContents> {
    transcript
        .into_iter()
        .enumerate()
        .filter_map(|(i, m)| ui_message(i as i64, m))
        .collect()
}

/// Blocks the UI shows: the prompt as typed (not the context sent with it), thinking,
/// tool calls and their results. Messages with none are skipped.
fn ui_message(idx: i64, m: Message) -> Option<LlmMessageWithContents> {
    let contents: Vec<LlmMessageContent> = m
        .content
        .iter()
        .filter_map(|c| {
            let (kind, content) = match c.r#type.as_str() {
                saddler::message::BLOCK_TEXT => {
                    let p = c.as_text()?;
                    let text = if p.display_text.is_empty() {
                        p.text
                    } else {
                        p.display_text
                    };
                    ("text", json!({ "text": text }))
                }
                saddler::message::BLOCK_THINKING => {
                    let p = c.as_thinking()?;
                    (
                        "thinking",
                        json!({ "thinking": p.thinking, "signature": p.signature }),
                    )
                }
                saddler::message::BLOCK_TOOL_USE => {
                    let p = c.as_tool_use()?;
                    let input: Value = serde_json::from_str(&p.input).unwrap_or(json!({}));
                    (
                        "tool_use",
                        json!({ "id": p.id, "name": tool_name(&p.name), "input": input }),
                    )
                }
                saddler::message::BLOCK_TOOL_RESULT => {
                    let p = c.as_tool_result()?;
                    (
                        "tool_result",
                        json!({ "toolUseId": p.tool_use_id, "content": p.result, "isError": p.is_error }),
                    )
                }
                _ => return None,
            };
            Some((kind, content, c.id.clone()))
        })
        .enumerate()
        .map(|(i, (kind, content, uid))| LlmMessageContent {
            uid,
            message_uid: m.id.to_string(),
            idx: i as i64,
            content_type: kind.into(),
            content: content.to_string(),
        })
        .collect();
    if contents.is_empty() {
        return None;
    }
    let usage = if m.total.context_used() + m.total.output_tokens > 0 {
        &m.total
    } else {
        &m.usage
    };
    Some(LlmMessageWithContents {
        uid: m.id.to_string(),
        idx,
        role: m.role.as_str().into(),
        model_id: if m.model.is_empty() {
            String::new()
        } else {
            format!("{}/{}", m.provider, m.model)
        },
        input_tokens: usage.input_tokens,
        output_tokens: usage.output_tokens,
        contents,
        created_at: chrono::DateTime::from_timestamp_millis(m.created_at)
            .unwrap_or_default()
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        duration_ms: (m.duration_ms > 0).then_some(m.duration_ms),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use saddler::session::Sessions;
    use saddler::store::sqlite::SqliteStore;
    use saddler::store::SessionStore;
    use saddler::testing::ScriptedProvider;
    use saddler::{ErrorKind, Provider, ToolResultEvent, ToolStep, TurnResult};

    pub(crate) async fn ui_rows(store: &SqliteStore, id: &str) -> Vec<LlmMessageWithContents> {
        ui_messages(store.transcript(&id.into()).await.unwrap())
    }

    async fn store() -> Arc<SqliteStore> {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        let store = SqliteStore::open(Arc::new(Mutex::new(conn)), crate::ai::STORE_PREFIX);
        Arc::new(store.await.unwrap())
    }

    fn ui() -> (Channel<AiStreamEvent>, Arc<Mutex<Vec<Value>>>) {
        let got: Arc<Mutex<Vec<Value>>> = Arc::default();
        let sink = got.clone();
        let ch = Channel::new(move |body| {
            if let tauri::ipc::InvokeResponseBody::Json(j) = body {
                sink.lock().unwrap().push(serde_json::from_str(&j).unwrap());
            }
            Ok(())
        });
        (ch, got)
    }

    fn text(t: &str) -> AgentEvent {
        AgentEvent::Text {
            text: t.into(),
            uuid: String::new(),
            parent: String::new(),
        }
    }

    fn delta(t: &str) -> AgentEvent {
        AgentEvent::TextDelta {
            text: t.into(),
            parent: String::new(),
        }
    }

    fn agent(handle: &str) -> ScriptedProvider {
        ScriptedProvider::from_events(vec![
            AgentEvent::ThinkingDelta {
                text: "hmm".into(),
                parent: String::new(),
            },
            delta("Check"),
            delta("ing."),
            text("Checking."),
            AgentEvent::Step(ToolStep {
                id: "t1".into(),
                name: "mcp__selekt__run_sql".into(),
                input: r#"{"sql":"select 1"}"#.into(),
                ..Default::default()
            }),
            AgentEvent::ToolResult(ToolResultEvent {
                id: "t1".into(),
                text: "1 row".into(),
                ..Default::default()
            }),
            text("There is 1 row."),
            AgentEvent::TurnEnd(TurnResult {
                session_id: handle.into(),
                subtype: "success".into(),
                text: "There is 1 row.".into(),
                duration_ms: 1200,
                ..Default::default()
            }),
        ])
    }

    fn turn(prompt: &str) -> TurnRequest {
        TurnRequest {
            prompt: with_context(prompt, Some("Selected schema: public")),
            display_text: prompt.into(),
            include_partials: true,
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn chat_turns_stream_record_and_resume() {
        let store = store().await;
        let sessions = Sessions::new(store.clone());
        let id: SessionId = "s".into();
        store
            .create_session(NewSession {
                id: id.clone(),
                scope: "c".into(),
                ..Default::default()
            })
            .await
            .unwrap();
        let (ch, got) = ui();
        let cancel = CancellationToken::new();
        let cx = TurnContext::new(cancel.clone(), ui_sink(ch, cancel));
        sessions
            .run_turn(&id, &agent("h1"), turn("count rows"), cx)
            .await
            .unwrap();
        assert_eq!(
            *got.lock().unwrap(),
            [
                json!({"event": "Thinking"}),
                json!({"event": "Delta", "data": {"content": "Check"}}),
                json!({"event": "Delta", "data": {"content": "ing."}}),
                json!({"event": "ToolCall", "data": {"name": "run_sql", "input": r#"{"sql":"select 1"}"#}}),
                json!({"event": "ToolResult", "data": {"name": "run_sql", "summary": "1 row"}}),
                json!({"event": "Delta", "data": {"content": "There is 1 row."}}),
            ]
        );

        let rows = ui_messages(store.transcript(&id).await.unwrap());
        let shape: Vec<(&str, Vec<&str>)> = rows
            .iter()
            .map(|m| {
                let kinds = m.contents.iter().map(|c| c.content_type.as_str()).collect();
                (m.role.as_str(), kinds)
            })
            .collect();
        assert_eq!(
            shape,
            [
                ("user", vec!["text"]),
                ("assistant", vec!["text", "tool_use"]),
                ("user", vec!["tool_result"]),
                ("assistant", vec!["text"]),
            ]
        );
        let block = |m: usize, c: usize| -> Value {
            serde_json::from_str(&rows[m].contents[c].content).unwrap()
        };
        assert_eq!(
            block(0, 0),
            json!({"text": "count rows"}),
            "the prompt as typed"
        );
        assert_eq!(block(1, 1)["name"], "run_sql");
        assert_eq!(block(1, 1)["input"], json!({"sql": "select 1"}));
        assert_eq!(block(2, 0)["toolUseId"], block(1, 1)["id"]);
        assert_eq!(block(2, 0)["content"], "1 row");
        assert_eq!(rows[3].duration_ms, Some(1200));

        let resumed: Arc<Mutex<String>> = Arc::default();
        let seen = resumed.clone();
        let next =
            agent("h1").on_run(move |req| *seen.lock().unwrap() = req.resume_session.clone());
        let cx = TurnContext::new(CancellationToken::new(), Arc::new(|_| {}));
        sessions
            .run_turn(&id, &next, turn("and now?"), cx)
            .await
            .unwrap();
        assert_eq!(*resumed.lock().unwrap(), "h1", "the second turn resumes");
        assert_eq!(store.transcript(&id).await.unwrap().len(), 8);

        let db = AppDb::open(std::path::Path::new(":memory:")).unwrap();
        let shared = SqliteStore::open(db.shared_conn(), crate::ai::STORE_PREFIX)
            .await
            .unwrap();
        let sessions = Sessions::new(Arc::new(shared.clone()));
        db.shared_conn()
            .lock()
            .unwrap()
            .execute_batch("INSERT INTO connection (uid, name) VALUES ('c', 'n')")
            .unwrap();
        sessions
            .store()
            .create_session(NewSession {
                id: id.clone(),
                scope: "c".into(),
                ..Default::default()
            })
            .await
            .unwrap();
        db.create_session("s", "c", Some("claude-code/opus"))
            .unwrap();
        let cx = TurnContext::new(CancellationToken::new(), Arc::new(|_| {}));
        sessions
            .run_turn(&id, &agent("h1"), turn("count rows"), cx)
            .await
            .unwrap();
        let first_reply = shared.transcript(&id).await.unwrap()[1].id.clone();
        let fork = sessions.fork(&id, &first_reply).await.unwrap();
        let row = db.insert_fork(&fork.id, "s").unwrap();
        assert_eq!(
            (row.message_count, row.model_id.as_deref()),
            (2, Some("claude-code/opus"))
        );
    }

    #[tokio::test]
    async fn a_closed_ui_cancels_the_turn() {
        let cancel = CancellationToken::new();
        let gone = Channel::new(|_| Err(tauri::Error::FailedToReceiveMessage));
        let cx = TurnContext::new(cancel.clone(), ui_sink(gone, cancel.clone()));
        let err = agent("h")
            .run_turn(TurnRequest::default(), cx)
            .await
            .unwrap_err();
        assert!(cancel.is_cancelled());
        assert_eq!(err.kind, ErrorKind::Canceled);
    }
}
