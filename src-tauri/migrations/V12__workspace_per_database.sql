-- Tabs are kept per database; existing workspaces belong to the connection's saved database.
CREATE TABLE workspace_new (
    connection_uid TEXT NOT NULL REFERENCES connection(uid) ON DELETE CASCADE,
    database       TEXT NOT NULL DEFAULT '',
    state          TEXT NOT NULL,
    updated_at     TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    PRIMARY KEY (connection_uid, database)
);
INSERT INTO workspace_new (connection_uid, database, state, updated_at)
SELECT w.connection_uid, c.database, w.state, w.updated_at
FROM workspace w JOIN connection c ON c.uid = w.connection_uid;
DROP TABLE workspace;
ALTER TABLE workspace_new RENAME TO workspace;
