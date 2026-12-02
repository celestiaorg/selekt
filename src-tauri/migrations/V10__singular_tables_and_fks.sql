-- Singular table names, plus the foreign keys and indexes the original tables lacked.
-- run_migrations turns foreign keys off while migrating (then runs foreign_key_check), so
-- dropping a rebuilt parent table doesn't cascade into its children.

ALTER TABLE connections RENAME TO connection;
ALTER TABLE app_settings RENAME TO app_setting;
DELETE FROM app_setting WHERE key = 'migrated_from_localstorage';
CREATE INDEX idx_connection_group ON connection(group_uid);

-- Rows left behind by connections deleted before these keys existed are dropped below.

CREATE TABLE workspace (
    connection_uid TEXT PRIMARY KEY REFERENCES connection(uid) ON DELETE CASCADE,
    state          TEXT NOT NULL,
    updated_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
INSERT INTO workspace (connection_uid, state, updated_at)
SELECT connection_uid, state, updated_at FROM workspaces
WHERE connection_uid IN (SELECT uid FROM connection);
DROP TABLE workspaces;

CREATE TABLE query_history_new (
    uid               TEXT PRIMARY KEY,
    connection_uid    TEXT NOT NULL REFERENCES connection(uid) ON DELETE CASCADE,
    database          TEXT NOT NULL DEFAULT '',
    sql               TEXT NOT NULL,
    execution_time_ms INTEGER NOT NULL DEFAULT 0,
    row_count         INTEGER NOT NULL DEFAULT 0,
    is_error          INTEGER NOT NULL DEFAULT 0,
    error_message     TEXT,
    created_at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
INSERT INTO query_history_new (uid, connection_uid, database, sql, execution_time_ms, row_count, is_error, error_message, created_at)
SELECT uid, connection_uid, database, sql, execution_time_ms, row_count, is_error, error_message, created_at FROM query_history
WHERE connection_uid IN (SELECT uid FROM connection);
DROP TABLE query_history;
ALTER TABLE query_history_new RENAME TO query_history;
CREATE INDEX idx_query_history_conn_time ON query_history(connection_uid, created_at DESC);

CREATE TABLE saved_query (
    uid            TEXT PRIMARY KEY,
    connection_uid TEXT NOT NULL REFERENCES connection(uid) ON DELETE CASCADE,
    name           TEXT NOT NULL,
    sql            TEXT NOT NULL,
    database       TEXT,
    created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
INSERT INTO saved_query (uid, connection_uid, name, sql, database, created_at, updated_at)
SELECT uid, connection_uid, name, sql, database, created_at, updated_at FROM saved_queries
WHERE connection_uid IN (SELECT uid FROM connection);
DROP TABLE saved_queries;
CREATE INDEX idx_saved_query_conn ON saved_query(connection_uid, updated_at DESC);

-- llm_status was never used.
CREATE TABLE chat_session_new (
    uid                TEXT PRIMARY KEY,
    connection_uid     TEXT NOT NULL REFERENCES connection(uid) ON DELETE CASCADE,
    title              TEXT DEFAULT '',
    model_id           TEXT,
    is_archived        INTEGER NOT NULL DEFAULT 0,
    parent_session_uid TEXT REFERENCES chat_session(uid) ON DELETE SET NULL,
    fork_message_uid   TEXT REFERENCES llm_message(uid) ON DELETE SET NULL,
    -- `<provider>:<id>` of the provider-side session this chat resumes (Claude session,
    -- Codex thread, ACP session). NULL: the next turn starts fresh with the transcript.
    provider_session_ref TEXT,
    created_at         TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at         TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
INSERT INTO chat_session_new (uid, connection_uid, title, model_id, is_archived, parent_session_uid, fork_message_uid, created_at, updated_at)
SELECT uid, connection_uid, title, model_id, is_archived, parent_session_uid, fork_message_uid, created_at, updated_at FROM chat_session
WHERE connection_uid IN (SELECT uid FROM connection);
DROP TABLE chat_session;
ALTER TABLE chat_session_new RENAME TO chat_session;
CREATE INDEX idx_chat_session_conn ON chat_session(connection_uid, is_archived, updated_at DESC);
CREATE INDEX idx_chat_session_parent ON chat_session(parent_session_uid);
CREATE INDEX idx_chat_session_fork_message ON chat_session(fork_message_uid);
CREATE INDEX idx_llm_message_origin_session ON llm_message(origin_session_uid);

CREATE TRIGGER update_chat_session_update_time
    AFTER UPDATE ON chat_session
BEGIN
    UPDATE chat_session SET updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
    WHERE uid = NEW.uid;
END;

-- What ON DELETE would have done for the dropped chats (keys are off while migrating).
-- chat_session_message_gc removes messages no remaining chat contains.
DELETE FROM chat_session_message WHERE session_uid NOT IN (SELECT uid FROM chat_session);
DELETE FROM llm_message_content WHERE message_uid NOT IN (SELECT uid FROM llm_message);
UPDATE llm_message SET origin_session_uid = NULL WHERE origin_session_uid NOT IN (SELECT uid FROM chat_session);
UPDATE chat_session SET parent_session_uid = NULL WHERE parent_session_uid NOT IN (SELECT uid FROM chat_session);
UPDATE chat_session SET fork_message_uid = NULL WHERE fork_message_uid NOT IN (SELECT uid FROM llm_message);
