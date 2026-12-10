//! One-time copy of chats from Selekt's own tables (`chat_session_message`,
//! `llm_message`, `llm_message_content`) into saddler's store: one session per chat
//! under the same id, forks sharing their parent's messages. A marker setting makes
//! it run once; the old tables stay for a release. Safe to rerun after a crash: a
//! session already copied keeps its messages and gets the rest.

use std::collections::{HashMap, HashSet};

use saddler::store::{Completion, NewMessage, NewSession, SessionStore};
use saddler::{ContentBlock, Role, StreamStatus, TokenUsage};
use serde_json::Value;

use crate::app_db::{AppDb, LegacyChat, LegacyMessage};

const MARKER: &str = "saddler_chats_migrated";

/// Copies legacy chats into `ai`'s store, keeping each provider session its provider
/// can still resume. A resume that misses anyway sends the transcript instead.
pub async fn migrate_chats(app_db: &AppDb, ai: &super::Ai) -> Result<(), String> {
    let keep = |provider: &str, handle: &str| {
        ai.agent(provider)
            .is_some_and(|p| p.resume_handle_fits(handle))
    };
    migrate(app_db, &**ai.sessions.store(), keep).await
}

/// Copies every legacy chat into `store`. `keep_handle(provider, handle)` says whether
/// a stored provider session can still be resumed; otherwise the next turn sends the
/// transcript.
pub async fn migrate(
    app_db: &AppDb,
    store: &dyn SessionStore,
    keep_handle: impl Fn(&str, &str) -> bool,
) -> Result<(), String> {
    let err = |e: &dyn std::fmt::Display| e.to_string();
    if app_db.get_setting(MARKER).map_err(|e| err(&e))?.is_some() {
        return Ok(());
    }
    let chats = app_db.legacy_chats().map_err(|e| err(&e))?;
    let ids: HashSet<&str> = chats.iter().map(|c| c.id.as_str()).collect();
    let mut done: HashSet<&str> = HashSet::new();
    let mut pending: Vec<&LegacyChat> = chats.iter().collect();
    // Parents first, so forks can share their messages.
    while !pending.is_empty() {
        let (ready, waiting): (Vec<_>, Vec<_>) = pending.into_iter().partition(|c| {
            c.parent_id
                .as_deref()
                .is_none_or(|p| !ids.contains(p) || done.contains(p))
        });
        let (ready, waiting) = if ready.is_empty() {
            (waiting, Vec::new())
        } else {
            (ready, waiting)
        };
        for chat in ready {
            copy(store, chat, &keep_handle).await?;
            done.insert(&chat.id);
        }
        pending = waiting;
    }
    log::info!("[AI] Copied {} chats into saddler's store", done.len());
    app_db.set_setting(MARKER, "1").map_err(|e| err(&e))
}

/// `claude-cli/sonnet` → (`claude-code`, `sonnet`).
fn split_model(model_id: &str) -> (String, String) {
    let (provider, model) = model_id.split_once('/').unwrap_or((model_id, ""));
    let provider = if provider == "claude-cli" {
        "claude-code"
    } else {
        provider
    };
    (provider.into(), model.into())
}

