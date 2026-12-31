use std::path::{Path, PathBuf};
use std::sync::Mutex;

use conflua_domain::domain_error::DomainError;
use conflua_domain::ui_order::{
    merge_order_map, parse_stored_ui_order, UiOrder, UpdateUiOrder, UI_ORDER_VERSION,
};
use serde_json::Value;

use super::atomic_write_bytes;

/// Thread-safe `ui-order.json` store with lenient parsing and bounded scope eviction.
pub struct UiOrderStore {
    path: PathBuf,
    lock: Mutex<()>,
}

impl UiOrderStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            lock: Mutex::new(()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Result<UiOrder, DomainError> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.load_unlocked()
    }

    pub fn update(&self, patch: UpdateUiOrder) -> Result<UiOrder, DomainError> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let stored = self.load_unlocked()?;
        let merged = UiOrder {
            version: UI_ORDER_VERSION,
            rooms: patch.rooms.unwrap_or(stored.rooms),
            collapsed_rooms: patch.collapsed_rooms.unwrap_or(stored.collapsed_rooms),
            channels: merge_order_map(&stored.channels, patch.channels.as_ref()),
            member_trees: merge_order_map(&stored.member_trees, patch.member_trees.as_ref()),
        };
        let mut serialized = serde_json::to_vec_pretty(&merged).map_err(|err| {
            DomainError::unavailable(
                "ui_order_save_failed",
                format!("Unable to serialize UI order: {err}"),
            )
        })?;
        serialized.push(b'\n');
        atomic_write_bytes(&self.path, &serialized, "ui_order_save_failed")?;
        Ok(merged)
    }

    fn load_unlocked(&self) -> Result<UiOrder, DomainError> {
        let raw = match std::fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(UiOrder::default());
            }
            Err(err) if err.kind() == std::io::ErrorKind::InvalidData => {
                tracing::warn!(path = %self.path.display(), "invalid UTF-8 in ui-order.json; using defaults");
                return Ok(UiOrder::default());
            }
            Err(err) => {
                return Err(DomainError::unavailable(
                    "ui_order_read_failed",
                    format!("Unable to read UI order: {err}"),
                ));
            }
        };

        let Ok(value) = serde_json::from_str::<Value>(&raw) else {
            tracing::warn!(path = %self.path.display(), "invalid JSON in ui-order.json; using defaults");
            return Ok(UiOrder::default());
        };
        let Some(obj) = value.as_object() else {
            return Ok(UiOrder::default());
        };
        Ok(parse_stored_ui_order(obj))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn saves_and_merges_ui_order() {
        let dir = tempfile::tempdir().unwrap();
        let store = UiOrderStore::new(dir.path().join("ui-order.json"));

        let mut ch = BTreeMap::new();
        ch.insert("r1".into(), Some(vec!["c1".into(), "c2".into()]));
        let saved = store
            .update(UpdateUiOrder {
                rooms: Some(vec!["r1".into(), "r2".into()]),
                channels: Some(ch),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(saved.rooms, vec!["r1", "r2"]);
        assert_eq!(
            saved.channels.get("r1"),
            Some(&vec!["c1".into(), "c2".into()])
        );

        let mut rm = BTreeMap::new();
        rm.insert("r1".into(), None);
        let cleared = store
            .update(UpdateUiOrder {
                channels: Some(rm),
                ..Default::default()
            })
            .unwrap();
        assert!(!cleared.channels.contains_key("r1"));
        assert_eq!(cleared.rooms, vec!["r1", "r2"]);
    }
}
