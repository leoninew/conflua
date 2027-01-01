ALTER TABLE rooms ADD COLUMN room_kind TEXT NOT NULL DEFAULT 'project' CHECK(room_kind IN ('project', 'direct'));
CREATE UNIQUE INDEX IF NOT EXISTS rooms_single_active_direct
    ON rooms(room_kind)
    WHERE room_kind = 'direct' AND is_deleted = 0;
