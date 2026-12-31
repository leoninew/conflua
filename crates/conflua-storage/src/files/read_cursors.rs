use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use conflua_domain::domain_error::DomainError;
use conflua_domain::read_cursors::{
    parse_stored_read_cursors, ReadCursorUpdate, ReadCursors, UpdateReadCursors,
    UpdatedReadCursors, MAX_READ_CURSOR_CHANNELS_PER_ROOM, MAX_READ_CURSOR_ROOMS,
    READ_CURSORS_VERSION,
};
use serde_json::Value;

use super::{atomic_write_bytes, read_file_stamp, FileStamp};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadCursorsLoadState {
    Missing,
    Corrupt,
    Valid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadCursorsSnapshot {
    pub cursors: ReadCursors,
    pub state: ReadCursorsLoadState,
    pub degraded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelMessageHeadWithSeen {
    pub room_id: String,
    pub channel_id: String,
    pub latest_seq: i64,
    pub seen_seq: i64,
}

fn set_cursor_if_greater(
    channels: &mut BTreeMap<String, BTreeMap<String, i64>>,
    room_id: &str,
    channel_id: &str,
    seen_seq: i64,
) -> bool {
    let existing_seq = channels
        .get(room_id)
        .and_then(|room| room.get(channel_id))
        .copied()
        .unwrap_or(0);
    if seen_seq <= existing_seq {
        return false;
    }
    let room_map = channels.entry(room_id.to_string()).or_default();
    room_map.insert(channel_id.to_string(), seen_seq);
    while room_map.len() > MAX_READ_CURSOR_CHANNELS_PER_ROOM {
        if let Some(first) = room_map.keys().next().cloned() {
            if first == channel_id {
                if let Some(last) = room_map.keys().next_back().cloned() {
                    room_map.remove(&last);
                } else {
                    break;
                }
            } else {
                room_map.remove(&first);
            }
        } else {
            break;
        }
    }
    while channels.len() > MAX_READ_CURSOR_ROOMS {
        if let Some(first) = channels.keys().next().cloned() {
            if first == room_id {
                if let Some(last) = channels.keys().next_back().cloned() {
                    channels.remove(&last);
                } else {
                    break;
                }
            } else {
                channels.remove(&first);
            }
        } else {
            break;
        }
    }
    true
}

#[derive(Debug, Clone)]
struct CachedReadCursors {
    stamp: FileStamp,
    state: ReadCursorsLoadState,
    cursors: Arc<ReadCursors>,
}

/// Thread-safe `read-cursors.json` store with write-through in-memory caching,
/// atomic writes, monotonic merges, and non-destructive degradation on corrupt files.
pub struct ReadCursorsStore {
    path: PathBuf,
    cache: Mutex<Option<CachedReadCursors>>,
}

impl ReadCursorsStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            cache: Mutex::new(None),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Result<ReadCursors, DomainError> {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let (_state, cursors) = self.load_state_unlocked(&mut cache)?;
        Ok((*cursors).clone())
    }

    pub fn load_cached(&self) -> Result<Arc<ReadCursors>, DomainError> {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let (_state, cursors) = self.load_state_unlocked(&mut cache)?;
        Ok(cursors)
    }

    pub fn ensure_initialized(
        &self,
        heads: &[(String, String, i64)],
    ) -> Result<ReadCursorsSnapshot, DomainError> {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let (state, cursors, degraded) =
            self.ensure_initialized_cached_unlocked(&mut cache, heads)?;
        Ok(ReadCursorsSnapshot {
            cursors: (*cursors).clone(),
            state,
            degraded,
        })
    }

    pub fn attach_seen_seqs(
        &self,
        heads: &[(String, String, i64)],
    ) -> Result<Vec<ChannelMessageHeadWithSeen>, DomainError> {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let (_state, cursors, degraded) =
            self.ensure_initialized_cached_unlocked(&mut cache, heads)?;
        Ok(heads
            .iter()
            .map(|(room_id, channel_id, latest_seq)| {
                let stored_seen = cursors.seen_seq(room_id, channel_id);
                let seen_seq = if degraded {
                    stored_seen.max(*latest_seq)
                } else {
                    stored_seen
                };
                ChannelMessageHeadWithSeen {
                    room_id: room_id.clone(),
                    channel_id: channel_id.clone(),
                    latest_seq: *latest_seq,
                    seen_seq,
                }
            })
            .collect())
    }

    fn ensure_initialized_cached_unlocked(
        &self,
        cache: &mut Option<CachedReadCursors>,
        heads: &[(String, String, i64)],
    ) -> Result<(ReadCursorsLoadState, Arc<ReadCursors>, bool), DomainError> {
        let (state, stored) = self.load_state_unlocked(cache)?;
        if state == ReadCursorsLoadState::Corrupt {
            return Ok((state, stored, true));
        }
        if stored.initialized {
            return Ok((state, stored, false));
        }

        let mut merged_channels = stored.channels.clone();
        for (room_id, channel_id, latest_seq) in heads {
            if *latest_seq <= 0 {
                continue;
            }
            set_cursor_if_greater(&mut merged_channels, room_id, channel_id, *latest_seq);
        }
        let initialized = Arc::new(ReadCursors {
            version: READ_CURSORS_VERSION,
            initialized: true,
            channels: merged_channels,
        });
        if let Err(err) = self.save_unlocked(cache, Arc::clone(&initialized)) {
            tracing::warn!(
                path = %self.path.display(),
                error = %err,
                "Unable to save initial read cursors; degrading to latestSeq"
            );
            return Ok((state, initialized, true));
        }
        Ok((ReadCursorsLoadState::Valid, initialized, false))
    }

    pub fn update(&self, patch: UpdateReadCursors) -> Result<UpdatedReadCursors, DomainError> {
        let normalized = patch.validate_and_normalize()?;
        let mut order: Vec<(String, String)> = Vec::new();
        let mut aggregated: HashMap<(String, String), i64> = HashMap::new();
        for item in normalized.cursors {
            let key = (item.room_id, item.channel_id);
            match aggregated.get_mut(&key) {
                Some(previous) => {
                    if item.seen_seq > *previous {
                        *previous = item.seen_seq;
                    }
                }
                None => {
                    order.push(key.clone());
                    aggregated.insert(key, item.seen_seq);
                }
            }
        }

        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let (_state, stored) = self.load_state_unlocked(&mut cache)?;
        let mut merged_channels = stored.channels.clone();
        let mut changed = !stored.initialized;
        let mut updated = Vec::with_capacity(order.len());
        for (room_id, channel_id) in order {
            let incoming_seq = aggregated
                .get(&(room_id.clone(), channel_id.clone()))
                .copied()
                .unwrap_or(0);
            let existing_seq = merged_channels
                .get(&room_id)
                .and_then(|room| room.get(&channel_id))
                .copied()
                .unwrap_or(0);
            let effective_seq = existing_seq.max(incoming_seq);
            if effective_seq > existing_seq {
                set_cursor_if_greater(&mut merged_channels, &room_id, &channel_id, effective_seq);
                changed = true;
            }
            updated.push(ReadCursorUpdate {
                room_id,
                channel_id,
                seen_seq: effective_seq,
            });
        }
        if changed {
            let next = Arc::new(ReadCursors {
                version: READ_CURSORS_VERSION,
                initialized: true,
                channels: merged_channels,
            });
            self.save_unlocked(&mut cache, next)?;
        }
        Ok(UpdatedReadCursors { updated })
    }

    fn load_state_unlocked(
        &self,
        cache: &mut Option<CachedReadCursors>,
    ) -> Result<(ReadCursorsLoadState, Arc<ReadCursors>), DomainError> {
        let stamp_opt = read_file_stamp(&self.path).ok();
        if let (Some(stamp), Some(cached)) = (stamp_opt, cache.as_ref()) {
            if cached.stamp == stamp {
                return Ok((cached.state, Arc::clone(&cached.cursors)));
            }
        }

        let raw = match std::fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                let cursors = Arc::new(ReadCursors::default());
                *cache = Some(CachedReadCursors {
                    stamp: FileStamp::Missing,
                    state: ReadCursorsLoadState::Missing,
                    cursors: Arc::clone(&cursors),
                });
                return Ok((ReadCursorsLoadState::Missing, cursors));
            }
            Err(err) if err.kind() == std::io::ErrorKind::InvalidData => {
                tracing::warn!(
                    path = %self.path.display(),
                    "invalid UTF-8 in read-cursors.json; falling back without overwriting"
                );
                let cursors = Arc::new(ReadCursors::default());
                if let Some(stamp) = read_file_stamp(&self.path).ok().or(stamp_opt) {
                    *cache = Some(CachedReadCursors {
                        stamp,
                        state: ReadCursorsLoadState::Corrupt,
                        cursors: Arc::clone(&cursors),
                    });
                }
                return Ok((ReadCursorsLoadState::Corrupt, cursors));
            }
            Err(err) => {
                *cache = None;
                return Err(DomainError::unavailable(
                    "read_cursors_read_failed",
                    format!("Unable to read read cursors: {err}"),
                ));
            }
        };

        let (state, cursors) = match serde_json::from_str::<Value>(&raw) {
            Ok(value) => match value.as_object() {
                Some(obj) => (
                    ReadCursorsLoadState::Valid,
                    Arc::new(parse_stored_read_cursors(obj)),
                ),
                None => {
                    tracing::warn!(
                        path = %self.path.display(),
                        "invalid root payload in read-cursors.json; falling back without overwriting"
                    );
                    (
                        ReadCursorsLoadState::Corrupt,
                        Arc::new(ReadCursors::default()),
                    )
                }
            },
            Err(_) => {
                tracing::warn!(
                    path = %self.path.display(),
                    "invalid JSON in read-cursors.json; falling back without overwriting"
                );
                (
                    ReadCursorsLoadState::Corrupt,
                    Arc::new(ReadCursors::default()),
                )
            }
        };

        if let Some(stamp) = read_file_stamp(&self.path).ok().or(stamp_opt) {
            *cache = Some(CachedReadCursors {
                stamp,
                state,
                cursors: Arc::clone(&cursors),
            });
        } else {
            *cache = None;
        }
        Ok((state, cursors))
    }

    fn save_unlocked(
        &self,
        cache: &mut Option<CachedReadCursors>,
        cursors: Arc<ReadCursors>,
    ) -> Result<(), DomainError> {
        let mut serialized = serde_json::to_vec_pretty(cursors.as_ref()).map_err(|err| {
            DomainError::unavailable(
                "read_cursors_save_failed",
                format!("Unable to serialize read cursors: {err}"),
            )
        })?;
        serialized.push(b'\n');
        atomic_write_bytes(&self.path, &serialized, "read_cursors_save_failed")?;
        if let Ok(stamp) = read_file_stamp(&self.path) {
            *cache = Some(CachedReadCursors {
                stamp,
                state: ReadCursorsLoadState::Valid,
                cursors,
            });
        } else {
            *cache = None;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn missing_file_loads_uninitialized_without_creating_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("read-cursors.json");
        let store = ReadCursorsStore::new(&path);

        assert_eq!(store.load().unwrap(), ReadCursors::default());
        assert!(!path.exists());
    }

    #[test]
    fn corrupt_json_and_utf8_files_degrade_without_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        for raw in ["{", "[]", "\"string\"", "123", "null", "true"] {
            let path = dir.path().join("read-cursors.json");
            std::fs::write(&path, raw).unwrap();
            let store = ReadCursorsStore::new(&path);

            assert_eq!(store.load().unwrap(), ReadCursors::default());
            let attached = store
                .attach_seen_seqs(&[("r1".into(), "c1".into(), 7), ("r1".into(), "c2".into(), 0)])
                .unwrap();
            assert_eq!(attached[0].seen_seq, 7);
            assert_eq!(attached[1].seen_seq, 0);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), raw);
        }

        let utf8_path = dir.path().join("bad-utf8.json");
        let raw_bytes = [0xff_u8, 0xfe, 0x00, 0x80];
        std::fs::write(&utf8_path, raw_bytes).unwrap();
        let store = ReadCursorsStore::new(&utf8_path);
        assert_eq!(store.load().unwrap(), ReadCursors::default());
        let attached = store
            .attach_seen_seqs(&[("r1".into(), "c1".into(), 4)])
            .unwrap();
        assert_eq!(attached[0].seen_seq, 4);
        assert_eq!(std::fs::read(&utf8_path).unwrap(), raw_bytes);
    }

    #[test]
    fn ensure_initialized_persists_baseline_once_and_defaults_new_channels_to_zero() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("read-cursors.json");
        let store = ReadCursorsStore::new(&path);

        let first = store
            .attach_seen_seqs(&[
                ("r1".into(), "c1".into(), 12),
                ("r1".into(), "c2".into(), 0),
            ])
            .unwrap();
        assert_eq!(first[0].seen_seq, 12);
        assert_eq!(first[1].seen_seq, 0);
        let persisted: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            persisted,
            json!({
                "version": 1,
                "initialized": true,
                "channels": {"r1": {"c1": 12}}
            })
        );

        let second = store
            .attach_seen_seqs(&[
                ("r1".into(), "c1".into(), 15),
                ("r1".into(), "c2".into(), 3),
                ("r2".into(), "c3".into(), 1),
            ])
            .unwrap();
        assert_eq!(second[0].seen_seq, 12);
        assert_eq!(second[1].seen_seq, 0);
        assert_eq!(second[2].seen_seq, 0);
    }

    #[test]
    fn ensure_initialized_with_empty_heads_persists_initialized_true() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("read-cursors.json");
        let store = ReadCursorsStore::new(&path);

        assert!(store.attach_seen_seqs(&[]).unwrap().is_empty());
        let persisted: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            persisted,
            json!({"version": 1, "initialized": true, "channels": {}})
        );

        let later = store
            .attach_seen_seqs(&[("r1".into(), "c1".into(), 2)])
            .unwrap();
        assert_eq!(later[0].seen_seq, 0);
    }

    #[test]
    fn ensure_initialized_write_failure_degrades_to_latest_seq() {
        let dir = tempfile::tempdir().unwrap();

        // On Unix, read_to_string under a file parent returns ENOTDIR (not NotFound),
        // so test write failure via a read-only parent directory. On Windows, reading
        // under a file parent returns NotFound and saving fails, exercising the same
        // graceful degradation path.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let ro_dir = dir.path().join("readonly");
            std::fs::create_dir(&ro_dir).unwrap();
            std::fs::set_permissions(&ro_dir, std::fs::Permissions::from_mode(0o555)).unwrap();
            let ro_path = ro_dir.join("read-cursors.json");
            let ro_store = ReadCursorsStore::new(&ro_path);
            let attached = ro_store
                .attach_seen_seqs(&[("r1".into(), "c1".into(), 9)])
                .unwrap();
            assert_eq!(attached[0].seen_seq, 9);
            assert!(!ro_path.exists());
            std::fs::set_permissions(&ro_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        #[cfg(not(unix))]
        {
            // Make parent path a regular file so create_dir_all / rename fails with OSError.
            let blocker = dir.path().join("not-a-dir");
            std::fs::write(&blocker, "x").unwrap();
            let path = blocker.join("read-cursors.json");
            let store = ReadCursorsStore::new(&path);
            let attached = store
                .attach_seen_seqs(&[("r1".into(), "c1".into(), 9)])
                .unwrap();
            assert_eq!(attached[0].seen_seq, 9);
            assert!(!path.exists());
        }
        // Reading a directory as the cursor file fails on all platforms with 503 read_cursors_read_failed.
        let dir_as_file = dir.path().join("cursor-is-dir");
        std::fs::create_dir(&dir_as_file).unwrap();
        let err = ReadCursorsStore::new(&dir_as_file).load().unwrap_err();
        assert_eq!(err.code, "read_cursors_read_failed");
        assert_eq!(err.http_status(), 503);
    }

    #[test]
    fn update_merges_monotonically_deduplicates_in_order_and_skips_redundant_writes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("read-cursors.json");
        let store = ReadCursorsStore::new(&path);

        let first = store
            .update(UpdateReadCursors {
                cursors: vec![
                    ReadCursorUpdate {
                        room_id: " r1 ".into(),
                        channel_id: " c1 ".into(),
                        seen_seq: 5,
                    },
                    ReadCursorUpdate {
                        room_id: "r2".into(),
                        channel_id: "c2".into(),
                        seen_seq: 3,
                    },
                    ReadCursorUpdate {
                        room_id: "r1".into(),
                        channel_id: "c1".into(),
                        seen_seq: 12,
                    },
                    ReadCursorUpdate {
                        room_id: "r1".into(),
                        channel_id: "c1".into(),
                        seen_seq: 8,
                    },
                ],
            })
            .unwrap();
        assert_eq!(
            first.updated,
            vec![
                ReadCursorUpdate {
                    room_id: "r1".into(),
                    channel_id: "c1".into(),
                    seen_seq: 12,
                },
                ReadCursorUpdate {
                    room_id: "r2".into(),
                    channel_id: "c2".into(),
                    seen_seq: 3,
                },
            ]
        );

        let mtime_before = std::fs::metadata(&path).unwrap().modified().unwrap();
        // Make parent read-only so any accidental write would fail!
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).unwrap();
        }
        let second = store
            .update(UpdateReadCursors {
                cursors: vec![
                    ReadCursorUpdate {
                        room_id: "r1".into(),
                        channel_id: "c1".into(),
                        seen_seq: 7,
                    },
                    ReadCursorUpdate {
                        room_id: "r2".into(),
                        channel_id: "c2".into(),
                        seen_seq: 3,
                    },
                    ReadCursorUpdate {
                        room_id: "r3".into(),
                        channel_id: "c3".into(),
                        seen_seq: 0,
                    },
                ],
            })
            .unwrap();
        assert_eq!(second.updated[0].seen_seq, 12);
        assert_eq!(second.updated[1].seen_seq, 3);
        assert_eq!(second.updated[2].seen_seq, 0);
        assert_eq!(
            std::fs::metadata(&path).unwrap().modified().unwrap(),
            mtime_before
        );

        // Attempting a strict increase while read-only returns 503 read_cursors_save_failed
        #[cfg(unix)]
        {
            let write_err = store
                .update(UpdateReadCursors {
                    cursors: vec![ReadCursorUpdate {
                        room_id: "r1".into(),
                        channel_id: "c1".into(),
                        seen_seq: 20,
                    }],
                })
                .unwrap_err();
            assert_eq!(write_err.code, "read_cursors_save_failed");
            assert_eq!(write_err.http_status(), 503);

            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        #[cfg(not(unix))]
        {
            // On Windows, verify write failure via a separate store whose parent is a regular file.
            let file_parent = dir.path().join("file-blocker");
            std::fs::write(&file_parent, "x").unwrap();
            let unwritable = ReadCursorsStore::new(file_parent.join("read-cursors.json"));
            let write_err = unwritable
                .update(UpdateReadCursors {
                    cursors: vec![ReadCursorUpdate {
                        room_id: "r1".into(),
                        channel_id: "c1".into(),
                        seen_seq: 20,
                    }],
                })
                .unwrap_err();
            assert_eq!(write_err.code, "read_cursors_save_failed");
            assert_eq!(write_err.http_status(), 503);
        }

        let third = store
            .update(UpdateReadCursors {
                cursors: vec![ReadCursorUpdate {
                    room_id: "r1".into(),
                    channel_id: "c1".into(),
                    seen_seq: 20,
                }],
            })
            .unwrap();
        assert_eq!(third.updated[0].seen_seq, 20);
        assert_eq!(store.load().unwrap().seen_seq("r1", "c1"), 20);
    }

    #[test]
    fn write_through_cache_reuses_arc_and_invalidates_on_external_disk_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("read-cursors.json");
        let store = ReadCursorsStore::new(&path);

        // Missing file caches default Arc across repeated reads.
        let m1 = store.load_cached().unwrap();
        let m2 = store.load_cached().unwrap();
        assert!(Arc::ptr_eq(&m1, &m2));

        // Write-through initialization populates cache immediately.
        let attached = store
            .attach_seen_seqs(&[("r1".into(), "c1".into(), 9)])
            .unwrap();
        assert_eq!(attached[0].seen_seq, 9);
        let c1 = store.load_cached().unwrap();
        let c2 = store.load_cached().unwrap();
        assert!(Arc::ptr_eq(&c1, &c2));
        assert_eq!(c1.seen_seq("r1", "c1"), 9);

        // Write-through update refreshes cache in place.
        store
            .update(UpdateReadCursors {
                cursors: vec![ReadCursorUpdate {
                    room_id: "r1".into(),
                    channel_id: "c1".into(),
                    seen_seq: 15,
                }],
            })
            .unwrap();
        let c3 = store.load_cached().unwrap();
        assert!(!Arc::ptr_eq(&c1, &c3));
        assert_eq!(c3.seen_seq("r1", "c1"), 15);

        // External file rewrite invalidates cache and reloads new cursor value.
        std::fs::write(
            &path,
            serde_json::to_string_pretty(&json!({
                "version": 1,
                "initialized": true,
                "channels": {"r1": {"c1": 42}}
            }))
            .unwrap(),
        )
        .unwrap();
        let attached_ext = store
            .attach_seen_seqs(&[("r1".into(), "c1".into(), 50)])
            .unwrap();
        assert_eq!(attached_ext[0].seen_seq, 42);

        // External corruption degrades without overwriting.
        std::fs::write(&path, "{broken").unwrap();
        let attached_corrupt = store
            .attach_seen_seqs(&[("r1".into(), "c1".into(), 50)])
            .unwrap();
        assert_eq!(attached_corrupt[0].seen_seq, 50);

        // External removal invalidates back to Missing state.
        std::fs::remove_file(&path).unwrap();
        let reloaded = store.load_cached().unwrap();
        assert!(!reloaded.initialized);
    }
}
