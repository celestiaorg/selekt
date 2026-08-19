CREATE TABLE IF NOT EXISTS connections (
    id         TEXT PRIMARY KEY,
    name       TEXT NOT NULL,
    host       TEXT NOT NULL DEFAULT '',
    port       INTEGER NOT NULL DEFAULT 5432,
    database   TEXT NOT NULL DEFAULT '',
    username   TEXT NOT NULL DEFAULT '',
    ssl_mode   TEXT NOT NULL DEFAULT 'prefer',
    color      TEXT,
    db_type    TEXT NOT NULL DEFAULT 'postgres',
    file_path  TEXT,
    password   TEXT,
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS app_settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS workspaces (
    connection_id TEXT PRIMARY KEY,
    state         TEXT NOT NULL,
    updated_at    TEXT NOT NULL DEFAULT (datetime('now'))
);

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
