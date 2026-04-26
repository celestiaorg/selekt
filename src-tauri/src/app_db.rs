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
}
