use include_dir::{include_dir, Dir};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;

static MIGRATIONS_DIR: Dir = include_dir!("$CARGO_MANIFEST_DIR/migrations");

/// Applies pending migrations numbered up to `through`, in version order.
/// Foreign keys are off while migrating so table rebuilds don't cascade; each migration
/// must leave no violations behind (checked before commit).
fn run_migrations(conn: &mut Connection, through: u32) -> Result<(), rusqlite::Error> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS __migrations (
            version TEXT PRIMARY KEY,
            applied_at TEXT NOT NULL DEFAULT (datetime('now'))
        );
        PRAGMA foreign_keys=OFF;",
    )?;

    let number = |stem: &str| -> u32 {
        stem.strip_prefix('V')
            .and_then(|s| s.split("__").next())
            .and_then(|n| n.parse().ok())
            .unwrap_or_else(|| panic!("migration {stem} must be named V<number>__<name>.sql"))
    };
    let mut files: Vec<_> = MIGRATIONS_DIR
        .files()
        .filter(|f| f.path().extension().is_some_and(|ext| ext == "sql"))
        .map(|f| {
            (
                f.path()
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or_default(),
                f,
            )
        })
        .filter(|(stem, _)| number(stem) <= through)
        .collect();
    files.sort_by_key(|(stem, _)| number(stem));

    for (version, file) in files {
        let sql = file.contents_utf8().unwrap_or("");

        let already_applied: bool = conn.query_row(
            "SELECT COUNT(*) > 0 FROM __migrations WHERE version = ?1",
            params![version],
            |row| row.get(0),
        )?;
        if !already_applied {
            log::info!("[DB] Applying migration: {}", version);
            let tx = conn.transaction()?;
            tx.execute_batch(sql)?;
            let violations: i64 =
                tx.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |row| {
                    row.get(0)
                })?;
            if violations > 0 {
                return Err(rusqlite::Error::SqliteFailure(
                    rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY),
                    Some(format!(
                        "migration {version} left {violations} foreign key violations"
                    )),
                ));
            }
            tx.execute(
                "INSERT INTO __migrations (version) VALUES (?1)",
                params![version],
            )?;
            tx.commit()?;
        }
    }
    conn.execute_batch("PRAGMA foreign_keys=ON;")
}

// ── Chat Session ────────────────────────────────────────────────────────

fn session_by_id(conn: &Connection, id: &str) -> Result<ChatSession, rusqlite::Error> {
    conn.query_row(
        "SELECT uid, connection_uid, title, created_at, updated_at, is_archived,
                (SELECT COUNT(*) FROM chat_session_message WHERE session_uid = s.uid), model_id
         FROM chat_session s WHERE uid = ?1",
        params![id],
        |row| {
            Ok(ChatSession {
                id: row.get(0)?,
                connection_id: row.get(1)?,
                title: row.get(2)?,
                created_at: row.get(3)?,
                updated_at: row.get(4)?,
                is_archived: row.get::<_, i64>(5)? != 0,
                message_count: row.get(6)?,
                model_id: row.get(7)?,
            })
        },
    )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatSession {
    pub id: String,
    pub connection_id: String,
    pub title: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub is_archived: bool,
    pub message_count: i64,
    pub model_id: Option<String>,
}

// ── LLM Messages (houston-style normalized model) ───────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmMessage {
    pub uid: String,
    pub session_id: String,
    pub idx: i64,
    pub role: String,
    pub model_id: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cache_creation_input_tokens: i64,
    pub cache_read_input_tokens: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmMessageContent {
    pub uid: String,
    pub message_uid: String,
    pub idx: i64,
    pub content_type: String,
    pub content: String,
}

/// A message with its content blocks, used for loading thread history.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmMessageWithContents {
    pub uid: String,
    pub idx: i64,
    pub role: String,
    pub model_id: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub contents: Vec<LlmMessageContent>,
    pub created_at: String,
    pub duration_ms: Option<i64>,
}

