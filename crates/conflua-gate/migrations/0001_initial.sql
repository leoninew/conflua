-- Gate v1 SQLite schema (WAL mode).
-- Stores registered PC device credential hashes and latest client telemetry metadata.

CREATE TABLE IF NOT EXISTS gate_devices (
    server_device_id TEXT PRIMARY KEY,
    secret_hash TEXT NOT NULL,
    revoked INTEGER NOT NULL DEFAULT 0 CHECK (revoked IN (0, 1)),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    revoked_at TEXT,
    last_connected_at TEXT,
    last_disconnected_at TEXT,
    last_app_version TEXT,
    last_platform TEXT,
    last_arch TEXT,
    revision INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS ix_gate_devices_status_seen
    ON gate_devices (revoked, last_connected_at DESC, server_device_id ASC);

CREATE INDEX IF NOT EXISTS ix_gate_devices_version
    ON gate_devices (revoked, last_app_version);

CREATE INDEX IF NOT EXISTS ix_gate_devices_platform
    ON gate_devices (revoked, last_platform, last_arch);
