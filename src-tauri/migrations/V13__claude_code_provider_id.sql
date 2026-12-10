-- Claude Code's provider id is now `claude-code`, as in saddler. The trigger is set
-- aside so the rename does not reorder chats by `updated_at`.
DROP TRIGGER update_chat_session_update_time;
UPDATE chat_session SET model_id = 'claude-code/' || substr(model_id, 12) WHERE model_id LIKE 'claude-cli/%';
CREATE TRIGGER update_chat_session_update_time
    AFTER UPDATE ON chat_session
BEGIN
    UPDATE chat_session SET updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
    WHERE uid = NEW.uid;
END;