// ── Other Models (unchanged) ────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryHistoryRow {
    pub id: String,
    pub connection_id: String,
    pub database: String,
    pub sql: String,
    pub execution_time_ms: i64,
    pub row_count: i64,
    pub is_error: bool,
    pub error_message: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedQueryRow {
    pub id: String,
    pub connection_id: String,
    pub name: String,
    pub sql: String,
    pub database: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredConnection {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: i64,
    pub database: String,
    pub username: String,
    pub ssl_mode: String,
    pub color: Option<String>,
    pub db_type: crate::db::DbKind,
    pub file_path: Option<String>,
    /// Stored without the password, which lives in the keychain under `ssh:<id>`.
    #[serde(default)]
    pub ssh_config: Option<crate::types::SshConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportSummary {
    pub id: String,
    pub connection_id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
}

/// `spec` is the agent-authored definition; `result` holds the last run's rows.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportRow {
    pub id: String,
    pub connection_id: String,
    pub title: String,
    pub spec: serde_json::Value,
    pub filter_values: serde_json::Value,
    pub result: serde_json::Value,
    pub created_at: String,
    pub updated_at: String,
}

// ── AppDb ───────────────────────────────────────────────────────────────

pub struct AppDb {
    conn: Mutex<Connection>,
}

impl AppDb {
    pub fn open(path: &Path) -> Result<Self, rusqlite::Error> {
        let mut conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA journal_mode=WAL;")?;
        run_migrations(&mut conn, u32::MAX)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    // ── Chat Sessions ───────────────────────────────────────────────────

    pub fn create_session(
        &self,
        id: &str,
        connection_id: &str,
        model_id: Option<&str>,
    ) -> Result<ChatSession, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO chat_session (uid, connection_uid, model_id) VALUES (?1, ?2, ?3)",
            params![id, connection_id, model_id],
        )?;
        session_by_id(&conn, id)
    }

    /// New session `id` sharing `parent_id`'s messages up to and including `fork_message_uid`.
    pub fn fork_session(
        &self,
        id: &str,
        parent_id: &str,
        fork_message_uid: &str,
    ) -> Result<ChatSession, rusqlite::Error> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let fork_idx: i64 = tx.query_row(
            "SELECT idx FROM chat_session_message WHERE session_uid = ?1 AND message_uid = ?2",
            params![parent_id, fork_message_uid],
            |row| row.get(0),
        )?;
        tx.execute(
            "INSERT INTO chat_session (uid, connection_uid, title, model_id, parent_session_uid, fork_message_uid)
             SELECT ?1, connection_uid, title, model_id, uid, ?3 FROM chat_session WHERE uid = ?2",
            params![id, parent_id, fork_message_uid],
        )?;
        tx.execute(
            "INSERT INTO chat_session_message (session_uid, message_uid, idx)
             SELECT ?1, message_uid, idx FROM chat_session_message WHERE session_uid = ?2 AND idx <= ?3",
            params![id, parent_id, fork_idx],
        )?;
        let session = session_by_id(&tx, id)?;
        tx.commit()?;
        Ok(session)
    }

    pub fn get_active_session(
        &self,
        connection_id: &str,
    ) -> Result<Option<ChatSession>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT s.uid, s.connection_uid, s.title, s.created_at, s.updated_at, s.is_archived,
                    (SELECT COUNT(*) FROM chat_session_message WHERE session_uid = s.uid) as msg_count, s.model_id
             FROM chat_session s
             WHERE s.connection_uid = ?1 AND s.is_archived = 0
             ORDER BY s.updated_at DESC LIMIT 1",
            params![connection_id],
            |row| {
                Ok(ChatSession {
                    id: row.get(0)?,
                    connection_id: row.get(1)?,
                    title: row.get(2)?,
                    created_at: row.get(3)?,
                    updated_at: row.get(4)?,
                    is_archived: row.get::<_, i64>(5)? != 0,
                    message_count: row.get(6)?,
                    model_id: row.get(7)?,
                })
            },
        )
        .optional()
    }

    pub fn list_sessions(&self, connection_id: &str) -> Result<Vec<ChatSession>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT s.uid, s.connection_uid,
                    COALESCE(NULLIF(s.title, ''), (
                        SELECT substr(json_extract(c.content, '$.text'), 1, 200)
                        FROM chat_session_message sm
                        JOIN llm_message m ON m.uid = sm.message_uid
                        JOIN llm_message_content c ON c.message_uid = m.uid
                        WHERE sm.session_uid = s.uid AND m.role = 'user' AND c.type = 'text'
                        ORDER BY sm.idx, c.idx LIMIT 1
                    )),
                    s.created_at, s.updated_at, s.is_archived,
                    (SELECT COUNT(*) FROM chat_session_message WHERE session_uid = s.uid) as msg_count, s.model_id
             FROM chat_session s
             WHERE s.connection_uid = ?1
             ORDER BY COALESCE((SELECT MAX(m.created_at) FROM chat_session_message sm JOIN llm_message m ON m.uid = sm.message_uid
                               WHERE sm.session_uid = s.uid), s.created_at) DESC",
        )?;
        let rows = stmt.query_map(params![connection_id], |row| {
            Ok(ChatSession {
                id: row.get(0)?,
                connection_id: row.get(1)?,
                title: row.get(2)?,
                created_at: row.get(3)?,
                updated_at: row.get(4)?,
                is_archived: row.get::<_, i64>(5)? != 0,
                message_count: row.get(6)?,
                model_id: row.get(7)?,
            })
        })?;
        rows.collect()
    }

    pub fn set_session_model(
        &self,
        session_id: &str,
        model_id: &str,
    ) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE chat_session SET model_id = ?2 WHERE uid = ?1",
            params![session_id, model_id],
        )?;
        Ok(())
    }

    pub fn provider_session_ref(
        &self,
        session_id: &str,
    ) -> Result<Option<String>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT provider_session_ref FROM chat_session WHERE uid = ?1",
            params![session_id],
            |row| row.get(0),
        )
        .optional()
        .map(Option::flatten)
    }

    pub fn set_provider_session_ref(
        &self,
        session_id: &str,
        r: Option<&str>,
    ) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE chat_session SET provider_session_ref = ?2 WHERE uid = ?1",
            params![session_id, r],
        )?;
        Ok(())
    }

    pub fn archive_session(&self, session_id: &str, archived: bool) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE chat_session SET is_archived = ?2 WHERE uid = ?1",
            params![session_id, archived],
        )?;
        Ok(())
    }

    pub fn update_session_title(
        &self,
        session_id: &str,
        title: &str,
    ) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE chat_session SET title = ?2 WHERE uid = ?1",
            params![session_id, title],
        )?;
        Ok(())
    }

    pub fn delete_session(&self, session_id: &str) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM chat_session WHERE uid = ?1",
            params![session_id],
        )?;
        Ok(())
    }

    // ── LLM Messages ────────────────────────────────────────────────────

    pub fn save_llm_message(
        &self,
        msg: &LlmMessage,
        contents: &[LlmMessageContent],
    ) -> Result<(), rusqlite::Error> {
        let mut conn = self.conn.lock().unwrap();
        let conn = conn.transaction()?;
        conn.execute(
            "INSERT INTO llm_message (uid, origin_session_uid, role, model_id, input_tokens, output_tokens, cache_creation_input_tokens, cache_read_input_tokens)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                msg.uid,
                msg.session_id,
                msg.role,
                msg.model_id,
                msg.input_tokens,
                msg.output_tokens,
                msg.cache_creation_input_tokens,
                msg.cache_read_input_tokens,
            ],
        )?;
        conn.execute(
            "INSERT INTO chat_session_message (session_uid, message_uid, idx) VALUES (?1, ?2, ?3)",
            params![msg.session_id, msg.uid, msg.idx],
        )?;
        for c in contents {
            conn.execute(
                "INSERT OR REPLACE INTO llm_message_content (uid, message_uid, idx, type, content)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![c.uid, c.message_uid, c.idx, c.content_type, c.content],
            )?;
        }
        conn.execute(
            "UPDATE chat_session SET updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE uid = ?1",
            params![msg.session_id],
        )?;
        conn.commit()
    }

    pub fn update_message_usage(
        &self,
        uid: &str,
        u: &crate::types::TokenUsage,
    ) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE llm_message SET input_tokens = ?2, output_tokens = ?3, cache_creation_input_tokens = ?4, cache_read_input_tokens = ?5 WHERE uid = ?1",
            params![uid, u.input, u.output, u.cache_creation, u.cache_read],
        )?;
        Ok(())
    }

    pub fn set_message_duration(&self, uid: &str, duration_ms: i64) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE llm_message SET duration_ms = ?2 WHERE uid = ?1",
            params![uid, duration_ms],
        )?;
        Ok(())
    }

    /// Load all messages for a session with their content blocks, ordered correctly.
    pub fn load_thread_messages(
        &self,
        session_id: &str,
    ) -> Result<Vec<LlmMessageWithContents>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut msg_stmt = conn.prepare(
            "SELECT m.uid, sm.idx, m.role, m.model_id, m.input_tokens, m.output_tokens, m.created_at, m.duration_ms
             FROM chat_session_message sm JOIN llm_message m ON m.uid = sm.message_uid
             WHERE sm.session_uid = ?1
             ORDER BY sm.idx",
        )?;
        let mut content_stmt = conn.prepare(
            "SELECT uid, message_uid, idx, type, content
             FROM llm_message_content
             WHERE message_uid = ?1
             ORDER BY idx",
        )?;

        let msg_rows = msg_stmt.query_map(params![session_id], |row| {
            Ok((
                row.get::<_, String>(0)?,      // uid
                row.get::<_, i64>(1)?,         // idx
                row.get::<_, String>(2)?,      // role
                row.get::<_, String>(3)?,      // model_id
                row.get::<_, i64>(4)?,         // input_tokens
                row.get::<_, i64>(5)?,         // output_tokens
                row.get::<_, String>(6)?,      // created_at
                row.get::<_, Option<i64>>(7)?, // duration_ms
            ))
        })?;

        let mut messages = Vec::new();
        for row in msg_rows {
            let (uid, idx, role, model_id, input_tokens, output_tokens, created_at, duration_ms) =
                row?;
            let content_rows = content_stmt.query_map(params![&uid], |crow| {
                Ok(LlmMessageContent {
                    uid: crow.get(0)?,
                    message_uid: crow.get(1)?,
                    idx: crow.get(2)?,
                    content_type: crow.get(3)?,
                    content: crow.get(4)?,
                })
            })?;
            let contents: Vec<LlmMessageContent> = content_rows.collect::<Result<Vec<_>, _>>()?;
            if !contents.is_empty() {
                messages.push(LlmMessageWithContents {
                    uid,
                    idx,
                    role,
                    model_id,
                    input_tokens,
                    output_tokens,
                    contents,
                    created_at,
                    duration_ms,
                });
            }
        }
        Ok(messages)
    }

    // ── Query History ───────────────────────────────────────────────────

    pub fn record_history(
        &self,
        id: &str,
        connection_id: &str,
        database: &str,
        sql: &str,
        execution_time_ms: i64,
        row_count: i64,
        is_error: bool,
        error_message: Option<&str>,
    ) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO query_history (uid, connection_uid, database, sql, execution_time_ms, row_count, is_error, error_message, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))",
            params![id, connection_id, database, sql, execution_time_ms, row_count, is_error, error_message],
        )?;
        Ok(())
    }

    pub fn list_history(
        &self,
        connection_id: &str,
        search: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<QueryHistoryRow>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let has_search = search.is_some_and(|s| !s.is_empty());
        if has_search {
            let s = search.unwrap();
            let mut stmt = conn.prepare(
                "SELECT uid, connection_uid, database, sql, execution_time_ms, row_count, is_error, error_message, created_at
                 FROM query_history
                 WHERE connection_uid = ?1 AND sql LIKE '%' || ?4 || '%'
                 ORDER BY created_at DESC LIMIT ?2 OFFSET ?3",
            )?;
            let rows = stmt.query_map(
                params![connection_id, limit, offset, s],
                Self::map_history_row,
            )?;
            rows.collect()
        } else {
            let mut stmt = conn.prepare(
                "SELECT uid, connection_uid, database, sql, execution_time_ms, row_count, is_error, error_message, created_at
                 FROM query_history
                 WHERE connection_uid = ?1
                 ORDER BY created_at DESC LIMIT ?2 OFFSET ?3",
            )?;
            let rows =
                stmt.query_map(params![connection_id, limit, offset], Self::map_history_row)?;
            rows.collect()
        }
    }

    fn map_history_row(row: &rusqlite::Row) -> Result<QueryHistoryRow, rusqlite::Error> {
        Ok(QueryHistoryRow {
            id: row.get(0)?,
            connection_id: row.get(1)?,
            database: row.get(2)?,
            sql: row.get(3)?,
            execution_time_ms: row.get(4)?,
            row_count: row.get(5)?,
            is_error: row.get::<_, i64>(6)? != 0,
            error_message: row.get(7)?,
            created_at: row.get(8)?,
        })
    }

    pub fn clear_history(&self, connection_id: &str) -> Result<i64, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let count = conn.execute(
            "DELETE FROM query_history WHERE connection_uid = ?1",
            params![connection_id],
        )?;
        Ok(count as i64)
    }

    pub fn delete_history_entry(&self, id: &str) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM query_history WHERE uid = ?1", params![id])?;
        Ok(())
    }

    // ── Saved Queries ───────────────────────────────────────────────────

    pub fn save_query(
        &self,
        id: &str,
        connection_id: &str,
        name: &str,
        sql: &str,
        database: Option<&str>,
    ) -> Result<SavedQueryRow, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO saved_query (uid, connection_uid, name, sql, database, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))",
            params![id, connection_id, name, sql, database],
        )?;
        conn.query_row(
            "SELECT uid, connection_uid, name, sql, database, created_at, updated_at
             FROM saved_query WHERE uid = ?1",
            params![id],
            Self::map_saved_row,
        )
    }

    pub fn list_saved_queries(
        &self,
        connection_id: &str,
    ) -> Result<Vec<SavedQueryRow>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT uid, connection_uid, name, sql, database, created_at, updated_at
             FROM saved_query
             WHERE connection_uid = ?1
             ORDER BY updated_at DESC",
        )?;
        let rows = stmt.query_map(params![connection_id], Self::map_saved_row)?;
        rows.collect()
    }

    fn map_saved_row(row: &rusqlite::Row) -> Result<SavedQueryRow, rusqlite::Error> {
        Ok(SavedQueryRow {
            id: row.get(0)?,
            connection_id: row.get(1)?,
            name: row.get(2)?,
            sql: row.get(3)?,
            database: row.get(4)?,
            created_at: row.get(5)?,
            updated_at: row.get(6)?,
        })
    }

    pub fn update_saved_query(
        &self,
        id: &str,
        name: &str,
        sql: &str,
    ) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE saved_query SET name = ?2, sql = ?3, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE uid = ?1",
            params![id, name, sql],
        )?;
        Ok(())
    }

    pub fn delete_saved_query(&self, id: &str) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM saved_query WHERE uid = ?1", params![id])?;
        Ok(())
    }

    // ── Reports ─────────────────────────────────────────────────────────

    pub fn save_report(
        &self,
        id: &str,
        connection_id: &str,
        title: &str,
        spec: &serde_json::Value,
        filter_values: &serde_json::Value,
        result: &serde_json::Value,
    ) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO report (uid, connection_uid, title, spec, filter_values, result)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(uid) DO UPDATE SET title = ?3, spec = ?4, filter_values = ?5, result = ?6,
               updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')",
            params![
                id,
                connection_id,
                title,
                spec.to_string(),
                filter_values.to_string(),
                result.to_string()
            ],
        )?;
        Ok(())
    }

    /// Compare-and-swap: writes only if spec and filter_values still match `prev`, so a slow
    /// re-run cannot overwrite a newer edit. Returns false when the report changed meanwhile.
    pub fn update_report_if_unchanged(
        &self,
        prev: &ReportRow,
        title: &str,
        spec: &serde_json::Value,
        filter_values: &serde_json::Value,
        result: &serde_json::Value,
    ) -> Result<bool, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let n = conn.execute(
            "UPDATE report SET title = ?2, spec = ?3, filter_values = ?4, result = ?5,
               updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
             WHERE uid = ?1 AND spec = ?6 AND filter_values = ?7",
            params![
                prev.id,
                title,
                spec.to_string(),
                filter_values.to_string(),
                result.to_string(),
                prev.spec.to_string(),
                prev.filter_values.to_string()
            ],
        )?;
        Ok(n == 1)
    }

    pub fn get_report(&self, id: &str) -> Result<Option<ReportRow>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT uid, connection_uid, title, spec, filter_values, result, created_at, updated_at
             FROM report WHERE uid = ?1",
            params![id],
            |row| {
                let json = |i: usize| -> Result<serde_json::Value, rusqlite::Error> {
                    let s: String = row.get(i)?;
                    Ok(serde_json::from_str(&s).unwrap_or(serde_json::Value::Null))
                };
                Ok(ReportRow {
                    id: row.get(0)?,
                    connection_id: row.get(1)?,
                    title: row.get(2)?,
                    spec: json(3)?,
                    filter_values: json(4)?,
                    result: json(5)?,
                    created_at: row.get(6)?,
                    updated_at: row.get(7)?,
                })
            },
        )
        .optional()
    }

    pub fn list_reports(&self, connection_id: &str) -> Result<Vec<ReportSummary>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT uid, connection_uid, title, created_at, updated_at FROM report
             WHERE connection_uid = ?1 ORDER BY updated_at DESC",
        )?;
        let rows = stmt.query_map(params![connection_id], |row| {
            Ok(ReportSummary {
                id: row.get(0)?,
                connection_id: row.get(1)?,
                title: row.get(2)?,
                created_at: row.get(3)?,
                updated_at: row.get(4)?,
            })
        })?;
        rows.collect()
    }

    pub fn delete_report(&self, id: &str) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM report WHERE uid = ?1", params![id])?;
        Ok(())
    }

    // ── Connections ─────────────────────────────────────────────────────

    pub fn list_connections(&self) -> Result<Vec<StoredConnection>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT uid, name, host, port, database, username, ssl_mode, color, db_type, file_path, ssh_config
             FROM connection ORDER BY name",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(StoredConnection {
                id: row.get(0)?,
                name: row.get(1)?,
                host: row.get(2)?,
                port: row.get(3)?,
                database: row.get(4)?,
                username: row.get(5)?,
                ssl_mode: row.get(6)?,
                color: row.get(7)?,
                db_type: row.get(8)?,
                file_path: row.get(9)?,
                ssh_config: row
                    .get::<_, Option<String>>(10)?
                    .and_then(|json| serde_json::from_str(&json).ok()),
            })
        })?;
        rows.collect()
    }

    pub fn save_connection(&self, c: &StoredConnection) -> Result<(), rusqlite::Error> {
        let ssh_json = c.ssh_config.as_ref().map(|s| {
            serde_json::to_string(&crate::types::SshConfig {
                password: None,
                ..s.clone()
            })
            .unwrap()
        });
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO connection (uid, name, host, port, database, username, ssl_mode, color, db_type, file_path, ssh_config, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
             ON CONFLICT(uid) DO UPDATE SET name = excluded.name, host = excluded.host, port = excluded.port,
                 database = excluded.database, username = excluded.username, ssl_mode = excluded.ssl_mode,
                 color = excluded.color, db_type = excluded.db_type, file_path = excluded.file_path,
                 ssh_config = excluded.ssh_config, updated_at = excluded.updated_at",
            params![c.id, c.name, c.host, c.port, c.database, c.username, c.ssl_mode, c.color, c.db_type, c.file_path, ssh_json],
        )?;
        Ok(())
    }

    /// Passwords left in the legacy `connections.password` column; errors once the column is gone.
    pub fn legacy_passwords(&self) -> Result<Vec<(String, String)>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt =
            conn.prepare("SELECT uid, password FROM connection WHERE password IS NOT NULL")?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect()
    }

    pub fn drop_password_column(&self) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch("ALTER TABLE connection DROP COLUMN password")
    }

    /// Connection uid → group name, for grouped connections only.
    pub fn connection_groups(
        &self,
    ) -> Result<std::collections::HashMap<String, String>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT c.uid, g.name FROM connection c JOIN connection_group g ON g.uid = c.group_uid",
        )?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect()
    }

    /// Moves a connection into the group named `group` (created on demand), or out of any group
    /// when empty. Groups left without connections are deleted.
    pub fn set_connection_group(
        &self,
        connection_id: &str,
        group: &str,
    ) -> Result<(), rusqlite::Error> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction()?;
        let group = group.trim();
        if !group.is_empty() {
            tx.execute(
                "INSERT INTO connection_group (uid, name) VALUES (?1, ?2) ON CONFLICT(name) DO NOTHING",
                params![uuid::Uuid::now_v7().to_string(), group],
            )?;
        }
        tx.execute(
            "UPDATE connection SET group_uid = (SELECT uid FROM connection_group WHERE name = ?2) WHERE uid = ?1",
            params![connection_id, group],
        )?;
        tx.execute(
            "DELETE FROM connection_group WHERE uid NOT IN (SELECT group_uid FROM connection WHERE group_uid IS NOT NULL)",
            [],
        )?;
        tx.commit()
    }

    pub fn delete_connection(&self, id: &str) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM connection WHERE uid = ?1", params![id])?;
        Ok(())
    }

    // ── App Settings ────────────────────────────────────────────────────

    pub fn get_setting(&self, key: &str) -> Result<Option<String>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT value FROM app_setting WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO app_setting (key, value) VALUES (?1, ?2)",
            params![key, value],
        )?;
        Ok(())
    }

    // ── Workspaces ──────────────────────────────────────────────────────

    pub fn get_workspace(
        &self,
        connection_id: &str,
        database: &str,
    ) -> Result<Option<String>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT state FROM workspace WHERE connection_uid = ?1 AND database = ?2",
            params![connection_id, database],
            |row| row.get(0),
        )
        .optional()
    }

    pub fn save_workspace(
        &self,
        connection_id: &str,
        database: &str,
        state: &str,
    ) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO workspace (connection_uid, database, state, updated_at)
             VALUES (?1, ?2, ?3, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))",
            params![connection_id, database, state],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_with_connection_c() -> AppDb {
        let db = AppDb::open(Path::new(":memory:")).unwrap();
        db.conn
            .lock()
            .unwrap()
            .execute_batch("INSERT INTO connection (uid, name) VALUES ('c', 'n')")
            .unwrap();
        db
    }

    #[test]
    fn password_and_workspace_lifecycle() {
        let db = AppDb::open(Path::new(":memory:")).unwrap();
        db.conn
            .lock()
            .unwrap()
            .execute_batch("INSERT INTO connection (uid, name, password) VALUES ('c1', 'n', 'pw')")
            .unwrap();
        assert_eq!(
            db.legacy_passwords().unwrap(),
            vec![("c1".into(), "pw".into())]
        );

        db.drop_password_column().unwrap();
        assert!(db.legacy_passwords().is_err());

        let c = StoredConnection {
            id: "c1".into(),
            name: "n2".into(),
            host: "h".into(),
            port: 5432,
            database: "d".into(),
            username: "u".into(),
            ssl_mode: "prefer".into(),
            color: None,
            db_type: crate::db::DbKind::Postgres,
            file_path: None,
            ssh_config: Some(crate::types::SshConfig {
                enabled: true,
                host: "bastion".into(),
                port: 22,
                user: "me".into(),
                auth_method: "password".into(),
                password: Some("secret".into()),
                key_path: None,
            }),
        };
        db.save_connection(&c).unwrap();
        let ssh = db.list_connections().unwrap().remove(0).ssh_config.unwrap();
        assert_eq!((ssh.host.as_str(), ssh.password), ("bastion", None));
        db.set_connection_group("c1", " Prod ").unwrap();
        db.save_connection(&c).unwrap();
        assert_eq!(
            db.connection_groups()
                .unwrap()
                .get("c1")
                .map(String::as_str),
            Some("Prod"),
            "edits keep the group"
        );
        db.set_connection_group("c1", "").unwrap();
        assert!(db.connection_groups().unwrap().is_empty());
        let groups: i64 = db
            .conn
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM connection_group", [], |r| r.get(0))
            .unwrap();
        assert_eq!(groups, 0, "empty groups are pruned");

        db.save_workspace("c1", "app", "{}").unwrap();
        db.save_workspace("c1", "other", "[]").unwrap();
        assert_eq!(
            db.get_workspace("c1", "app").unwrap().as_deref(),
            Some("{}")
        );
        assert_eq!(db.get_workspace("c1", "new").unwrap(), None);
        db.record_history("h", "c1", "", "x", 0, 0, false, None)
            .unwrap();
        db.save_query("q", "c1", "n", "x", None).unwrap();
        db.create_session("s", "c1", None).unwrap();
        msg(&db, "s", "m", 0, "user");
        assert!(
            db.record_history("h2", "missing", "", "x", 0, 0, false, None)
                .is_err(),
            "unknown connection rejected"
        );

        db.delete_connection("c1").unwrap();
        assert_eq!(db.get_workspace("c1", "app").unwrap(), None);
        let left: i64 = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT (SELECT COUNT(*) FROM query_history) + (SELECT COUNT(*) FROM saved_query)
                  + (SELECT COUNT(*) FROM chat_session) + (SELECT COUNT(*) FROM llm_message)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, 0, "deleting a connection cascades");
    }

    #[test]
    fn message_duration_roundtrip() {
        let db = open_with_connection_c();
        db.conn.lock().unwrap().execute_batch(
            "INSERT INTO chat_session (uid, connection_uid) VALUES ('s', 'c');
             INSERT INTO llm_message (uid, origin_session_uid, role) VALUES ('m', 's', 'assistant');
             INSERT INTO chat_session_message (session_uid, message_uid, idx) VALUES ('s', 'm', 0);
             INSERT INTO llm_message_content (uid, message_uid, type, content) VALUES ('mc', 'm', 'text', '{}');",
        ).unwrap();
        assert_eq!(db.load_thread_messages("s").unwrap()[0].duration_ms, None);
        db.set_message_duration("m", 45_000).unwrap();
        assert_eq!(
            db.load_thread_messages("s").unwrap()[0].duration_ms,
            Some(45_000)
        );
    }

    #[test]
    fn session_model_and_history_order() {
        let db = open_with_connection_c();
        assert_eq!(
            db.create_session("s", "c", Some("claude-cli/opus"))
                .unwrap()
                .model_id
                .as_deref(),
            Some("claude-cli/opus")
        );
        db.set_session_model("s", "opencode/anthropic/claude-sonnet-5-5")
            .unwrap();
        let s = db.list_sessions("c").unwrap().remove(0);
        assert_eq!(
            s.model_id.as_deref(),
            Some("opencode/anthropic/claude-sonnet-5-5")
        );

        db.create_session("newer", "c", None).unwrap();
        db.conn.lock().unwrap().execute_batch(
            "UPDATE chat_session SET created_at = '2026-01-01T00:00:00Z' WHERE uid = 's';
             INSERT INTO llm_message (uid, origin_session_uid, role, created_at) VALUES ('m', 's', 'user', '2026-12-31T00:00:00Z');
             INSERT INTO chat_session_message (session_uid, message_uid, idx) VALUES ('s', 'm', 0);",
        ).unwrap();
        let order: Vec<String> = db
            .list_sessions("c")
            .unwrap()
            .into_iter()
            .map(|s| s.id)
            .collect();
        assert_eq!(order, ["s", "newer"], "history sorts by latest message");
    }

    fn msg(db: &AppDb, session: &str, uid: &str, idx: i64, role: &str) {
        let m = LlmMessage {
            uid: uid.into(),
            session_id: session.into(),
            idx,
            role: role.into(),
            model_id: String::new(),
            input_tokens: 0,
            output_tokens: 0,
            cache_creation_input_tokens: 0,
            cache_read_input_tokens: 0,
            created_at: String::new(),
        };
        let c = LlmMessageContent {
            uid: format!("{uid}-c"),
            message_uid: uid.into(),
            idx: 0,
            content_type: "text".into(),
            content: format!(r#"{{"text":"{uid}"}}"#),
        };
        db.save_llm_message(&m, &[c]).unwrap();
    }

    #[test]
    fn fork_shares_messages_until_last_owner_is_deleted() {
        let db = open_with_connection_c();
        db.create_session("s", "c", Some("claude-cli/opus"))
            .unwrap();
        msg(&db, "s", "m0", 0, "user");
        msg(&db, "s", "m1", 1, "assistant");
        msg(&db, "s", "m2", 2, "user");

        assert!(db.fork_session("x", "s", "nope").is_err());
        db.set_provider_session_ref("s", Some("claude-cli:abc"))
            .unwrap();
        assert_eq!(
            db.provider_session_ref("s").unwrap().as_deref(),
            Some("claude-cli:abc")
        );
        let f = db.fork_session("f", "s", "m1").unwrap();
        assert_eq!(
            db.provider_session_ref("f").unwrap(),
            None,
            "a fork starts a fresh provider session"
        );
        assert_eq!(
            (f.message_count, f.model_id.as_deref()),
            (2, Some("claude-cli/opus"))
        );
        msg(&db, "f", "f2", 2, "user");
        let uids = |s: &str| {
            db.load_thread_messages(s)
                .unwrap()
                .into_iter()
                .map(|m| m.uid)
                .collect::<Vec<_>>()
        };
        assert_eq!(uids("f"), ["m0", "m1", "f2"]);
        assert_eq!(uids("s"), ["m0", "m1", "m2"]);
        assert_eq!(
            db.list_sessions("c")
                .unwrap()
                .iter()
                .find(|s| s.id == "f")
                .unwrap()
                .title
                .as_deref(),
            Some("m0")
        );

        let q = |sql: &str| -> Option<String> {
            db.conn
                .lock()
                .unwrap()
                .query_row(sql, [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(
            q("SELECT parent_session_uid FROM chat_session WHERE uid = 'f'").as_deref(),
            Some("s")
        );
        assert_eq!(
            q("SELECT origin_session_uid FROM llm_message WHERE uid = 'f2'").as_deref(),
            Some("f")
        );

        db.delete_session("s").unwrap();
        assert_eq!(uids("f"), ["m0", "m1", "f2"]);
        assert_eq!(
            q("SELECT parent_session_uid FROM chat_session WHERE uid = 'f'"),
            None
        );
        assert_eq!(
            q("SELECT origin_session_uid FROM llm_message WHERE uid = 'm0'"),
            None
        );
        assert_eq!(
            q("SELECT group_concat(uid) FROM (SELECT uid FROM llm_message ORDER BY uid)")
                .as_deref(),
            Some("f2,m0,m1")
        );

        db.delete_session("f").unwrap();
        assert_eq!(q("SELECT group_concat(uid) FROM llm_message"), None);
        assert_eq!(q("SELECT group_concat(uid) FROM llm_message_content"), None);
    }

    #[test]
    fn upgrade_v6_data_to_latest() {
        let mut conn = Connection::open_in_memory().unwrap();
        run_migrations(&mut conn, 6).unwrap();
        conn.execute_batch(
            "INSERT INTO connections (id, name, database) VALUES ('c', 'n', 'app');
             INSERT INTO connections (id, name) VALUES ('d', 'n'), ('e', 'n');
             INSERT INTO workspaces (connection_id, state) VALUES ('c', '{}');
             INSERT INTO app_settings (key, value) VALUES ('connection_groups', '{\"c\":\"Prod\",\"d\":\"Prod\",\"e\":\"\",\"gone\":\"Old\"}'), ('theme', 'dark');
             INSERT INTO query_history (id, connection_id, sql) VALUES ('h', 'c', 'x');
             INSERT INTO saved_queries (id, connection_id, name, sql) VALUES ('q', 'c', 'n', 'x');
             INSERT INTO chat_session (id, connection_id) VALUES ('s', 'c');
             INSERT INTO llm_message (uid, session_id, idx, role, duration_ms) VALUES ('a', 's', 1, 'assistant', 7), ('u', 's', 0, 'user', NULL);
             INSERT INTO llm_message_content (uid, message_uid, type, content) VALUES ('ac', 'a', 'text', '{}'), ('uc', 'u', 'text', '{}');
             INSERT INTO workspaces (connection_id, state) VALUES ('gone', '{}');
             INSERT INTO query_history (id, connection_id, sql) VALUES ('gh', 'gone', 'x');
             INSERT INTO saved_queries (id, connection_id, name, sql) VALUES ('gq', 'gone', 'n', 'x');
             INSERT INTO chat_session (id, connection_id) VALUES ('gs', 'gone');
             INSERT INTO llm_message (uid, session_id, idx, role) VALUES ('gm', 'gs', 0, 'user');
             INSERT INTO llm_message_content (uid, message_uid, type, content) VALUES ('gc', 'gm', 'text', '{}');",
        ).unwrap();
        run_migrations(&mut conn, u32::MAX).unwrap();
        let orphans: i64 = conn.query_row(
            "SELECT (SELECT COUNT(*) FROM workspace WHERE connection_uid = 'gone') + (SELECT COUNT(*) FROM query_history WHERE uid = 'gh')
                  + (SELECT COUNT(*) FROM saved_query WHERE uid = 'gq') + (SELECT COUNT(*) FROM chat_session WHERE uid = 'gs')
                  + (SELECT COUNT(*) FROM llm_message WHERE uid = 'gm') + (SELECT COUNT(*) FROM llm_message_content WHERE uid = 'gc')",
            [], |r| r.get(0),
        ).unwrap();
        assert_eq!(orphans, 0, "rows of deleted connections are dropped");

        let rows: Vec<(String, i64, Option<i64>, String, i64)> = conn
            .prepare(
                "SELECT m.uid, sm.idx, m.duration_ms, m.origin_session_uid,
                    (SELECT COUNT(*) FROM llm_message_content WHERE message_uid = m.uid)
             FROM chat_session_message sm JOIN llm_message m ON m.uid = sm.message_uid
             WHERE sm.session_uid = 's' ORDER BY sm.idx",
            )
            .unwrap()
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            rows,
            [
                ("u".into(), 0, None, "s".into(), 1),
                ("a".into(), 1, Some(7), "s".into(), 1)
            ]
        );

        let uids: String = conn.query_row(
            "SELECT (SELECT uid FROM connection) || (SELECT connection_uid FROM workspace)
                 || (SELECT uid || connection_uid FROM query_history) || (SELECT uid || connection_uid FROM saved_query)
                 || (SELECT uid || connection_uid FROM chat_session)",
            [], |r| r.get(0),
        ).unwrap();
        assert_eq!(uids, "cchcqcsc");
        let ws: String = conn
            .query_row(
                "SELECT database FROM workspace WHERE connection_uid = 'c'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(ws, "app", "existing tabs belong to the saved database");

        conn.execute_batch("UPDATE chat_session SET title = 't' WHERE uid = 's'; DELETE FROM chat_session WHERE uid = 's';").unwrap();
        let left: i64 = conn
            .query_row("SELECT COUNT(*) FROM llm_message", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0, "renamed FKs still cascade");

        let groups: String = conn.query_row(
            "SELECT group_concat(c.uid || ':' || COALESCE(g.name, '-') || ':' || COALESCE(substr(g.uid, 15, 1), ''), ',')
             FROM (SELECT * FROM connection ORDER BY uid) c LEFT JOIN connection_group g ON g.uid = c.group_uid",
            [], |r| r.get(0),
        ).unwrap();
        assert_eq!(groups, "c:Prod:7,d:Prod:7,e:-:");
        let rest: String = conn.query_row(
            "SELECT (SELECT COUNT(*) FROM connection_group) || group_concat(key) FROM app_setting", [], |r| r.get(0),
        ).unwrap();
        assert_eq!(rest, "1theme", "legacy setting removed, one group created");
    }

    #[test]
    fn legacy_reports_move_to_report() {
        let mut conn = Connection::open_in_memory().unwrap();
        run_migrations(&mut conn, 10).unwrap();
        conn.execute_batch(
            "INSERT INTO connection (uid, name) VALUES ('c', 'n');
             CREATE TABLE reports (id TEXT PRIMARY KEY, connection_id TEXT NOT NULL, title TEXT NOT NULL, spec TEXT NOT NULL,
                 filter_values TEXT NOT NULL DEFAULT '{}', result TEXT NOT NULL DEFAULT '{}',
                 created_at TEXT NOT NULL DEFAULT '', updated_at TEXT NOT NULL DEFAULT '');
             INSERT INTO reports (id, connection_id, title, spec) VALUES ('r', 'c', 't', '{}'), ('g', 'gone', 't', '{}');",
        ).unwrap();
        run_migrations(&mut conn, u32::MAX).unwrap();
        let kept: String = conn
            .query_row(
                "SELECT group_concat(uid || connection_uid) FROM report",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kept, "rc");
    }

    #[test]
    fn report_upsert_list_delete() {
        let db = AppDb::open(Path::new(":memory:")).unwrap();
        db.save_connection(&StoredConnection {
            id: "c1".into(),
            name: "n".into(),
            host: String::new(),
            port: 5432,
            database: String::new(),
            username: String::new(),
            ssl_mode: "prefer".into(),
            color: None,
            db_type: crate::db::DbKind::Postgres,
            file_path: None,
            ssh_config: None,
        })
        .unwrap();
        let spec = serde_json::json!({"blocks": []});
        db.save_report(
            "r1",
            "c1",
            "First",
            &spec,
            &serde_json::json!({}),
            &serde_json::json!({}),
        )
        .unwrap();
        db.save_report(
            "r1",
            "c1",
            "Renamed",
            &spec,
            &serde_json::json!({"d": "x"}),
            &serde_json::json!({}),
        )
        .unwrap();
        let list = db.list_reports("c1").unwrap();
        assert_eq!((list.len(), list[0].title.as_str()), (1, "Renamed"));
        assert_eq!(
            db.get_report("r1").unwrap().unwrap().filter_values["d"],
            "x"
        );

        let stale = db.get_report("r1").unwrap().unwrap();
        let edited = serde_json::json!({"blocks": [{"id": "abc234"}]});
        assert!(db
            .update_report_if_unchanged(
                &stale,
                "Edited",
                &edited,
                &stale.filter_values,
                &serde_json::json!({})
            )
            .unwrap());
        assert!(!db
            .update_report_if_unchanged(
                &stale,
                "Stale",
                &spec,
                &serde_json::json!({}),
                &serde_json::json!({})
            )
            .unwrap());
        assert_eq!(db.get_report("r1").unwrap().unwrap().spec, edited);
        db.delete_connection("c1").unwrap();
        assert!(db.get_report("r1").unwrap().is_none());
    }

    #[test]
    fn timestamps_are_iso_utc() {
        let mut conn = Connection::open_in_memory().unwrap();
        run_migrations(&mut conn, 2).unwrap();
        conn.execute_batch(
            "INSERT INTO query_history (id, connection_id, sql, created_at) VALUES ('old', 'c', 'x', '2026-12-01 10:00:00');",
        ).unwrap();
        run_migrations(&mut conn, 3).unwrap();
        conn.execute_batch(include_str!("../migrations/V3__iso_timestamps.sql"))
            .unwrap();
        let old: String = conn
            .query_row(
                "SELECT created_at FROM query_history WHERE id = 'old'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(old, "2026-12-01T10:00:00Z");

        let db = open_with_connection_c();
        db.record_history("new", "c", "", "x", 0, 0, false, None)
            .unwrap();
        let conn = db.conn.lock().unwrap();
        let new: String = conn
            .query_row(
                "SELECT created_at FROM query_history WHERE uid = 'new'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(new.contains('T') && new.ends_with('Z'), "{new}");
    }
}
