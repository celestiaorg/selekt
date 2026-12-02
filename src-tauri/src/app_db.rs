use include_dir::{include_dir, Dir};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;

static MIGRATIONS_DIR: Dir = include_dir!("$CARGO_MANIFEST_DIR/migrations");

fn run_migrations(conn: &mut Connection) -> Result<(), rusqlite::Error> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS __migrations (
            version TEXT PRIMARY KEY,
            applied_at TEXT NOT NULL DEFAULT (datetime('now'))
        )"
    )?;

    let mut files: Vec<_> = MIGRATIONS_DIR.files()
        .filter(|f| f.path().extension().map_or(false, |ext| ext == "sql"))
        .collect();
    files.sort_by_key(|f| f.path().to_path_buf());

    for file in files {
        let version = file.path().file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown");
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
            tx.execute(
                "INSERT INTO __migrations (version) VALUES (?1)",
                params![version],
            )?;
            tx.commit()?;
        }
    }
    Ok(())
}

// ── Chat Session ────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatSession {
    pub id: String,
    pub connection_id: String,
    pub title: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub is_archived: bool,
    pub message_count: i64,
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
    pub db_type: String,
    pub file_path: Option<String>,
    /// Stored without the password, which lives in the keychain under `ssh:<id>`.
    #[serde(default)]
    pub ssh_config: Option<crate::types::SshConfig>,
}

// ── AppDb ───────────────────────────────────────────────────────────────

pub struct AppDb {
    conn: Mutex<Connection>,
}

impl AppDb {
    pub fn open(path: &Path) -> Result<Self, rusqlite::Error> {
        let mut conn = Connection::open(path)?;
        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;")?;
        run_migrations(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    // ── Chat Sessions ───────────────────────────────────────────────────

    pub fn create_session(
        &self,
        id: &str,
        connection_id: &str,
    ) -> Result<ChatSession, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO chat_session (id, connection_id) VALUES (?1, ?2)",
            params![id, connection_id],
        )?;
        conn.query_row(
            "SELECT id, connection_id, title, created_at, updated_at, is_archived
             FROM chat_session WHERE id = ?1",
            params![id],
            |row| {
                Ok(ChatSession {
                    id: row.get(0)?,
                    connection_id: row.get(1)?,
                    title: row.get(2)?,
                    created_at: row.get(3)?,
                    updated_at: row.get(4)?,
                    is_archived: row.get::<_, i64>(5)? != 0,
                    message_count: 0,
                })
            },
        )
    }

