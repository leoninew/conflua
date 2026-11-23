CREATE TABLE topic_settings (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT UNIQUE, description TEXT,
    room_id TEXT, channel_id TEXT, topic_id TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f', 'now') || '000+00:00'), updated_at TEXT,
    UNIQUE (room_id, channel_id, topic_id),
    FOREIGN KEY (room_id, channel_id, topic_id) REFERENCES topics(room_id, channel_id, id)
);
