ALTER TABLE rooms ADD COLUMN IF NOT EXISTS room_kind TEXT NOT NULL DEFAULT 'project';

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        WHERE c.conname = 'rooms_room_kind_check'
          AND c.conrelid = 'rooms'::regclass
    ) THEN
        ALTER TABLE rooms
            ADD CONSTRAINT rooms_room_kind_check
            CHECK (room_kind IN ('project', 'direct'));
    END IF;
END $$;

CREATE UNIQUE INDEX IF NOT EXISTS rooms_single_active_direct
    ON rooms(room_kind)
    WHERE room_kind = 'direct' AND NOT is_deleted;
