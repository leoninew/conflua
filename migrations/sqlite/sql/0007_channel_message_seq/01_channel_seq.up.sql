CREATE TEMP TABLE retained_context_messages AS SELECT * FROM member_context_messages;
DROP TABLE member_context_messages;

CREATE TEMP TABLE retained_context_queries AS SELECT * FROM member_context_queries;
DROP TABLE member_context_queries;

CREATE TEMP TABLE retained_deliveries AS SELECT * FROM deliveries;
DROP TABLE deliveries;

CREATE TEMP TABLE retained_message_recipients AS SELECT * FROM message_recipients;
DROP TABLE message_recipients;

CREATE TEMP TABLE retained_message_group_mentions AS SELECT * FROM message_group_mentions;
DROP TABLE message_group_mentions;

CREATE TEMP TABLE retained_message_mentions AS SELECT * FROM message_mentions;
DROP TABLE message_mentions;

CREATE TEMP TABLE retained_messages AS SELECT * FROM messages;
DROP TABLE messages;

CREATE TABLE messages (
    id TEXT NOT NULL,
    room_id TEXT NOT NULL REFERENCES rooms(id),
    channel_id TEXT NOT NULL,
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
    FOREIGN KEY(room_id, channel_id, publisher_id) REFERENCES members(room_id, channel_id, id),
    FOREIGN KEY(room_id, channel_id, reply_to_message_id) REFERENCES messages(room_id, channel_id, id)
);
INSERT INTO messages (
    id, room_id, channel_id, publisher_id, reply_to_message_id, seq, publication_id,
    content, capabilities, created_at, updated_at, is_deleted, deleted_at
)
SELECT
    id, room_id, channel_id, publisher_id, reply_to_message_id, seq, publication_id,
    content, capabilities, created_at, updated_at, is_deleted, deleted_at
FROM retained_messages
ORDER BY room_id, channel_id, seq;
DROP TABLE retained_messages;
CREATE UNIQUE INDEX messages_publication
    ON messages(room_id, channel_id, publisher_id, publication_id);
CREATE INDEX messages_sender_page
    ON messages(room_id, channel_id, publisher_id, seq);

CREATE TABLE message_mentions (
    room_id TEXT NOT NULL,
    message_id TEXT NOT NULL,
    member_id TEXT NOT NULL,
    position INTEGER NOT NULL CHECK(position >= 0),
    channel_id TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f', 'now') || '000+00:00'),
    updated_at TEXT,
    PRIMARY KEY(room_id, message_id, member_id, channel_id),
    FOREIGN KEY(room_id, channel_id, message_id) REFERENCES messages(room_id, channel_id, id),
    FOREIGN KEY(room_id, channel_id, member_id) REFERENCES members(room_id, channel_id, id)
);
INSERT INTO message_mentions SELECT * FROM retained_message_mentions;
DROP TABLE retained_message_mentions;
CREATE INDEX message_mentions_member ON message_mentions(room_id, member_id, message_id);

CREATE TABLE message_group_mentions (
    room_id TEXT NOT NULL,
    message_id TEXT NOT NULL,
    group_id TEXT NOT NULL,
    position INTEGER NOT NULL CHECK(position >= 0),
    group_name TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f', 'now') || '000+00:00'),
    updated_at TEXT,
    PRIMARY KEY(room_id, message_id, group_id, channel_id),
    FOREIGN KEY(room_id, channel_id, message_id) REFERENCES messages(room_id, channel_id, id),
    FOREIGN KEY(room_id, channel_id, group_id) REFERENCES member_groups(room_id, channel_id, id)
);
INSERT INTO message_group_mentions SELECT * FROM retained_message_group_mentions;
DROP TABLE retained_message_group_mentions;
CREATE INDEX message_group_mentions_group
    ON message_group_mentions(room_id, group_id, message_id);

