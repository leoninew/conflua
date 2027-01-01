CREATE TABLE IF NOT EXISTS direct_channel_state (
    room_id TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    runtime TEXT NOT NULL,
    model TEXT,
    reasoning_effort TEXT,
    member_id TEXT,
    session_id TEXT,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (room_id, channel_id),
    FOREIGN KEY (room_id, channel_id) REFERENCES channels(room_id, id) ON DELETE CASCADE
);

ALTER TABLE messages ADD COLUMN message_kind TEXT NOT NULL DEFAULT 'chat' CHECK(message_kind IN ('chat', 'system_notice'));
ALTER TABLE messages ADD COLUMN meta_json TEXT;
