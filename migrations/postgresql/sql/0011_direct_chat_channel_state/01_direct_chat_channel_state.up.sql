CREATE TABLE IF NOT EXISTS direct_channel_state (
    room_id TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    runtime TEXT NOT NULL,
    model TEXT,
    reasoning_effort TEXT,
    member_id TEXT,
    session_id TEXT,
    updated_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (room_id, channel_id),
    FOREIGN KEY (room_id, channel_id) REFERENCES channels(room_id, id) ON DELETE CASCADE
);

ALTER TABLE messages ADD COLUMN IF NOT EXISTS message_kind TEXT NOT NULL DEFAULT 'chat';
ALTER TABLE messages ADD COLUMN IF NOT EXISTS meta_json TEXT;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        WHERE c.conname = 'messages_message_kind_check'
          AND c.conrelid = 'messages'::regclass
    ) THEN
        ALTER TABLE messages
            ADD CONSTRAINT messages_message_kind_check
            CHECK (message_kind IN ('chat', 'system_notice'));
    END IF;
END $$;