CREATE TABLE message_recipients (
    room_id TEXT NOT NULL,
    message_id TEXT NOT NULL,
    member_id TEXT NOT NULL,
    position INTEGER NOT NULL CHECK(position >= 0),
    channel_id TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f', 'now') || '000+00:00'),
    updated_at TEXT,
    PRIMARY KEY(room_id, message_id, member_id, channel_id),
    FOREIGN KEY(room_id, channel_id, message_id) REFERENCES messages(room_id, channel_id, id),
    FOREIGN KEY(room_id, channel_id, member_id) REFERENCES members(room_id, channel_id, id)
);
INSERT INTO message_recipients SELECT * FROM retained_message_recipients;
DROP TABLE retained_message_recipients;
CREATE INDEX message_recipients_member ON message_recipients(room_id, member_id, message_id);

CREATE TABLE deliveries (
    id TEXT NOT NULL,
    room_id TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    message_id TEXT NOT NULL,
    target_member_id TEXT NOT NULL,
    target_session_id TEXT NOT NULL,
    client_message_id TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('pending', 'submitting', 'queued', 'received', 'rejected', 'unknown')),
    queued_at TEXT,
    received_at TEXT,
    received_item_id TEXT,
    received_turn_id TEXT,
    activation_attempted_at TEXT,
    note TEXT,
    queued_submission_id TEXT,
    receipt_metadata TEXT,
    submission_method TEXT CHECK(submission_method IN ('queue', 'steer')),
    steered_turn_id TEXT,
    error TEXT,
    attempt_count INTEGER NOT NULL DEFAULT 0,
    next_attempt_at TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f', 'now') || '000+00:00'),
    updated_at TEXT,
    is_deleted BOOLEAN NOT NULL DEFAULT 0 CHECK(is_deleted IN (0, 1)),
    deleted_at TEXT,
    PRIMARY KEY(room_id, id, channel_id),
    UNIQUE(room_id, channel_id, message_id, target_member_id),
    FOREIGN KEY(room_id, channel_id, message_id) REFERENCES messages(room_id, channel_id, id),
    FOREIGN KEY(room_id, channel_id, target_member_id) REFERENCES members(room_id, channel_id, id),
    FOREIGN KEY(room_id, target_session_id) REFERENCES sessions(room_id, id)
);
INSERT INTO deliveries SELECT * FROM retained_deliveries;
DROP TABLE retained_deliveries;
CREATE UNIQUE INDEX deliveries_client ON deliveries(target_session_id, client_message_id);
CREATE INDEX deliveries_dispatch ON deliveries(status, target_session_id);

CREATE TABLE member_context_queries (
    id TEXT PRIMARY KEY NOT NULL,
    room_id TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    member_id TEXT NOT NULL,
    message_id TEXT,
    keyword TEXT,
    before_seq INTEGER CHECK(before_seq >= 1),
    after_seq INTEGER CHECK(after_seq >= 0),
    page_limit INTEGER NOT NULL CHECK(page_limit BETWEEN 1 AND 200),
    provided_at TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f', 'now') || '000+00:00'),
    updated_at TEXT,
    UNIQUE(room_id, channel_id, id),
    FOREIGN KEY(room_id, channel_id, member_id) REFERENCES members(room_id, channel_id, id),
    FOREIGN KEY(room_id, channel_id, message_id) REFERENCES messages(room_id, channel_id, id)
);
INSERT INTO member_context_queries SELECT * FROM retained_context_queries;
DROP TABLE retained_context_queries;
CREATE INDEX member_context_queries_member ON member_context_queries(room_id, member_id);

CREATE TABLE member_context_messages (
    room_id TEXT NOT NULL,
    query_id TEXT NOT NULL,
    message_id TEXT NOT NULL,
    position INTEGER NOT NULL CHECK(position >= 0),
    channel_id TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f', 'now') || '000+00:00'),
    updated_at TEXT,
    PRIMARY KEY(room_id, query_id, message_id, channel_id),
    FOREIGN KEY(room_id, channel_id, query_id) REFERENCES member_context_queries(room_id, channel_id, id),
    FOREIGN KEY(room_id, channel_id, message_id) REFERENCES messages(room_id, channel_id, id)
);
INSERT INTO member_context_messages SELECT * FROM retained_context_messages;
DROP TABLE retained_context_messages;

UPDATE members
SET name = '用户', initials = '用户'
WHERE kind = 'human' AND name = '你';
