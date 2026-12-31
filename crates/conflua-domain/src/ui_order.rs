use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::domain_error::DomainError;

pub const UI_ORDER_VERSION: u32 = 1;
pub const MAX_ORDER_ITEMS: usize = 2000;
pub const MAX_ORDER_SCOPES: usize = 1000;
pub const MAX_ITEM_LENGTH: usize = 256;
pub const MAX_SCOPE_KEY_LENGTH: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiOrder {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub rooms: Vec<String>,
    #[serde(default)]
    pub collapsed_rooms: Vec<String>,
    #[serde(default)]
    pub channels: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub member_trees: BTreeMap<String, Vec<String>>,
}

fn default_version() -> u32 {
    UI_ORDER_VERSION
}

impl Default for UiOrder {
    fn default() -> Self {
        Self {
            version: UI_ORDER_VERSION,
            rooms: Vec::new(),
            collapsed_rooms: Vec::new(),
            channels: BTreeMap::new(),
            member_trees: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpdateUiOrder {
    pub rooms: Option<Vec<String>>,
    pub collapsed_rooms: Option<Vec<String>>,
    pub channels: Option<BTreeMap<String, Option<Vec<String>>>>,
    pub member_trees: Option<BTreeMap<String, Option<Vec<String>>>>,
}

fn ui_order_validation_err() -> DomainError {
    DomainError::invalid_input("validation_error", "Validation error")
}

fn validate_id_list(items: Vec<String>) -> Result<Vec<String>, DomainError> {
    if items.len() > MAX_ORDER_ITEMS {
        return Err(ui_order_validation_err());
    }
    let mut seen = HashSet::with_capacity(items.len());
    let mut out = Vec::with_capacity(items.len());
    for raw in items {
        if has_control_chars(&raw) {
            return Err(ui_order_validation_err());
        }
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.chars().count() > MAX_ITEM_LENGTH {
            return Err(ui_order_validation_err());
        }
        if seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    Ok(out)
}

fn validate_order_map_patch(
    map: BTreeMap<String, Option<Vec<String>>>,
) -> Result<BTreeMap<String, Option<Vec<String>>>, DomainError> {
    if map.len() > MAX_ORDER_SCOPES {
        return Err(ui_order_validation_err());
    }
    let mut out = BTreeMap::new();
    for (raw_key, maybe_items) in map {
        if has_control_chars(&raw_key) {
            return Err(ui_order_validation_err());
        }
        let key = raw_key.trim();
        if key.is_empty() || key.chars().count() > MAX_SCOPE_KEY_LENGTH {
            return Err(ui_order_validation_err());
        }
        let normalized_val = match maybe_items {
            Some(items) => Some(validate_id_list(items)?),
            None => None,
        };
        out.insert(key.to_string(), normalized_val);
    }
    Ok(out)
}

impl UpdateUiOrder {
    pub fn is_empty(&self) -> bool {
        self.rooms.is_none()
            && self.collapsed_rooms.is_none()
            && self.channels.is_none()
            && self.member_trees.is_none()
    }

    pub fn validate_and_normalize(self) -> Result<Self, DomainError> {
        if self.is_empty() {
            return Err(ui_order_validation_err());
        }
        Ok(Self {
            rooms: match self.rooms {
                Some(items) => Some(validate_id_list(items)?),
                None => None,
            },
            collapsed_rooms: match self.collapsed_rooms {
                Some(items) => Some(validate_id_list(items)?),
                None => None,
            },
            channels: match self.channels {
                Some(map) => Some(validate_order_map_patch(map)?),
                None => None,
            },
            member_trees: match self.member_trees {
                Some(map) => Some(validate_order_map_patch(map)?),
                None => None,
            },
        })
    }
}

fn has_control_chars(s: &str) -> bool {
    s.chars().any(|c| (c as u32) < 32)
}

fn sanitize_id_list(raw: Option<&Value>) -> Vec<String> {
    let Some(items) = raw.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut cleaned = Vec::new();
    let mut seen = HashSet::new();
    for val in items {
        let Some(s) = val.as_str() else { continue };
        if has_control_chars(s) {
            continue;
        }
        let item = s.trim();
        if item.is_empty() || item.chars().count() > MAX_ITEM_LENGTH {
            continue;
        }
        if seen.insert(item.to_string()) {
            cleaned.push(item.to_string());
            if cleaned.len() >= MAX_ORDER_ITEMS {
                break;
            }
        }
    }
    cleaned
}

fn sanitize_order_map(raw: Option<&Value>) -> BTreeMap<String, Vec<String>> {
    let Some(obj) = raw.and_then(Value::as_object) else {
        return BTreeMap::new();
    };
    let mut cleaned = BTreeMap::new();
    for (raw_key, raw_vals) in obj {
        if has_control_chars(raw_key) {
            continue;
        }
        let key = raw_key.trim();
        if key.is_empty() || key.chars().count() > MAX_SCOPE_KEY_LENGTH {
            continue;
        }
        let values = sanitize_id_list(Some(raw_vals));
        if values.is_empty() {
            continue;
        }
        cleaned.insert(key.to_string(), values);
        if cleaned.len() >= MAX_ORDER_SCOPES {
            break;
        }
    }
    cleaned
}

/// Leniently parse a persisted `ui-order.json` payload, dropping malformed entries.
pub fn parse_stored_ui_order(raw: &Map<String, Value>) -> UiOrder {
    let collapsed = raw
        .get("collapsedRooms")
        .or_else(|| raw.get("collapsed_rooms"));
    let member_trees = raw.get("memberTrees").or_else(|| raw.get("member_trees"));
    UiOrder {
        version: UI_ORDER_VERSION,
        rooms: sanitize_id_list(raw.get("rooms")),
        collapsed_rooms: sanitize_id_list(collapsed),
        channels: sanitize_order_map(raw.get("channels")),
        member_trees: sanitize_order_map(member_trees),
    }
}

pub fn merge_order_map(
    existing: &BTreeMap<String, Vec<String>>,
    patch: Option<&BTreeMap<String, Option<Vec<String>>>>,
) -> BTreeMap<String, Vec<String>> {
    let mut merged = existing.clone();
    if let Some(updates) = patch {
        for (key, vals) in updates {
            merged.remove(key);
            if let Some(list) = vals {
                if !list.is_empty() {
                    merged.insert(key.clone(), list.clone());
                }
            }
        }
    }
    while merged.len() > MAX_ORDER_SCOPES {
        if let Some(first) = merged.keys().next().cloned() {
            merged.remove(&first);
        } else {
            break;
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_ui_order_leniently_and_deduplicates() {
        let raw = json!({
            "rooms": ["r1", " r1 ", "r2", 42, "bad\nkey"],
            "collapsed_rooms": ["r2"],
            "channels": {
                "r1": ["c1", "c2", "c1"],
                "empty": []
            },
            "memberTrees": {
                "c1": ["m1"]
            }
        });
        let order = parse_stored_ui_order(raw.as_object().unwrap());
        assert_eq!(order.version, UI_ORDER_VERSION);
        assert_eq!(order.rooms, vec!["r1", "r2"]);
        assert_eq!(order.collapsed_rooms, vec!["r2"]);
        assert_eq!(
            order.channels.get("r1"),
            Some(&vec!["c1".into(), "c2".into()])
        );
        assert!(!order.channels.contains_key("empty"));
        assert_eq!(order.member_trees.get("c1"), Some(&vec!["m1".into()]));
    }
}
