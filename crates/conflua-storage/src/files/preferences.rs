use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use conflua_domain::domain_error::DomainError;
use conflua_domain::preferences::{
    merge_agent_prefs, PreferencesPatch, StoredAgentsPreferences, StoredPreferences,
    StoredRemoteAccessPreferences,
};

use super::{atomic_write_bytes, read_file_stamp, FileStamp};

#[derive(Debug, Clone)]
struct CachedPreferences {
    stamp: FileStamp,
    prefs: Arc<StoredPreferences>,
}

/// Thread-safe `preferences.json` store with write-through in-memory caching,
/// preserving unknown legacy fields across updates.
pub struct PreferencesStore {
    path: PathBuf,
    cache: Mutex<Option<CachedPreferences>>,
}

impl PreferencesStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            cache: Mutex::new(None),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Result<StoredPreferences, DomainError> {
        Ok((*self.load_cached()?).clone())
    }

    pub fn load_cached(&self) -> Result<Arc<StoredPreferences>, DomainError> {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        self.load_unlocked(&mut cache)
    }

    pub fn update(&self, patch: PreferencesPatch) -> Result<StoredPreferences, DomainError> {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let mut stored = (*self.load_unlocked(&mut cache)?).clone();
        if let Some(lang) = patch.language {
            stored.language = lang;
        }
        if let Some(theme) = patch.theme {
            stored.theme = theme;
        }
        if let Some(user_name) = patch.user_name {
            stored.user_name = if user_name.trim().is_empty() {
                None
            } else {
                Some(user_name.trim().to_string())
            };
        }
        if let Some(editor) = patch.external_editor {
            stored.external_editor = Some(editor);
        }
        if let Some(cmd) = patch.external_editor_command {
            stored.external_editor_command = if cmd.trim().is_empty() {
                None
            } else {
                Some(cmd.trim().to_string())
            };
        }
        if let Some(agents_patch) = patch.agents {
            let mut merged = stored.agents.unwrap_or_default();
            merged.codex = merge_agent_prefs(merged.codex, agents_patch.codex);
            merged.antigravity = merge_agent_prefs(merged.antigravity, agents_patch.antigravity);
            merged.grok = merge_agent_prefs(merged.grok, agents_patch.grok);
            merged.claude = merge_agent_prefs(merged.claude, agents_patch.claude);
            for (k, v) in agents_patch.extra {
                merged.extra.insert(k, v);
            }
            stored.agents = Some(merged);
        }
        let next = Arc::new(stored);
        self.save_unlocked(&mut cache, Arc::clone(&next))?;
        Ok((*next).clone())
    }

    pub fn update_remote_access(
        &self,
        remote: StoredRemoteAccessPreferences,
    ) -> Result<StoredRemoteAccessPreferences, DomainError> {
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let mut stored = (*self.load_unlocked(&mut cache)?).clone();
        stored.remote_access = Some(remote.clone());
        let next = Arc::new(stored);
        self.save_unlocked(&mut cache, next)?;
        Ok(remote)
    }

    fn load_unlocked(
        &self,
        cache: &mut Option<CachedPreferences>,
    ) -> Result<Arc<StoredPreferences>, DomainError> {
        let stamp_opt = read_file_stamp(&self.path).ok();
        if let (Some(stamp), Some(cached)) = (stamp_opt, cache.as_ref()) {
            if cached.stamp == stamp {
                return Ok(Arc::clone(&cached.prefs));
            }
        }

        let raw = match std::fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                let prefs = Arc::new(StoredPreferences::default());
                *cache = Some(CachedPreferences {
                    stamp: FileStamp::Missing,
                    prefs: Arc::clone(&prefs),
                });
                return Ok(prefs);
            }
            Err(err) if err.kind() == std::io::ErrorKind::InvalidData => {
                tracing::warn!(path = %self.path.display(), "invalid UTF-8 in preferences.json; using defaults");
                let prefs = Arc::new(StoredPreferences::default());
                if let Some(stamp) = read_file_stamp(&self.path).ok().or(stamp_opt) {
                    *cache = Some(CachedPreferences {
                        stamp,
                        prefs: Arc::clone(&prefs),
                    });
                }
                return Ok(prefs);
            }
            Err(err) => {
                *cache = None;
                return Err(DomainError::unavailable(
                    "preferences_read_failed",
                    format!("Unable to read preferences: {err}"),
                ));
            }
        };

        let prefs = match serde_json::from_str::<StoredPreferences>(&raw) {
            Ok(parsed) => Arc::new(parsed),
            Err(err) => {
                tracing::warn!(path = %self.path.display(), error = %err, "invalid preferences.json; using defaults");
                Arc::new(StoredPreferences::default())
            }
        };

        if let Some(stamp) = read_file_stamp(&self.path).ok().or(stamp_opt) {
            *cache = Some(CachedPreferences {
                stamp,
                prefs: Arc::clone(&prefs),
            });
        } else {
            *cache = None;
        }
        Ok(prefs)
    }

    fn save_unlocked(
        &self,
        cache: &mut Option<CachedPreferences>,
        prefs: Arc<StoredPreferences>,
    ) -> Result<(), DomainError> {
        let mut serialized = serde_json::to_vec_pretty(prefs.as_ref()).map_err(|err| {
            DomainError::unavailable(
                "preferences_save_failed",
                format!("Unable to serialize preferences: {err}"),
            )
        })?;
        serialized.push(b'\n');
        atomic_write_bytes(&self.path, &serialized, "preferences_save_failed")?;
        if let Ok(stamp) = read_file_stamp(&self.path) {
            *cache = Some(CachedPreferences { stamp, prefs });
        } else {
            *cache = None;
        }
        Ok(())
    }
}

