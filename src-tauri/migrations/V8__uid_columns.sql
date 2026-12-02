-- RENAME COLUMN also rewrites the foreign keys, indexes and triggers that use these columns.
ALTER TABLE connections   RENAME COLUMN id TO uid;
ALTER TABLE workspaces    RENAME COLUMN connection_id TO connection_uid;
ALTER TABLE query_history RENAME COLUMN id TO uid;
ALTER TABLE query_history RENAME COLUMN connection_id TO connection_uid;
ALTER TABLE saved_queries RENAME COLUMN id TO uid;
ALTER TABLE saved_queries RENAME COLUMN connection_id TO connection_uid;
ALTER TABLE chat_session  RENAME COLUMN id TO uid;
ALTER TABLE chat_session  RENAME COLUMN connection_id TO connection_uid;
