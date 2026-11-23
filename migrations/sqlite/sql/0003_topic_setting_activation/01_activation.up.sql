ALTER TABLE topic_settings ADD COLUMN is_active BOOLEAN NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1));

UPDATE topic_settings SET is_active = 0 WHERE topic_id IS NOT NULL;
