ALTER TABLE member_roles ADD COLUMN is_active BOOLEAN NOT NULL DEFAULT 1 CHECK (is_active IN (0, 1));