async fn copy(
    store: &dyn SessionStore,
    chat: &LegacyChat,
    keep_handle: &impl Fn(&str, &str) -> bool,
) -> Result<(), String> {
    let err = |e: saddler::store::StoreError| format!("chat {}: {e}", chat.id);
    let id = chat.id.as_str().into();
    let handle = chat.provider_session_ref.as_deref().and_then(|r| {
        // ACP handles keep the `<agent>:` prefix; Claude Code and Codex ones don't.
        let (p, h) = r.split_once(':')?;
        let p = split_model(p).0;
        [r, h]
            .into_iter()
            .find(|h| keep_handle(&p, h))
            .map(|h| (p, h))
    });
    let provider = match &handle {
        Some((p, _)) => p.clone(),
        None => split_model(chat.model_id.as_deref().unwrap_or_default()).0,
    };
    if store.get_session(&id).await.map_err(err)?.is_none() {
        let new = NewSession {
            id: id.clone(),
            scope: chat.connection_id.clone(),
            provider,
            ..Default::default()
        };
        let fork_point = match (&chat.parent_id, &chat.fork_message_uid) {
            (Some(parent), Some(at)) => {
                let parent = store.transcript(&parent.as_str().into()).await.ok();
                parent
                    .filter(|t| t.iter().any(|m| m.id.as_str() == at))
                    .map(|_| (chat.parent_id.clone().unwrap_or_default(), at.clone()))
            }
            _ => None,
        };
        match fork_point {
            Some((parent, at)) => {
                store
                    .fork(&parent.as_str().into(), &at.as_str().into(), new)
                    .await
            }
            None => store.create_session(new).await,
        }
        .map_err(err)?;
        if let Some((_, h)) = handle {
            store.set_provider_ref(&id, Some(h)).await.map_err(err)?;
        }
    }
    let have = store.transcript(&id).await.map_err(err)?.len();
    let mut tool_ids = HashMap::new();
    for (i, m) in chat.messages.iter().enumerate() {
        let new = message(m, &mut tool_ids);
        if i < have {
            continue;
        }
        let row = match store.append_message(&id, new.clone()).await {
            Ok(row) => row,
            // Shared with a chat copied earlier (a fork whose parent was deleted).
            Err(_) => store
                .append_message(&id, fresh_ids(new))
                .await
                .map_err(err)?,
        };
        let usage = TokenUsage {
            input_tokens: m.input_tokens,
            output_tokens: m.output_tokens,
            cache_creation_tokens: m.cache_creation_input_tokens,
            cache_read_tokens: m.cache_read_input_tokens,
            context_window: 0,
        };
        store
            .complete_message(
                &row.id,
                Completion {
                    status: StreamStatus::Complete,
                    total: usage.clone(),
                    usage,
                    duration_ms: m.duration_ms.unwrap_or_default(),
                },
            )
            .await
            .map_err(err)?;
    }
    Ok(())
}

fn fresh_ids(mut m: NewMessage) -> NewMessage {
    m.id = Default::default();
    for b in &mut m.content {
        b.id.clear();
    }
    m
}

