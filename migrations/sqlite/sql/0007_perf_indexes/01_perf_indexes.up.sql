CREATE INDEX IF NOT EXISTS channels_id
    ON channels(id);

CREATE INDEX IF NOT EXISTS messages_active_channel_seq
    ON messages(room_id, channel_id, seq)
    WHERE is_deleted = 0;

CREATE INDEX IF NOT EXISTS deliveries_active_status_message
    ON deliveries(room_id, channel_id, status, message_id)
    WHERE is_deleted = 0;

CREATE INDEX IF NOT EXISTS room_events_channel_clear
    ON room_events(room_id, channel_id, event_id)
    WHERE kind = 'clear';
