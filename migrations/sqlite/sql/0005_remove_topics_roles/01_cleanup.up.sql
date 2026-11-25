CREATE TEMP TABLE retained_context_messages AS SELECT * FROM member_context_messages;
DROP TABLE member_context_messages;
ALTER TABLE member_context_queries RENAME TO old_context_queries;

CREATE TABLE member_context_queries (
    id TEXT PRIMARY KEY NOT NULL,
    room_id TEXT NOT NULL, channel_id TEXT NOT NULL,
    member_id TEXT NOT NULL, message_id TEXT, keyword TEXT,
    before_seq INTEGER CHECK(before_seq >= 1), after_seq INTEGER CHECK(after_seq >= 0),
    page_limit INTEGER NOT NULL CHECK(page_limit BETWEEN 1 AND 200), provided_at TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f', 'now') || '000+00:00'), updated_at TEXT,
    UNIQUE(room_id, channel_id, id),
    FOREIGN KEY(room_id, channel_id, member_id) REFERENCES members(room_id, channel_id, id),
    FOREIGN KEY(room_id, channel_id, message_id) REFERENCES messages(room_id, channel_id, id)
);
INSERT INTO member_context_queries
SELECT id, room_id, channel_id, member_id, message_id, keyword, before_seq, after_seq,
       page_limit, provided_at, created_at, updated_at
FROM old_context_queries;
DROP TABLE old_context_queries;
CREATE INDEX member_context_queries_member ON member_context_queries(room_id, member_id);

CREATE TABLE member_context_messages (
    room_id TEXT NOT NULL, query_id TEXT NOT NULL, message_id TEXT NOT NULL,
    position INTEGER NOT NULL CHECK(position >= 0), channel_id TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f', 'now') || '000+00:00'), updated_at TEXT,
    PRIMARY KEY(room_id, query_id, message_id, channel_id),
    FOREIGN KEY(room_id, channel_id, query_id) REFERENCES member_context_queries(room_id, channel_id, id),
    FOREIGN KEY(room_id, channel_id, message_id) REFERENCES messages(room_id, channel_id, id)
);
INSERT INTO member_context_messages SELECT * FROM retained_context_messages;
DROP TABLE retained_context_messages;

UPDATE room_events SET kind = 'room', entity_id = room_id WHERE kind IN ('topic', 'position');
DROP TABLE member_topic_positions;
DROP TABLE message_topics;
DROP TABLE member_topics;
DROP TABLE topic_settings;
DROP TABLE topics;
DROP TABLE member_roles;
