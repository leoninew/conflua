-- Add non-null `sender_channel_id` (backfilled from `channel_id`) and repoint publisher FK
-- from `(room_id, channel_id, publisher_id)` to `(room_id, sender_channel_id, publisher_id)
-- REFERENCES members(room_id, channel_id, id)` within the active `search_path` schema.

ALTER TABLE messages ADD COLUMN IF NOT EXISTS sender_channel_id TEXT;

UPDATE messages
SET sender_channel_id = channel_id
WHERE sender_channel_id IS NULL;

ALTER TABLE messages ALTER COLUMN sender_channel_id SET NOT NULL;

DO $$
DECLARE
    fk RECORD;
BEGIN
    FOR fk IN
        SELECT c.conname
        FROM pg_constraint c
        WHERE c.contype = 'f'
          AND c.conrelid = 'messages'::regclass
          AND c.confrelid = 'members'::regclass
          AND (
              SELECT array_agg(a.attname::text ORDER BY a.attname::text)
              FROM unnest(c.conkey) AS u(attnum)
              JOIN pg_attribute a
                ON a.attrelid = c.conrelid AND a.attnum = u.attnum
          ) = ARRAY['channel_id', 'publisher_id', 'room_id']::text[]
    LOOP
        EXECUTE format('ALTER TABLE messages DROP CONSTRAINT %I', fk.conname);
    END LOOP;

    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        WHERE c.contype = 'f'
          AND c.conrelid = 'messages'::regclass
          AND c.confrelid = 'members'::regclass
          AND (
              SELECT array_agg(a.attname::text ORDER BY u.ord)
              FROM unnest(c.conkey) WITH ORDINALITY AS u(attnum, ord)
              JOIN pg_attribute a
                ON a.attrelid = c.conrelid AND a.attnum = u.attnum
          ) = ARRAY['room_id', 'sender_channel_id', 'publisher_id']::text[]
    ) THEN
        ALTER TABLE messages
            ADD CONSTRAINT messages_sender_member_fkey
            FOREIGN KEY (room_id, sender_channel_id, publisher_id)
            REFERENCES members(room_id, channel_id, id);
    END IF;
END $$;
