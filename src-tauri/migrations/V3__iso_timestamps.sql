-- simplify: column DEFAULTs still say datetime('now') (changing them needs a table rebuild),
-- so app_db.rs writes every timestamp explicitly. Rebuild the tables if a writer ever relies on the default.
UPDATE connections   SET created_at = COALESCE(strftime('%Y-%m-%dT%H:%M:%SZ', created_at), created_at),
                         updated_at = COALESCE(strftime('%Y-%m-%dT%H:%M:%SZ', updated_at), updated_at);
UPDATE query_history SET created_at = COALESCE(strftime('%Y-%m-%dT%H:%M:%SZ', created_at), created_at);
UPDATE saved_queries SET created_at = COALESCE(strftime('%Y-%m-%dT%H:%M:%SZ', created_at), created_at),
                         updated_at = COALESCE(strftime('%Y-%m-%dT%H:%M:%SZ', updated_at), updated_at);
UPDATE workspaces    SET updated_at = COALESCE(strftime('%Y-%m-%dT%H:%M:%SZ', updated_at), updated_at);
