CREATE TABLE connection_group (
    uid        TEXT PRIMARY KEY,
    name       TEXT NOT NULL UNIQUE,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);

CREATE TRIGGER update_connection_group_update_time
    AFTER UPDATE ON connection_group
BEGIN
    UPDATE connection_group SET updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
    WHERE uid = NEW.uid;
END;

ALTER TABLE connections ADD COLUMN group_uid TEXT REFERENCES connection_group(uid) ON DELETE SET NULL;

-- Move the legacy app_settings 'connection_groups' JSON ({connection uid: group name}).
CREATE TEMP VIEW _legacy_group AS
SELECT j.key AS connection_uid, j.value AS name
FROM app_settings s, json_each(CASE WHEN s.key = 'connection_groups' AND json_valid(s.value) THEN s.value END) j
WHERE j.type = 'text' AND j.value <> '' AND j.key IN (SELECT uid FROM connections);

-- UUIDv7 built in SQL: 48-bit ms timestamp, version 7, variant 10, random rest.
INSERT INTO connection_group (uid, name)
SELECT printf('%08x-%04x-%04x-%04x-%012x',
              ms >> 16, ms & 0xffff,
              0x7000 | (random() & 0x0fff), 0x8000 | (random() & 0x3fff),
              random() & 0xffffffffffff),
       name
FROM (SELECT DISTINCT name, CAST(unixepoch('subsec') * 1000 AS INTEGER) AS ms FROM _legacy_group);

UPDATE connections SET group_uid = (
    SELECT g.uid FROM _legacy_group l JOIN connection_group g ON g.name = l.name
    WHERE l.connection_uid = connections.uid
);

DROP VIEW _legacy_group;
DELETE FROM app_settings WHERE key = 'connection_groups';
