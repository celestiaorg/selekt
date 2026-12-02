-- Messages can belong to several sessions (forks), so session membership and
-- ordering move to chat_session_message. llm_message is rebuilt because
-- session_id carries a CASCADE foreign key that can't be dropped in place.

CREATE TABLE _llm_message_old AS SELECT * FROM llm_message;
CREATE TABLE _llm_message_content_old AS SELECT * FROM llm_message_content;
DROP TABLE llm_message_content;
DROP TABLE llm_message;

CREATE TABLE llm_message (
    uid                         TEXT PRIMARY KEY,
    origin_session_uid          TEXT REFERENCES chat_session(id) ON DELETE SET NULL,
    role                        TEXT NOT NULL,
    model_id                    TEXT DEFAULT '',
    input_tokens                INTEGER DEFAULT 0,
    output_tokens               INTEGER DEFAULT 0,
    cache_creation_input_tokens INTEGER DEFAULT 0,
    cache_read_input_tokens     INTEGER DEFAULT 0,
    duration_ms                 INTEGER,
    created_at                  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at                  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);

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

CREATE TABLE chat_session_message (
    session_uid TEXT NOT NULL REFERENCES chat_session(id) ON DELETE CASCADE,
    message_uid TEXT NOT NULL REFERENCES llm_message(uid) ON DELETE CASCADE,
    idx         INTEGER NOT NULL,
    PRIMARY KEY (session_uid, message_uid)
);

CREATE INDEX idx_chat_session_message_idx ON chat_session_message(session_uid, idx);
CREATE INDEX idx_chat_session_message_msg ON chat_session_message(message_uid);

-- A message lives as long as some session still contains it.
CREATE TRIGGER chat_session_message_gc
    AFTER DELETE ON chat_session_message
    WHEN NOT EXISTS (SELECT 1 FROM chat_session_message WHERE message_uid = OLD.message_uid)
BEGIN
    DELETE FROM llm_message WHERE uid = OLD.message_uid;
END;

INSERT INTO llm_message (uid, origin_session_uid, role, model_id, input_tokens, output_tokens,
                         cache_creation_input_tokens, cache_read_input_tokens, duration_ms, created_at, updated_at)
SELECT uid, session_id, role, model_id, input_tokens, output_tokens,
       cache_creation_input_tokens, cache_read_input_tokens, duration_ms, created_at, updated_at
FROM _llm_message_old;

INSERT INTO llm_message_content (uid, message_uid, idx, type, content, created_at)
SELECT uid, message_uid, idx, type, content, created_at FROM _llm_message_content_old;

INSERT INTO chat_session_message (session_uid, message_uid, idx)
SELECT session_id, uid, idx FROM _llm_message_old;

DROP TABLE _llm_message_content_old;
DROP TABLE _llm_message_old;

ALTER TABLE chat_session ADD COLUMN parent_session_uid TEXT REFERENCES chat_session(id) ON DELETE SET NULL;
ALTER TABLE chat_session ADD COLUMN fork_message_uid TEXT REFERENCES llm_message(uid) ON DELETE SET NULL;
