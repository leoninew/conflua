ALTER TABLE members
    ADD COLUMN hosting_mode TEXT NOT NULL DEFAULT 'managed'
    CHECK (hosting_mode IN ('managed', 'external'));

ALTER TABLE members
    ADD COLUMN last_external_seen_at TIMESTAMPTZ;

ALTER TABLE deliveries
    ADD COLUMN delivery_mode TEXT NOT NULL DEFAULT 'push'
    CHECK (delivery_mode IN ('push', 'pull'));

CREATE INDEX deliveries_pull_inbox
    ON deliveries(room_id, channel_id, target_member_id, status)
    WHERE NOT is_deleted AND delivery_mode = 'pull';