pub fn empty_agents() -> StoredAgentsPreferences {
    StoredAgentsPreferences::default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use conflua_domain::preferences::AgentPreferences;
    use serde_json::json;

    #[test]
    fn preserves_unknown_legacy_fields_across_update_and_tolerates_corrupt_json() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.json");
        let initial = json!({
            "language": "zh-CN",
            "theme": "light",
            "legacyUnknownKey": { "keep": true },
            "agents": {
                "codex": { "path": "/usr/local/bin/codex", "oldField": 42 },
                "experimentalAgent": { "enabled": true }
            }
        });
        std::fs::write(&path, serde_json::to_string_pretty(&initial).unwrap()).unwrap();

        let store = PreferencesStore::new(&path);
        let updated = store
            .update(PreferencesPatch {
                theme: Some("dark".into()),
                agents: Some(StoredAgentsPreferences {
                    codex: Some(AgentPreferences {
                        permission: Some("workspace-write".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            })
            .unwrap();

        assert_eq!(updated.theme, "dark");
        assert_eq!(updated.language, "zh-CN");
        let on_disk: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(on_disk["legacyUnknownKey"]["keep"], true);
        assert_eq!(on_disk["agents"]["codex"]["path"], "/usr/local/bin/codex");
        assert_eq!(on_disk["agents"]["codex"]["oldField"], 42);
        assert_eq!(on_disk["agents"]["codex"]["permission"], "workspace-write");
        assert_eq!(on_disk["agents"]["experimentalAgent"]["enabled"], true);

        // Corrupt JSON gracefully falls back to defaults.
        std::fs::write(&path, "{broken json").unwrap();
        let fallback = store.load().unwrap();
        assert_eq!(fallback.language, "system");
        assert_eq!(fallback.theme, "system");
    }

    #[test]
    fn write_through_cache_reuses_arc_and_invalidates_on_external_disk_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.json");
        let store = PreferencesStore::new(&path);

        // Missing file caches default Arc across repeated reads.
        let a = store.load_cached().unwrap();
        let b = store.load_cached().unwrap();
        assert!(Arc::ptr_eq(&a, &b));

        // Write-through updates cache immediately; subsequent load_cached returns same Arc.
        let updated = store
            .update(PreferencesPatch {
                theme: Some("dark".into()),
                language: Some("en-US".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(updated.theme, "dark");
        let c1 = store.load_cached().unwrap();
        let c2 = store.load_cached().unwrap();
        assert!(Arc::ptr_eq(&c1, &c2));
        assert_eq!(c1.theme, "dark");
        assert_eq!(c1.language, "en-US");

        // Out-of-band external modification invalidates cache and reloads new contents.
        std::fs::write(
            &path,
            serde_json::to_string_pretty(&json!({
                "language": "ja-JP",
                "theme": "light"
            }))
            .unwrap(),
        )
        .unwrap();
        let d = store.load_cached().unwrap();
        assert!(!Arc::ptr_eq(&c1, &d));
        assert_eq!(d.language, "ja-JP");
        assert_eq!(d.theme, "light");

        // External deletion invalidates cache back to defaults.
        std::fs::remove_file(&path).unwrap();
        let e = store.load_cached().unwrap();
        assert_eq!(e.language, "system");
        assert_eq!(e.theme, "system");
    }
}
