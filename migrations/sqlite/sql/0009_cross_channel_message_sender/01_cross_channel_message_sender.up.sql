-- Rebuild `messages` to add non-null `sender_channel_id` (backfilled from `channel_id`)
-- and repoint publisher FK from `(room_id, channel_id, publisher_id)` to
-- `(room_id, sender_channel_id, publisher_id) REFERENCES members(room_id, channel_id, id)`.
-- `migrate_sqlite` disables `PRAGMA foreign_keys` outside the transaction and runs
-- `PRAGMA foreign_key_check` before commit.

CREATE TABLE messages_new (
    id TEXT NOT NULL,
    room_id TEXT NOT NULL REFERENCES rooms(id),
    channel_id TEXT NOT NULL,
    sender_channel_id TEXT NOT NULL,
    publisher_id TEXT NOT NULL,
    reply_to_message_id TEXT,
    seq INTEGER NOT NULL CHECK(seq > 0),
    publication_id TEXT,
    content TEXT NOT NULL,
    capabilities TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f', 'now') || '000+00:00'),
    updated_at TEXT,
    is_deleted BOOLEAN NOT NULL DEFAULT 0 CHECK(is_deleted IN (0, 1)),
    deleted_at TEXT,
    PRIMARY KEY(room_id, id, channel_id),
    UNIQUE(room_id, channel_id, seq),
    FOREIGN KEY(room_id, sender_channel_id, publisher_id) REFERENCES members(room_id, channel_id, id),
    FOREIGN KEY(room_id, channel_id, reply_to_message_id) REFERENCES messages(room_id, channel_id, id)
);

INSERT INTO messages_new (
    id,
    room_id,
    channel_id,
    sender_channel_id,
    publisher_id,
    reply_to_message_id,
    seq,
    publication_id,
    content,
    capabilities,
    created_at,
    updated_at,
    is_deleted,
    deleted_at
)
SELECT
    id,
    room_id,
    channel_id,
    channel_id,
    publisher_id,
    reply_to_message_id,
    seq,
    publication_id,
    content,
    capabilities,
    created_at,
    updated_at,
    is_deleted,
    deleted_at
FROM messages
ORDER BY rowid ASC;

DROP TABLE messages;
ALTER TABLE messages_new RENAME TO messages;

CREATE UNIQUE INDEX messages_publication
    ON messages(room_id, channel_id, publisher_id, publication_id);
CREATE INDEX messages_sender_page
    ON messages(room_id, channel_id, publisher_id, seq);
CREATE INDEX IF NOT EXISTS messages_active_channel_seq
    ON messages(room_id, channel_id, seq)
    WHERE is_deleted = 0;
