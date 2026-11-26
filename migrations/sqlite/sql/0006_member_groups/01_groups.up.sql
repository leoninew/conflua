CREATE TABLE member_groups (
    id TEXT NOT NULL,
    room_id TEXT NOT NULL REFERENCES rooms(id),
    channel_id TEXT NOT NULL,
    name TEXT NOT NULL,
    parent_group_id TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%f', 'now') || '000+00:00'),
    updated_at TEXT,
    is_deleted BOOLEAN NOT NULL DEFAULT 0 CHECK(is_deleted IN (0, 1)),
    deleted_at TEXT,
    PRIMARY KEY(room_id, id, channel_id),
    FOREIGN KEY(room_id, channel_id) REFERENCES channels(room_id, id),
    FOREIGN KEY(room_id, channel_id, parent_group_id)
        REFERENCES member_groups(room_id, channel_id, id)
);
CREATE INDEX member_groups_parent ON member_groups(room_id, channel_id, parent_group_id);
CREATE UNIQUE INDEX member_groups_active_root_name
    ON member_groups(room_id, channel_id, name)
    WHERE is_deleted = 0 AND parent_group_id IS NULL;
CREATE UNIQUE INDEX member_groups_active_child_name
    ON member_groups(room_id, channel_id, parent_group_id, name)
    WHERE is_deleted = 0 AND parent_group_id IS NOT NULL;

ALTER TABLE members ADD COLUMN group_id TEXT;
CREATE INDEX members_group ON members(room_id, channel_id, group_id);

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
    FOREIGN KEY(room_id, channel_id, message_id)
        REFERENCES messages(room_id, channel_id, id),
    FOREIGN KEY(room_id, channel_id, group_id)
        REFERENCES member_groups(room_id, channel_id, id)
);
CREATE INDEX message_group_mentions_group
    ON message_group_mentions(room_id, group_id, message_id);
