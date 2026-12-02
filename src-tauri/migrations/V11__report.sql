-- Pre-release builds created `reports` as V5; carry those rows over when present.
CREATE TABLE IF NOT EXISTS reports (
    id            TEXT PRIMARY KEY,
    connection_id TEXT NOT NULL,
    title         TEXT NOT NULL,
    spec          TEXT NOT NULL,
    filter_values TEXT NOT NULL DEFAULT '{}',
    result        TEXT NOT NULL DEFAULT '{}',
    created_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);

CREATE TABLE report (
    uid            TEXT PRIMARY KEY,
    connection_uid TEXT NOT NULL REFERENCES connection(uid) ON DELETE CASCADE,
    title          TEXT NOT NULL,
    spec           TEXT NOT NULL,
    filter_values  TEXT NOT NULL DEFAULT '{}',
    result         TEXT NOT NULL DEFAULT '{}',
    created_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
INSERT INTO report (uid, connection_uid, title, spec, filter_values, result, created_at, updated_at)
SELECT id, connection_id, title, spec, filter_values, result, created_at, updated_at FROM reports
WHERE connection_id IN (SELECT uid FROM connection);
DROP TABLE reports;
CREATE INDEX idx_report_conn ON report(connection_uid, updated_at DESC);
