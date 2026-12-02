CREATE TABLE tasks (
    id TEXT NOT NULL,
    room_id TEXT NOT NULL REFERENCES rooms(id),
    channel_id TEXT NOT NULL,
    seq BIGINT NOT NULL CHECK(seq > 0),
    parent_task_id TEXT,
    title TEXT NOT NULL,
    description TEXT,
    status TEXT NOT NULL DEFAULT 'todo' CHECK(status IN ('todo', 'in_progress', 'blocked', 'done', 'cancelled')),
    assignee_member_id TEXT,
    created_by_member_id TEXT,
    note TEXT,
    source_message_seq BIGINT CHECK(source_message_seq > 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT statement_timestamp(),
    updated_at TIMESTAMPTZ,
    is_deleted BOOLEAN NOT NULL DEFAULT false,
    deleted_at TIMESTAMPTZ,
    PRIMARY KEY(room_id, id, channel_id),
    UNIQUE(room_id, channel_id, seq),
    FOREIGN KEY(room_id, channel_id) REFERENCES channels(room_id, id),
    FOREIGN KEY(room_id, channel_id, parent_task_id) REFERENCES tasks(room_id, channel_id, id),
    FOREIGN KEY(room_id, channel_id, assignee_member_id) REFERENCES members(room_id, channel_id, id),
    FOREIGN KEY(room_id, channel_id, created_by_member_id) REFERENCES members(room_id, channel_id, id)
);

CREATE TABLE task_dependencies (
    room_id TEXT NOT NULL,
    channel_id TEXT NOT NULL,
    task_id TEXT NOT NULL,
    depends_on_task_id TEXT NOT NULL,
    position INTEGER NOT NULL CHECK(position >= 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT statement_timestamp(),
    updated_at TIMESTAMPTZ,
    PRIMARY KEY(room_id, channel_id, task_id, depends_on_task_id),
    CHECK(task_id <> depends_on_task_id),
    FOREIGN KEY(room_id, channel_id, task_id) REFERENCES tasks(room_id, channel_id, id),
    FOREIGN KEY(room_id, channel_id, depends_on_task_id) REFERENCES tasks(room_id, channel_id, id)
);
CREATE INDEX task_dependencies_target ON task_dependencies(room_id, channel_id, depends_on_task_id);
