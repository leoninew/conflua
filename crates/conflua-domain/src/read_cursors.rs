use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::domain_error::DomainError;

pub const READ_CURSORS_VERSION: u32 = 1;
pub const MAX_READ_CURSOR_UPDATES: usize = 2000;
pub const MAX_READ_CURSOR_ROOMS: usize = 2000;
pub const MAX_READ_CURSOR_CHANNELS_PER_ROOM: usize = 2000;
pub const MAX_ID_LENGTH: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadCursors {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub initialized: bool,
    #[serde(default)]
    pub channels: BTreeMap<String, BTreeMap<String, i64>>,
}

fn default_version() -> u32 {
    READ_CURSORS_VERSION
}

impl Default for ReadCursors {
    fn default() -> Self {
        Self {
            version: READ_CURSORS_VERSION,
            initialized: false,
            channels: BTreeMap::new(),
        }
    }
}

impl ReadCursors {
    pub fn seen_seq(&self, room_id: &str, channel_id: &str) -> i64 {
        self.channels
            .get(room_id)
            .and_then(|room| room.get(channel_id))
            .copied()
            .unwrap_or(0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReadCursorUpdate {
    #[serde(alias = "room_id")]
    pub room_id: String,
    #[serde(alias = "channel_id")]
    pub channel_id: String,
    #[serde(alias = "seen_seq")]
    pub seen_seq: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateReadCursors {
    pub cursors: Vec<ReadCursorUpdate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatedReadCursors {
    pub updated: Vec<ReadCursorUpdate>,
}

fn has_control_chars(s: &str) -> bool {
    s.chars().any(|c| (c as u32) < 32 || (c as u32) == 127)
}

fn validate_cursor_id(raw: &str) -> Result<String, DomainError> {
    if has_control_chars(raw) {
        return Err(DomainError::invalid_input(
            "validation_error",
            "Read cursor IDs cannot contain control characters",
        ));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > MAX_ID_LENGTH {
        return Err(DomainError::invalid_input(
            "validation_error",
            format!("Read cursor IDs must contain between 1 and {MAX_ID_LENGTH} characters"),
        ));
    }
    Ok(trimmed.to_string())
}

impl ReadCursorUpdate {
    pub fn validate_and_normalize(self) -> Result<Self, DomainError> {
        let room_id = validate_cursor_id(&self.room_id)?;
        let channel_id = validate_cursor_id(&self.channel_id)?;
        if self.seen_seq < 0 {
            return Err(DomainError::invalid_input(
                "validation_error",
                "Read cursor seenSeq must be a non-negative integer",
            ));
        }
        Ok(Self {
            room_id,
            channel_id,
            seen_seq: self.seen_seq,
        })
    }
}

impl UpdateReadCursors {
    pub fn validate_and_normalize(self) -> Result<Self, DomainError> {
        if self.cursors.is_empty() || self.cursors.len() > MAX_READ_CURSOR_UPDATES {
            return Err(DomainError::invalid_input(
                "validation_error",
                format!("Between 1 and {MAX_READ_CURSOR_UPDATES} read cursor updates are required"),
            ));
        }
        let mut normalized = Vec::with_capacity(self.cursors.len());
        for item in self.cursors {
            normalized.push(item.validate_and_normalize()?);
        }
        Ok(Self {
            cursors: normalized,
        })
    }
}

fn sanitize_channels(raw: Option<&Value>) -> BTreeMap<String, BTreeMap<String, i64>> {
    let Some(obj) = raw.and_then(Value::as_object) else {
        return BTreeMap::new();
    };
    let mut cleaned: BTreeMap<String, BTreeMap<String, i64>> = BTreeMap::new();
    for (raw_room_id, raw_room_channels) in obj {
        if has_control_chars(raw_room_id) {
            continue;
        }
        let room_id = raw_room_id.trim();
        if room_id.is_empty() || room_id.chars().count() > MAX_ID_LENGTH {
            continue;
        }
        let Some(room_obj) = raw_room_channels.as_object() else {
            continue;
        };
        if !cleaned.contains_key(room_id) && cleaned.len() >= MAX_READ_CURSOR_ROOMS {
            continue;
        }
        let mut room_channels = cleaned.remove(room_id).unwrap_or_default();
        for (raw_channel_id, raw_seq) in room_obj {
            if has_control_chars(raw_channel_id) {
                continue;
            }
            let channel_id = raw_channel_id.trim();
            if channel_id.is_empty() || channel_id.chars().count() > MAX_ID_LENGTH {
                continue;
            }
            let Some(seq) = raw_seq.as_i64() else {
                continue;
            };
            if seq < 0 {
                continue;
            }
            match room_channels.get_mut(channel_id) {
                Some(existing) => {
                    if seq > *existing {
                        *existing = seq;
                    }
                }
                None => {
                    if room_channels.len() >= MAX_READ_CURSOR_CHANNELS_PER_ROOM {
                        continue;
                    }
                    room_channels.insert(channel_id.to_string(), seq);
                }
            }
        }
        if !room_channels.is_empty() {
            cleaned.insert(room_id.to_string(), room_channels);
        }
    }
    cleaned
}

/// Leniently parse a persisted `read-cursors.json` payload, dropping malformed entries.
pub fn parse_stored_read_cursors(raw: &Map<String, Value>) -> ReadCursors {
    let initialized = raw
        .get("initialized")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    ReadCursors {
        version: READ_CURSORS_VERSION,
        initialized,
        channels: sanitize_channels(raw.get("channels")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_stored_read_cursors_leniently_and_filters_bad_entries() {
        let raw = json!({
            "version": 999,
            "initialized": true,
            "channels": {
                " room-a ": {
                    " ch-1 ": 10,
                    "ch-zero": 0,
                    "ch-bool-true": true,
                    "ch-bool-false": false,
                    "ch-negative": -1,
                    "ch-float": 3.5,
                    "ch-float-int": 3.0,
                    "ch-str": "12",
                    "ch-none": null,
                    "bad\nid": 5,
                    "bad\x7fid": 5,
                    "   ": 9
                },
                "room-empty": {
                    "ch-bad": true,
                    "ch-neg": -2
                },
                "room-bad-type": ["not-an-object"],
                "bad\nroom": {"ch-1": 2},
                "   ": {"ch-1": 2}
            },
            "extraUnknown": true
        });
        let parsed = parse_stored_read_cursors(raw.as_object().unwrap());
        assert_eq!(parsed.version, READ_CURSORS_VERSION);
        assert!(parsed.initialized);
        assert_eq!(parsed.channels.len(), 1);
        assert_eq!(parsed.seen_seq("room-a", "ch-1"), 10);
        assert_eq!(parsed.seen_seq("room-a", "ch-zero"), 0);
        assert_eq!(parsed.channels["room-a"].len(), 2);
        assert_eq!(parsed.seen_seq("missing", "c"), 0);
    }

    #[test]
    fn update_dto_accepts_camel_and_snake_case_and_trims_ids() {
        let raw = json!({
            "cursors": [
                {"roomId": " r1 ", "channelId": " c1 ", "seenSeq": 0},
                {"room_id": "r2", "channel_id": "c2", "seen_seq": 12}
            ]
        });
        let parsed: UpdateReadCursors = serde_json::from_value(raw).unwrap();
        let validated = parsed.validate_and_normalize().unwrap();
        assert_eq!(
            validated.cursors,
            vec![
                ReadCursorUpdate {
                    room_id: "r1".into(),
                    channel_id: "c1".into(),
                    seen_seq: 0,
                },
                ReadCursorUpdate {
                    room_id: "r2".into(),
                    channel_id: "c2".into(),
                    seen_seq: 12,
                },
            ]
        );
    }

    #[test]
    fn update_dto_rejects_invalid_types_unknown_fields_and_bounds() {
        let too_long = "a".repeat(MAX_ID_LENGTH + 1);
        let too_many: Vec<Value> = (0..=MAX_READ_CURSOR_UPDATES)
            .map(|i| json!({"roomId": "r1", "channelId": format!("c{i}"), "seenSeq": 1}))
            .collect();

        // Rejected during serde deserialization (strict types & deny_unknown_fields)
        for bad_serde in [
            json!({}),
            json!({"cursors": null}),
            json!({"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": 1}], "extra": true}),
            json!({"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": 1, "extra": true}]}),
            json!({"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": true}]}),
            json!({"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": false}]}),
            json!({"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": "12"}]}),
            json!({"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": 12.0}]}),
            json!({"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": 12.5}]}),
            json!({"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": null}]}),
        ] {
            assert!(
                serde_json::from_value::<UpdateReadCursors>(bad_serde.clone()).is_err(),
                "expected serde error for {bad_serde}"
            );
        }

        // Rejected during validate_and_normalize
        for bad_val in [
            json!({"cursors": []}),
            json!({"cursors": [{"roomId": "", "channelId": "c1", "seenSeq": 1}]}),
            json!({"cursors": [{"roomId": "   ", "channelId": "c1", "seenSeq": 1}]}),
            json!({"cursors": [{"roomId": "r1", "channelId": "   ", "seenSeq": 1}]}),
            json!({"cursors": [{"roomId": too_long, "channelId": "c1", "seenSeq": 1}]}),
            json!({"cursors": [{"roomId": "r1", "channelId": too_long, "seenSeq": 1}]}),
            json!({"cursors": [{"roomId": "bad\nroom", "channelId": "c1", "seenSeq": 1}]}),
            json!({"cursors": [{"roomId": "\tr1", "channelId": "c1", "seenSeq": 1}]}),
            json!({"cursors": [{"roomId": "r1", "channelId": "bad\x00ch", "seenSeq": 1}]}),
            json!({"cursors": [{"roomId": "r1", "channelId": "bad\x7fch", "seenSeq": 1}]}),
            json!({"cursors": [{"roomId": "r1", "channelId": "c1", "seenSeq": -1}]}),
            json!({"cursors": too_many}),
        ] {
            let parsed: UpdateReadCursors = serde_json::from_value(bad_val.clone()).unwrap();
            let err = parsed.validate_and_normalize().unwrap_err();
            assert_eq!(err.code, "validation_error", "for {bad_val}");
            assert_eq!(err.http_status(), 422);
        }
    }
}
