PRAGMA defer_foreign_keys = ON;

CREATE TABLE sessions_new (
    id TEXT NOT NULL,
    room_id TEXT NOT NULL REFERENCES rooms(id),
    name TEXT NOT NULL,
    provider TEXT NOT NULL,
    runtime TEXT NOT NULL DEFAULT 'codex' CHECK(length(trim(runtime)) > 0),
    presence TEXT NOT NULL CHECK(presence IN ('available', 'busy', 'offline', 'unknown')),
    observed_at TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f', 'now') || '000+00:00'),
    updated_at TEXT,
    model TEXT,
    PRIMARY KEY(room_id, id)
);

INSERT INTO sessions_new (id, room_id, name, provider, runtime, presence, observed_at, created_at, updated_at)
SELECT id, room_id, name, provider, runtime, presence, observed_at, created_at, updated_at
FROM sessions;

DROP TABLE sessions;
ALTER TABLE sessions_new RENAME TO sessions;

CREATE TEMP TABLE session_runtime_fk_check (
    violations INTEGER NOT NULL CONSTRAINT session_runtime_preserves_foreign_keys CHECK(violations = 0)
);
INSERT INTO session_runtime_fk_check (violations) SELECT count(*) FROM pragma_foreign_key_check;
DROP TABLE session_runtime_fk_check;

PRAGMA defer_foreign_keys = OFF;
