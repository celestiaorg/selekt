DROP TABLE IF EXISTS chat_messages;
DROP TABLE IF EXISTS chat_sessions;

CREATE TABLE chat_session (
    id            TEXT PRIMARY KEY,
    connection_id TEXT NOT NULL,
    title         TEXT DEFAULT '',
    llm_status    TEXT NOT NULL DEFAULT 'idle',
    is_archived   INTEGER NOT NULL DEFAULT 0,
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);

CREATE INDEX idx_chat_session_conn
    ON chat_session(connection_id, is_archived, updated_at DESC);

CREATE TRIGGER update_chat_session_update_time
    AFTER UPDATE ON chat_session
BEGIN
    UPDATE chat_session SET updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
    WHERE id = NEW.id;
END;

CREATE TABLE llm_message (
    uid              TEXT PRIMARY KEY,
    session_id       TEXT NOT NULL REFERENCES chat_session(id) ON DELETE CASCADE,
    idx              INTEGER NOT NULL DEFAULT 0,
    role             TEXT NOT NULL,
    model_id         TEXT DEFAULT '',
    input_tokens     INTEGER DEFAULT 0,
    output_tokens    INTEGER DEFAULT 0,
    cache_creation_input_tokens INTEGER DEFAULT 0,
    cache_read_input_tokens     INTEGER DEFAULT 0,
    created_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at       TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);

CREATE INDEX idx_llm_message_session ON llm_message(session_id, idx);

CREATE TRIGGER update_llm_message_update_time
    AFTER UPDATE ON llm_message
BEGIN
    UPDATE llm_message SET updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
    WHERE uid = NEW.uid;
END;

CREATE TABLE llm_message_content (
    uid         TEXT PRIMARY KEY,
    message_uid TEXT NOT NULL REFERENCES llm_message(uid) ON DELETE CASCADE,
    idx         INTEGER NOT NULL DEFAULT 0,
    type        TEXT NOT NULL,
    content     TEXT DEFAULT '{}',
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);

CREATE INDEX idx_llm_message_content_msg ON llm_message_content(message_uid, idx);
