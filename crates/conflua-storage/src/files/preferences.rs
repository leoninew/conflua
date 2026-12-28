use std::path::{Path, PathBuf};
use std::sync::Mutex;

use conflua_domain::domain_error::DomainError;
use conflua_domain::preferences::{
    merge_agent_prefs, PreferencesPatch, StoredAgentsPreferences, StoredPreferences,
    StoredRemoteAccessPreferences,
};

use super::atomic_write_bytes;

/// Thread-safe `preferences.json` store preserving unknown legacy fields across updates.
pub struct PreferencesStore {
    path: PathBuf,
    lock: Mutex<()>,
}

impl PreferencesStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            lock: Mutex::new(()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Result<StoredPreferences, DomainError> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.load_unlocked()
    }

    pub fn update(&self, patch: PreferencesPatch) -> Result<StoredPreferences, DomainError> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut stored = self.load_unlocked()?;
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
        self.save_unlocked(&stored)?;
        Ok(stored)
    }

    pub fn update_remote_access(
        &self,
        remote: StoredRemoteAccessPreferences,
    ) -> Result<StoredRemoteAccessPreferences, DomainError> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut stored = self.load_unlocked()?;
        stored.remote_access = Some(remote.clone());
        self.save_unlocked(&stored)?;
        Ok(remote)
    }

    fn load_unlocked(&self) -> Result<StoredPreferences, DomainError> {
        let raw = match std::fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(StoredPreferences::default());
            }
            Err(err) if err.kind() == std::io::ErrorKind::InvalidData => {
                tracing::warn!(path = %self.path.display(), "invalid UTF-8 in preferences.json; using defaults");
                return Ok(StoredPreferences::default());
            }
            Err(err) => {
                return Err(DomainError::unavailable(
                    "preferences_read_failed",
                    format!("Unable to read preferences: {err}"),
                ));
            }
        };

        match serde_json::from_str::<StoredPreferences>(&raw) {
            Ok(parsed) => Ok(parsed),
            Err(err) => {
                tracing::warn!(path = %self.path.display(), error = %err, "invalid preferences.json; using defaults");
                Ok(StoredPreferences::default())
            }
        }
    }

    fn save_unlocked(&self, prefs: &StoredPreferences) -> Result<(), DomainError> {
        let mut serialized = serde_json::to_vec_pretty(prefs).map_err(|err| {
            DomainError::unavailable(
                "preferences_save_failed",
                format!("Unable to serialize preferences: {err}"),
            )
        })?;
        serialized.push(b'\n');
        atomic_write_bytes(&self.path, &serialized, "preferences_save_failed")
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
}
