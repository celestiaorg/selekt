use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;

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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub id: String,
    pub session_id: String,
    pub role: String,
    pub content: String,
    pub sql: Option<String>,
    pub tool_calls: Option<String>,
    pub tool_results: Option<String>,
    pub chart_data: Option<String>,
    pub created_at: String,
    pub sort_order: i64,
}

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

pub struct AppDb {
    conn: Mutex<Connection>,
}

impl AppDb {
    pub fn open(path: &Path) -> Result<Self, rusqlite::Error> {
        let conn = Connection::open(path)?;

        conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;")?;

        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS chat_sessions (
                id            TEXT PRIMARY KEY,
                connection_id TEXT NOT NULL,
                title         TEXT,
                created_at    TEXT NOT NULL DEFAULT (datetime('now')),
                updated_at    TEXT NOT NULL DEFAULT (datetime('now')),
                is_archived   INTEGER NOT NULL DEFAULT 0
            );

            CREATE INDEX IF NOT EXISTS idx_sessions_conn
                ON chat_sessions(connection_id, is_archived, updated_at DESC);

            CREATE TABLE IF NOT EXISTS chat_messages (
                id          TEXT PRIMARY KEY,
                session_id  TEXT NOT NULL REFERENCES chat_sessions(id) ON DELETE CASCADE,
                role        TEXT NOT NULL,
                content     TEXT NOT NULL DEFAULT '',
                sql_output  TEXT,
                tool_calls  TEXT,
                tool_results TEXT,
                created_at  TEXT NOT NULL DEFAULT (datetime('now')),
                sort_order  INTEGER NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_messages_session
                ON chat_messages(session_id, sort_order);
            ",
        )?;

        conn.execute_batch(
            "ALTER TABLE chat_messages ADD COLUMN chart_data TEXT;"
        ).ok();

        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS query_history (
                id                TEXT PRIMARY KEY,
                connection_id     TEXT NOT NULL,
                database          TEXT NOT NULL DEFAULT '',
                sql               TEXT NOT NULL,
                execution_time_ms INTEGER NOT NULL DEFAULT 0,
                row_count         INTEGER NOT NULL DEFAULT 0,
                is_error          INTEGER NOT NULL DEFAULT 0,
                error_message     TEXT,
                created_at        TEXT NOT NULL DEFAULT (datetime('now'))
            );

            CREATE INDEX IF NOT EXISTS idx_history_conn_time
                ON query_history(connection_id, created_at DESC);

            CREATE TABLE IF NOT EXISTS saved_queries (
                id            TEXT PRIMARY KEY,
                connection_id TEXT NOT NULL,
                name          TEXT NOT NULL,
                sql           TEXT NOT NULL,
                database      TEXT,
                created_at    TEXT NOT NULL DEFAULT (datetime('now')),
                updated_at    TEXT NOT NULL DEFAULT (datetime('now'))
            );

            CREATE INDEX IF NOT EXISTS idx_saved_conn
                ON saved_queries(connection_id, updated_at DESC);
            ",
        )?;

        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn create_session(
        &self,
        id: &str,
        connection_id: &str,
    ) -> Result<ChatSession, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO chat_sessions (id, connection_id) VALUES (?1, ?2)",
            params![id, connection_id],
        )?;
        let session = conn.query_row(
            "SELECT id, connection_id, title, created_at, updated_at, is_archived FROM chat_sessions WHERE id = ?1",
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
        )?;
        Ok(session)
    }

    pub fn get_active_session(
        &self,
        connection_id: &str,
    ) -> Result<Option<ChatSession>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT s.id, s.connection_id, s.title, s.created_at, s.updated_at, s.is_archived,
                    (SELECT COUNT(*) FROM chat_messages WHERE session_id = s.id) as msg_count
             FROM chat_sessions s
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
            "SELECT s.id, s.connection_id, s.title, s.created_at, s.updated_at, s.is_archived,
                    (SELECT COUNT(*) FROM chat_messages WHERE session_id = s.id) as msg_count
             FROM chat_sessions s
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

    pub fn archive_session(&self, session_id: &str) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE chat_sessions SET is_archived = 1, updated_at = datetime('now') WHERE id = ?1",
            params![session_id],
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
            "UPDATE chat_sessions SET title = ?2, updated_at = datetime('now') WHERE id = ?1",
            params![session_id, title],
        )?;
        Ok(())
    }

    pub fn get_messages(
        &self,
        session_id: &str,
    ) -> Result<Vec<ChatMessage>, rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, session_id, role, content, sql_output, tool_calls, tool_results, chart_data, created_at, sort_order
             FROM chat_messages
             WHERE session_id = ?1
             ORDER BY sort_order",
        )?;
        let rows = stmt.query_map(params![session_id], |row| {
            Ok(ChatMessage {
                id: row.get(0)?,
                session_id: row.get(1)?,
                role: row.get(2)?,
                content: row.get(3)?,
                sql: row.get(4)?,
                tool_calls: row.get(5)?,
                tool_results: row.get(6)?,
                chart_data: row.get(7)?,
                created_at: row.get(8)?,
                sort_order: row.get(9)?,
            })
        })?;
        rows.collect()
    }

    pub fn save_message(&self, msg: &ChatMessage) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO chat_messages (id, session_id, role, content, sql_output, tool_calls, tool_results, chart_data, created_at, sort_order)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                msg.id,
                msg.session_id,
                msg.role,
                msg.content,
                msg.sql,
                msg.tool_calls,
                msg.tool_results,
                msg.chart_data,
                msg.created_at,
                msg.sort_order,
            ],
        )?;
        conn.execute(
            "UPDATE chat_sessions SET updated_at = datetime('now') WHERE id = ?1",
            params![msg.session_id],
        )?;
        Ok(())
    }

    pub fn update_message(
        &self,
        message_id: &str,
        content: &str,
        sql: Option<&str>,
        tool_calls: Option<&str>,
        tool_results: Option<&str>,
    ) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE chat_messages SET content = ?2, sql_output = ?3, tool_calls = ?4, tool_results = ?5 WHERE id = ?1",
            params![message_id, content, sql, tool_calls, tool_results],
        )?;
        Ok(())
    }

    pub fn delete_session(&self, session_id: &str) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM chat_sessions WHERE id = ?1",
            params![session_id],
        )?;
        Ok(())
    }

    // ── Query History ──────────────────────────────────────────────────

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
            "INSERT INTO query_history (id, connection_id, database, sql, execution_time_ms, row_count, is_error, error_message)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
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
        let (query, search_param);
        if let Some(s) = search {
            if !s.is_empty() {
                query = "SELECT id, connection_id, database, sql, execution_time_ms, row_count, is_error, error_message, created_at
                         FROM query_history
                         WHERE connection_id = ?1 AND sql LIKE '%' || ?4 || '%'
                         ORDER BY created_at DESC LIMIT ?2 OFFSET ?3";
                search_param = Some(s.to_string());
            } else {
                query = "SELECT id, connection_id, database, sql, execution_time_ms, row_count, is_error, error_message, created_at
                         FROM query_history
                         WHERE connection_id = ?1
                         ORDER BY created_at DESC LIMIT ?2 OFFSET ?3";
                search_param = None;
            }
        } else {
            query = "SELECT id, connection_id, database, sql, execution_time_ms, row_count, is_error, error_message, created_at
                     FROM query_history
                     WHERE connection_id = ?1
                     ORDER BY created_at DESC LIMIT ?2 OFFSET ?3";
            search_param = None;
        }

        if let Some(ref s) = search_param {
            let mut stmt = conn.prepare(query)?;
            let rows = stmt.query_map(params![connection_id, limit, offset, s], Self::map_history_row)?;
            rows.collect()
        } else {
            let mut stmt = conn.prepare(query)?;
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

    // ── Saved Queries ──────────────────────────────────────────────────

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
            "INSERT INTO saved_queries (id, connection_id, name, sql, database)
             VALUES (?1, ?2, ?3, ?4, ?5)",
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
            "UPDATE saved_queries SET name = ?2, sql = ?3, updated_at = datetime('now') WHERE id = ?1",
            params![id, name, sql],
        )?;
        Ok(())
    }

    pub fn delete_saved_query(&self, id: &str) -> Result<(), rusqlite::Error> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM saved_queries WHERE id = ?1", params![id])?;
        Ok(())
    }
}