    pub fn get_active_session(
        &self,
        connection_id: &str,
    ) -> Result<Option<ChatSession>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT s.id, s.connection_id, s.title, s.created_at, s.updated_at, s.is_archived,
                    (SELECT COUNT(*) FROM llm_message WHERE session_id = s.id) as msg_count
             FROM chat_session s
             WHERE s.connection_id = ?1 AND s.is_archived = 0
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
                })
            },
        )
        .optional()
    }

    pub fn list_sessions(
        &self,
        connection_id: &str,
    ) -> Result<Vec<ChatSession>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT s.id, s.connection_id,
                    COALESCE(NULLIF(s.title, ''), (
                        SELECT substr(json_extract(c.content, '$.text'), 1, 200)
                        FROM llm_message m JOIN llm_message_content c ON c.message_uid = m.uid
                        WHERE m.session_id = s.id AND m.role = 'user' AND c.type = 'text'
                        ORDER BY m.idx, c.idx LIMIT 1
                    )),
                    s.created_at, s.updated_at, s.is_archived,
                    (SELECT COUNT(*) FROM llm_message WHERE session_id = s.id) as msg_count
             FROM chat_session s
             WHERE s.connection_id = ?1
             ORDER BY s.updated_at DESC",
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
            })
        })?;
        rows.collect()
    }

    pub fn archive_session(&self, session_id: &str, archived: bool) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE chat_session SET is_archived = ?2 WHERE id = ?1",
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
            "UPDATE chat_session SET title = ?2 WHERE id = ?1",
            params![session_id, title],
        )?;
        Ok(())
    }

    pub fn delete_session(&self, session_id: &str) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM chat_session WHERE id = ?1",
            params![session_id],
        )?;
        Ok(())
    }

    // ── LLM Messages ────────────────────────────────────────────────────

    pub fn get_message_count(&self, session_id: &str) -> Result<i64, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT COUNT(*) FROM llm_message WHERE session_id = ?1",
            params![session_id],
            |row| row.get(0),
        )
    }

    pub fn save_llm_message(
        &self,
        msg: &LlmMessage,
        contents: &[LlmMessageContent],
    ) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO llm_message (uid, session_id, idx, role, model_id, input_tokens, output_tokens, cache_creation_input_tokens, cache_read_input_tokens)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                msg.uid,
                msg.session_id,
                msg.idx,
                msg.role,
                msg.model_id,
                msg.input_tokens,
                msg.output_tokens,
                msg.cache_creation_input_tokens,
                msg.cache_read_input_tokens,
            ],
        )?;
        for c in contents {
            conn.execute(
                "INSERT OR REPLACE INTO llm_message_content (uid, message_uid, idx, type, content)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![c.uid, c.message_uid, c.idx, c.content_type, c.content],
            )?;
        }
        conn.execute(
            "UPDATE chat_session SET updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?1",
            params![msg.session_id],
        )?;
        Ok(())
    }

    pub fn update_message_usage(
        &self,
        uid: &str,
        input_tokens: i64,
        output_tokens: i64,
        cache_creation: i64,
        cache_read: i64,
    ) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE llm_message SET input_tokens = ?2, output_tokens = ?3, cache_creation_input_tokens = ?4, cache_read_input_tokens = ?5 WHERE uid = ?1",
            params![uid, input_tokens, output_tokens, cache_creation, cache_read],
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
            "SELECT uid, idx, role, model_id, input_tokens, output_tokens, created_at
             FROM llm_message
             WHERE session_id = ?1
             ORDER BY idx",
        )?;
        let mut content_stmt = conn.prepare(
            "SELECT uid, message_uid, idx, type, content
             FROM llm_message_content
             WHERE message_uid = ?1
             ORDER BY idx",
        )?;

        let msg_rows = msg_stmt.query_map(params![session_id], |row| {
            Ok((
                row.get::<_, String>(0)?, // uid
                row.get::<_, i64>(1)?,    // idx
                row.get::<_, String>(2)?, // role
                row.get::<_, String>(3)?, // model_id
                row.get::<_, i64>(4)?,    // input_tokens
                row.get::<_, i64>(5)?,    // output_tokens
                row.get::<_, String>(6)?, // created_at
            ))
        })?;

        let mut messages = Vec::new();
        for row in msg_rows {
            let (uid, idx, role, model_id, input_tokens, output_tokens, created_at) = row?;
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
            "INSERT INTO query_history (id, connection_id, database, sql, execution_time_ms, row_count, is_error, error_message, created_at)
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
        let has_search = search.map_or(false, |s| !s.is_empty());
        if has_search {
            let s = search.unwrap();
            let mut stmt = conn.prepare(
                "SELECT id, connection_id, database, sql, execution_time_ms, row_count, is_error, error_message, created_at
                 FROM query_history
                 WHERE connection_id = ?1 AND sql LIKE '%' || ?4 || '%'
                 ORDER BY created_at DESC LIMIT ?2 OFFSET ?3",
            )?;
            let rows = stmt.query_map(params![connection_id, limit, offset, s], Self::map_history_row)?;
            rows.collect()
        } else {
            let mut stmt = conn.prepare(
                "SELECT id, connection_id, database, sql, execution_time_ms, row_count, is_error, error_message, created_at
                 FROM query_history
                 WHERE connection_id = ?1
                 ORDER BY created_at DESC LIMIT ?2 OFFSET ?3",
            )?;
            let rows = stmt.query_map(params![connection_id, limit, offset], Self::map_history_row)?;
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
            "DELETE FROM query_history WHERE connection_id = ?1",
            params![connection_id],
        )?;
        Ok(count as i64)
    }

    pub fn delete_history_entry(&self, id: &str) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM query_history WHERE id = ?1", params![id])?;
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
            "INSERT INTO saved_queries (id, connection_id, name, sql, database, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))",
            params![id, connection_id, name, sql, database],
        )?;
        conn.query_row(
            "SELECT id, connection_id, name, sql, database, created_at, updated_at
             FROM saved_queries WHERE id = ?1",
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
            "SELECT id, connection_id, name, sql, database, created_at, updated_at
             FROM saved_queries
             WHERE connection_id = ?1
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
            "UPDATE saved_queries SET name = ?2, sql = ?3, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?1",
            params![id, name, sql],
        )?;
        Ok(())
    }

    pub fn delete_saved_query(&self, id: &str) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM saved_queries WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ── Connections ─────────────────────────────────────────────────────

    pub fn list_connections(&self) -> Result<Vec<StoredConnection>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, name, host, port, database, username, ssl_mode, color, db_type, file_path, ssh_config
             FROM connections ORDER BY name",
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
                ssh_config: row.get::<_, Option<String>>(10)?
                    .and_then(|json| serde_json::from_str(&json).ok()),
            })
        })?;
        rows.collect()
    }

    pub fn save_connection(&self, c: &StoredConnection) -> Result<(), rusqlite::Error> {
        let ssh_json = c.ssh_config.as_ref().map(|s| {
            serde_json::to_string(&crate::types::SshConfig { password: None, ..s.clone() }).unwrap()
        });
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO connections (id, name, host, port, database, username, ssl_mode, color, db_type, file_path, ssh_config, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))",
            params![c.id, c.name, c.host, c.port, c.database, c.username, c.ssl_mode, c.color, c.db_type, c.file_path, ssh_json],
        )?;
        Ok(())
    }

    /// Passwords left in the legacy `connections.password` column; errors once the column is gone.
    pub fn legacy_passwords(&self) -> Result<Vec<(String, String)>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT id, password FROM connections WHERE password IS NOT NULL")?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect()
    }

    pub fn drop_password_column(&self) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch("ALTER TABLE connections DROP COLUMN password")
    }

    pub fn delete_connection(&self, id: &str) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM connections WHERE id = ?1", params![id])?;
        conn.execute("DELETE FROM workspaces WHERE connection_id = ?1", params![id])?;
        Ok(())
    }

    // ── App Settings ────────────────────────────────────────────────────

    pub fn get_setting(&self, key: &str) -> Result<Option<String>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO app_settings (key, value) VALUES (?1, ?2)",
            params![key, value],
        )?;
        Ok(())
    }

    // ── Workspaces ──────────────────────────────────────────────────────

    pub fn get_workspace(&self, connection_id: &str) -> Result<Option<String>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT state FROM workspaces WHERE connection_id = ?1",
            params![connection_id],
            |row| row.get(0),
        )
        .optional()
    }

    pub fn save_workspace(&self, connection_id: &str, state: &str) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO workspaces (connection_id, state, updated_at)
             VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))",
            params![connection_id, state],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_and_workspace_lifecycle() {
        let db = AppDb::open(Path::new(":memory:")).unwrap();
        db.conn.lock().unwrap().execute_batch(
            "INSERT INTO connections (id, name, password) VALUES ('c1', 'n', 'pw')",
        ).unwrap();
        assert_eq!(db.legacy_passwords().unwrap(), vec![("c1".into(), "pw".into())]);

        db.drop_password_column().unwrap();
        assert!(db.legacy_passwords().is_err());

        let c = StoredConnection {
            id: "c1".into(), name: "n2".into(), host: "h".into(), port: 5432,
            database: "d".into(), username: "u".into(), ssl_mode: "prefer".into(),
            color: None, db_type: "postgres".into(), file_path: None,
            ssh_config: Some(crate::types::SshConfig {
                enabled: true, host: "bastion".into(), port: 22, user: "me".into(),
                auth_method: "password".into(), password: Some("secret".into()), key_path: None,
            }),
        };
        db.save_connection(&c).unwrap();
        let ssh = db.list_connections().unwrap().remove(0).ssh_config.unwrap();
        assert_eq!((ssh.host.as_str(), ssh.password), ("bastion", None));
        db.save_workspace("c1", "{}").unwrap();
        db.delete_connection("c1").unwrap();
        assert_eq!(db.get_workspace("c1").unwrap(), None);
    }

    #[test]
    fn timestamps_are_iso_utc() {
        let db = AppDb::open(Path::new(":memory:")).unwrap();
        let conn = db.conn.lock().unwrap();
        conn.execute_batch(
            "INSERT INTO query_history (id, connection_id, sql, created_at) VALUES ('old', 'c', 'x', '2026-12-01 10:00:00');",
        ).unwrap();
        conn.execute_batch(include_str!("../migrations/V3__iso_timestamps.sql")).unwrap();
        conn.execute_batch(include_str!("../migrations/V3__iso_timestamps.sql")).unwrap();
        let old: String = conn.query_row("SELECT created_at FROM query_history WHERE id = 'old'", [], |r| r.get(0)).unwrap();
        assert_eq!(old, "2026-12-01T10:00:00Z");
        drop(conn);

        db.record_history("new", "c", "", "x", 0, 0, false, None).unwrap();
        let conn = db.conn.lock().unwrap();
        let new: String = conn.query_row("SELECT created_at FROM query_history WHERE id = 'new'", [], |r| r.get(0)).unwrap();
        assert!(new.contains('T') && new.ends_with('Z'), "{new}");
    }
}