/// One legacy message as saddler blocks. The prompt's `context` block is dropped: like
/// new turns' context, replays never resend it. `tool_ids` maps provider
/// tool-use ids to the internal ids their results point at.
fn message(m: &LegacyMessage, tool_ids: &mut HashMap<String, String>) -> NewMessage {
    let (provider, model) = split_model(&m.model_id);
    let field = |c: &str, k: &str| -> String {
        let v: Value = serde_json::from_str(c).unwrap_or_default();
        match &v[k] {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            other => other.to_string(),
        }
    };
    let content = m
        .contents
        .iter()
        .filter(|(_, t, _)| t != "context")
        .map(|(uid, kind, c)| {
            let mut block = match kind.as_str() {
                "text" => ContentBlock::text(&field(c, "text")),
                "thinking" => {
                    ContentBlock::thinking(&field(c, "thinking"), &field(c, "signature"), 0)
                }
                "tool_use" => {
                    let provider_id = field(c, "id");
                    let internal = format!("tu-{uid}");
                    tool_ids.insert(provider_id.clone(), internal.clone());
                    let name = field(c, "name");
                    let name = if name.starts_with("mcp__") {
                        name
                    } else {
                        format!("mcp__{}__{name}", super::tools::SERVER)
                    };
                    let input =
                        serde_json::from_str::<Value>(c).unwrap_or_default()["input"].to_string();
                    ContentBlock::tool_use(&internal, &provider_id, &name, &input)
                }
                "tool_result" => {
                    let provider_id = field(c, "toolUseId");
                    let internal = tool_ids.get(&provider_id).cloned().unwrap_or(provider_id);
                    let is_error =
                        serde_json::from_str::<Value>(c).unwrap_or_default()["isError"] == true;
                    ContentBlock::tool_result(&internal, &field(c, "content"), is_error)
                }
                other => ContentBlock::raw(other, c),
            };
            block.id = uid.clone();
            block
        })
        .collect();
    let role = Role::parse(&m.role).unwrap_or_default();
    NewMessage {
        id: m.uid.as_str().into(),
        role,
        model: if role == Role::Assistant {
            model
        } else {
            String::new()
        },
        provider,
        stream_status: StreamStatus::Complete,
        created_at: chrono::DateTime::parse_from_rfc3339(&m.created_at)
            .map(|d| d.timestamp_millis())
            .unwrap_or_default(),
        content,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use saddler::store::sqlite::SqliteStore;
    use saddler::SessionId;

    const FIXTURE: &str = r#"
        INSERT INTO connection (uid, name) VALUES ('c', 'n');
        INSERT INTO chat_session (uid, connection_uid, model_id, provider_session_ref, created_at) VALUES
            ('p', 'c', 'claude-cli/sonnet', 'claude-cli:abc', '2026-11-01T00:00:00Z'),
            ('t', 'c', 'codex/gpt-5.5', 'codex:thread-1', '2026-11-02T00:00:00Z'),
            ('g', 'c', 'opencode/big', 'opencode:ses_abc', '2026-11-03T00:00:00Z'),
            ('o1', 'c', 'openai/gpt-4o', NULL, '2026-11-04T00:00:00Z'),
            ('o2', 'c', 'openai/gpt-4o', NULL, '2026-11-05T00:00:00Z');
        INSERT INTO llm_message (uid, origin_session_uid, role, model_id, input_tokens, output_tokens, cache_read_input_tokens, duration_ms, created_at) VALUES
            ('p0', 'p', 'user', 'claude-cli/sonnet', 0, 0, 0, NULL, '2026-11-01T00:00:01Z'),
            ('p1', 'p', 'assistant', 'claude-cli/sonnet', 12, 34, 56, 789, '2026-11-01T00:00:02Z'),
            ('t0', 't', 'user', 'codex/gpt-5.5', 0, 0, 0, NULL, '2026-11-02T00:00:01Z'),
            ('t1', 't', 'assistant', 'codex/gpt-5.5', 0, 0, 0, NULL, '2026-11-02T00:00:02Z'),
            ('t2', 't', 'user', 'codex/gpt-5.5', 0, 0, 0, NULL, '2026-11-02T00:00:03Z'),
            ('t3', 't', 'assistant', 'codex/gpt-5.5', 5, 6, 0, 1500, '2026-11-02T00:00:04Z'),
            ('x0', NULL, 'user', 'openai/gpt-4o', 0, 0, 0, NULL, '2026-11-04T00:00:01Z');
        INSERT INTO chat_session (uid, connection_uid, model_id, parent_session_uid, fork_message_uid, created_at) VALUES
            ('a-fork', 'c', 'codex/gpt-5.5', 't', 't3', '2026-10-01T00:00:00Z');
        INSERT INTO llm_message (uid, origin_session_uid, role, model_id, created_at) VALUES
            ('f4', 'a-fork', 'user', 'codex/gpt-5.5', '2026-11-03T00:00:01Z');
        INSERT INTO chat_session_message (session_uid, message_uid, idx) VALUES
            ('p', 'p0', 0), ('p', 'p1', 1),
            ('t', 't0', 0), ('t', 't1', 1), ('t', 't2', 2), ('t', 't3', 3),
            ('a-fork', 't0', 0), ('a-fork', 't1', 1), ('a-fork', 't2', 2), ('a-fork', 't3', 3), ('a-fork', 'f4', 4),
            ('o1', 'x0', 0), ('o2', 'x0', 0);
        INSERT INTO llm_message_content (uid, message_uid, idx, type, content) VALUES
            ('p0a', 'p0', 0, 'text', '{"text":"hi"}'),
            ('p0b', 'p0', 1, 'context', '{"text":"Selected schema: public"}'),
            ('p1a', 'p1', 0, 'thinking', '{"thinking":"plan","signature":"sig"}'),
            ('p1b', 'p1', 1, 'text', '{"text":"Hello."}'),
            ('t0a', 't0', 0, 'text', '{"text":"count users"}'),
            ('t1a', 't1', 0, 'text', '{"text":"Checking."}'),
            ('t1b', 't1', 1, 'tool_use', '{"id":"call_1","name":"run_sql","input":{"sql":"select count(*) from users"}}'),
            ('t2a', 't2', 0, 'tool_result', '{"toolUseId":"call_1","name":"run_sql","content":"42","isError":false}'),
            ('t3a', 't3', 0, 'text', '{"text":"There are 42 users."}'),
            ('t3b', 't3', 1, 'redacted_thinking', '{"data":"opaque"}'),
            ('f4a', 'f4', 0, 'text', '{"text":"and admins?"}'),
            ('x0a', 'x0', 0, 'text', '{"text":"orphan"}');
    "#;

    async fn fixture() -> (AppDb, SqliteStore) {
        let db = AppDb::open(std::path::Path::new(":memory:")).unwrap();
        db.shared_conn()
            .lock()
            .unwrap()
            .execute_batch(FIXTURE)
            .unwrap();
        let store = SqliteStore::open(db.shared_conn(), crate::ai::STORE_PREFIX)
            .await
            .unwrap();
        (db, store)
    }

    fn keep(provider: &str, handle: &str) -> bool {
        match provider {
            "opencode" => handle.starts_with("opencode:"),
            _ => !handle.contains(':') && handle != "thread-1",
        }
    }

    async fn texts(store: &SqliteStore, id: &str) -> Vec<(String, Vec<String>)> {
        let t = store.transcript(&SessionId::from(id)).await.unwrap();
        t.iter()
            .map(|m| {
                let blocks = m
                    .content
                    .iter()
                    .map(|b| format!("{}:{}", b.r#type, b.content_json))
                    .collect();
                (format!("{}/{}", m.role.as_str(), m.id), blocks)
            })
            .collect()
    }

    #[tokio::test]
    async fn chats_from_before_the_provider_session_column_copy_too() {
        let (db, store) = fixture().await;
        db.shared_conn()
            .lock()
            .unwrap()
            .execute_batch("ALTER TABLE chat_session DROP COLUMN provider_session_ref")
            .unwrap();
        migrate(&db, &store, keep).await.unwrap();
        let p = store.get_session(&"p".into()).await.unwrap().unwrap();
        assert_eq!(p.provider_ref, None);
        assert_eq!(store.transcript(&"p".into()).await.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn legacy_chats_copy_into_saddler_once() {
        let (db, store) = fixture().await;
        migrate(&db, &store, keep).await.unwrap();

        let p = store.get_session(&"p".into()).await.unwrap().unwrap();
        assert_eq!(
            (p.scope.as_str(), p.provider.as_str()),
            ("c", "claude-code")
        );
        assert_eq!(
            p.provider_ref.as_deref(),
            Some("abc"),
            "a Claude session that fits resumes"
        );
        let t = store.transcript(&"p".into()).await.unwrap();
        assert_eq!(t[0].content.len(), 1, "the old context block is dropped");
        assert_eq!(t[0].content[0].as_text().unwrap().text, "hi");
        assert_eq!(
            (t[1].provider.as_str(), t[1].model.as_str()),
            ("claude-code", "sonnet")
        );
        assert_eq!(t[1].content[0].as_thinking().unwrap().signature, "sig");
        assert_eq!(
            (
                t[1].usage.input_tokens,
                t[1].usage.output_tokens,
                t[1].usage.cache_read_tokens
            ),
            (12, 34, 56)
        );
        assert_eq!(
            (t[1].duration_ms, t[1].created_at),
            (789, 1_793_491_202_000)
        );
        assert_eq!(t[1].stream_status, StreamStatus::Complete);

        let t_session = store.get_session(&"t".into()).await.unwrap().unwrap();
        assert_eq!(
            t_session.provider_ref, None,
            "a handle that no longer fits is dropped"
        );
        let g = store.get_session(&"g".into()).await.unwrap().unwrap();
        assert_eq!(
            g.provider_ref.as_deref(),
            Some("opencode:ses_abc"),
            "an ACP handle keeps its agent prefix"
        );
        let tool = store.transcript(&"t".into()).await.unwrap();
        let call = tool[1].content[1].as_tool_use().unwrap();
        assert_eq!(
            (call.name.as_str(), call.provider_tool_use_id.as_str()),
            ("mcp__selekt__run_sql", "call_1")
        );
        assert_eq!(
            serde_json::from_str::<Value>(&call.input).unwrap()["sql"],
            "select count(*) from users"
        );
        let result = tool[2].content[0].as_tool_result().unwrap();
        assert_eq!(
            (result.tool_use_id, result.result.as_str()),
            (call.id, "42")
        );
        assert_eq!(
            tool[3].content[1].r#type, "redacted_thinking",
            "unknown blocks round-trip"
        );

        let fork = store.get_session(&"a-fork".into()).await.unwrap().unwrap();
        assert_eq!(fork.parent_session_id.as_deref(), Some("t"));
        assert_eq!(fork.fork_message_id.as_deref(), Some("t3"));
        let ids: Vec<String> = store
            .transcript(&"a-fork".into())
            .await
            .unwrap()
            .iter()
            .map(|m| m.id.to_string())
            .collect();
        assert_eq!(
            ids,
            ["t0", "t1", "t2", "t3", "f4"],
            "forks share the parent's messages"
        );

        let (o1, o2) = (texts(&store, "o1").await, texts(&store, "o2").await);
        assert_eq!(o1[0].1, o2[0].1, "chats that shared a message each get it");
        assert_ne!(o1[0].0, o2[0].0);

        let ui = crate::ai::chat::tests::ui_rows(&store, "t").await;
        let tool_use: Value = serde_json::from_str(&ui[1].contents[1].content).unwrap();
        let tool_result: Value = serde_json::from_str(&ui[2].contents[0].content).unwrap();
        assert_eq!(
            (tool_use["name"].as_str(), tool_use["input"]["sql"].as_str()),
            (Some("run_sql"), Some("select count(*) from users"))
        );
        assert_eq!(tool_result["toolUseId"], tool_use["id"]);
        assert_eq!(ui[0].model_id, "", "user rows carry no model");
        assert_eq!(ui[3].model_id, "codex/gpt-5.5");

        let before = texts(&store, "a-fork").await;
        migrate(&db, &store, keep).await.unwrap();
        db.shared_conn()
            .lock()
            .unwrap()
            .execute_batch(&format!("DELETE FROM app_setting WHERE key = '{MARKER}'"))
            .unwrap();
        migrate(&db, &store, keep).await.unwrap();
        assert_eq!(texts(&store, "a-fork").await, before, "reruns add nothing");
        assert_eq!(texts(&store, "o2").await.len(), 1);
    }
}

/// Copies chats in a real database and compares each transcript with the legacy one:
/// `SELEKT_MIGRATE_DB=<copy of selekt.db> cargo test migrate_a_real_database -- --ignored --nocapture`
#[cfg(test)]
#[tokio::test]
#[ignore]
async fn migrate_a_real_database() {
    let path = std::env::var("SELEKT_MIGRATE_DB").expect("SELEKT_MIGRATE_DB");
    let db = AppDb::open(std::path::Path::new(&path)).unwrap();
    let store = saddler::store::sqlite::SqliteStore::open(db.shared_conn(), super::STORE_PREFIX)
        .await
        .unwrap();
    let chats = db.legacy_chats().unwrap();
    migrate(&db, &store, |_, _| true).await.unwrap();
    let (mut messages, mut blocks) = (0, 0);
    for chat in &chats {
        let t = store.transcript(&chat.id.as_str().into()).await.unwrap();
        // Chats started after the upgrade already have newer messages.
        assert!(t.len() >= chat.messages.len(), "chat {}", chat.id);
        for (old, new) in chat.messages.iter().zip(&t) {
            let kept = old
                .contents
                .iter()
                .filter(|(_, k, _)| k != "context")
                .count();
            assert_eq!(new.content.len(), kept, "message {}", old.uid);
            blocks += kept;
        }
        messages += t.len();
    }
    println!(
        "{} chats, {messages} messages, {blocks} blocks copied",
        chats.len()
    );
}
