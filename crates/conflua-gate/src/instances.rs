//! Hashed `instances.json` credential store 100% wire- and disk-compatible with Go `gate`.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Utc};
use conflua_protocol::is_valid_server_device_id;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use thiserror::Error;

const INSTANCE_STORE_VERSION: u32 = 1;
const SHA256_PREFIX: &str = "sha256:";
const MIN_AUTO_REGISTER_SECRET_LEN: usize = 16;
const MAX_APP_VERSION_LEN: usize = 64;
const MAX_PLATFORM_META_LEN: usize = 32;

/// Sanitized client metadata reported in `AuthHelloPayload`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelClientMetadata {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arch: Option<String>,
}

impl TunnelClientMetadata {
    pub fn sanitize(app_version: Option<&str>, platform: Option<&str>, arch: Option<&str>) -> Self {
        Self {
            app_version: sanitize_meta_value(app_version, MAX_APP_VERSION_LEN),
            platform: sanitize_meta_value(platform, MAX_PLATFORM_META_LEN),
            arch: sanitize_meta_value(arch, MAX_PLATFORM_META_LEN),
        }
    }
}

fn sanitize_meta_value(raw: Option<&str>, max_len: usize) -> Option<String> {
    let cleaned: String = raw?
        .trim()
        .chars()
        .filter(|ch| !ch.is_control())
        .take(max_len)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[derive(Debug, Error)]
pub enum InstanceStoreError {
    #[error("instance already exists: {0}")]
    Exists(String),
    #[error("instance not found: {0}")]
    NotFound(String),
    #[error("instance is revoked: {0}")]
    Revoked(String),
    #[error("invalid instance identifier: {0}")]
    InvalidInstance(String),
    #[error("{0}")]
    Io(String),
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceRecord {
    #[serde(default)]
    pub server_device_id: String,
    pub secret_hash: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub revoked: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_connected_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_disconnected_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_app_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_arch: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceSummary {
    pub server_device_id: String,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_at: Option<DateTime<Utc>>,
    pub secret_digest_hint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_connected_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_disconnected_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_app_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_arch: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientConnectConfig {
    pub gate_url: String,
    pub server_device_id: String,
    pub device_secret: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedInstances {
    #[serde(default = "default_store_version")]
    version: u32,
    #[serde(default)]
    instances: HashMap<String, InstanceRecord>,
}

fn default_store_version() -> u32 {
    INSTANCE_STORE_VERSION
}

/// Thread-safe hashed instance store backed by an optional `instances.json` file.
pub struct InstanceStore {
    path: Option<PathBuf>,
    instances: RwLock<HashMap<String, InstanceRecord>>,
}

impl InstanceStore {
    pub fn new_memory<I, K, V>(initial: I) -> Result<Self, InstanceStoreError>
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<String>,
        V: Into<String>,
    {
        let mut map = HashMap::new();
        let now = Utc::now();
        for (raw_id, raw_secret) in initial {
            let id = raw_id.into();
            let secret = raw_secret.into();
            if !is_valid_server_device_id(&id) {
                return Err(InstanceStoreError::InvalidInstance(id));
            }
            if secret.trim().is_empty() {
                return Err(InstanceStoreError::Io(format!(
                    "empty secret for instance {id}"
                )));
            }
            map.insert(
                id.clone(),
                InstanceRecord {
                    server_device_id: id,
                    secret_hash: hash_secret(&secret),
                    revoked: false,
                    created_at: now,
                    updated_at: now,
                    revoked_at: None,
                    last_connected_at: None,
                    last_disconnected_at: None,
                    last_app_version: None,
                    last_platform: None,
                    last_arch: None,
                },
            );
        }
        Ok(Self {
            path: None,
            instances: RwLock::new(map),
        })
    }

    pub fn open(path: impl AsRef<Path>) -> Result<Self, InstanceStoreError> {
        let p = path.as_ref();
        let abs = if p.is_absolute() {
            p.to_path_buf()
        } else {
            std::env::current_dir()
                .map_err(|err| {
                    InstanceStoreError::Io(format!("resolve instances file path: {err}"))
                })?
                .join(p)
        };
        let store = Self {
            path: Some(abs),
            instances: RwLock::new(HashMap::new()),
        };
        store.reload()?;
        Ok(store)
    }

    pub fn reload(&self) -> Result<(), InstanceStoreError> {
        let Some(ref path) = self.path else {
            return Ok(());
        };
        let raw = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                let mut guard = self.instances.write().unwrap_or_else(|p| p.into_inner());
                guard.clear();
                return Ok(());
            }
            Err(err) => {
                return Err(InstanceStoreError::Io(format!(
                    "read instances file: {err}"
                )));
            }
        };
        if std::str::from_utf8(&raw)
            .map(|s| s.trim().is_empty())
            .unwrap_or(false)
        {
            let mut guard = self.instances.write().unwrap_or_else(|p| p.into_inner());
            guard.clear();
            return Ok(());
        }
        let parsed: PersistedInstances = serde_json::from_slice(&raw)
            .map_err(|err| InstanceStoreError::Io(format!("parse instances file: {err}")))?;
        let mut loaded = HashMap::with_capacity(parsed.instances.len());
        for (id, mut rec) in parsed.instances {
            if rec.server_device_id.is_empty() {
                rec.server_device_id = id;
            }
            if !is_valid_server_device_id(&rec.server_device_id) {
                return Err(InstanceStoreError::InvalidInstance(rec.server_device_id));
            }
            parse_digest_hex(&rec.secret_hash).map_err(|err| {
                InstanceStoreError::Io(format!(
                    "invalid digest for instance {}: {err}",
                    rec.server_device_id
                ))
            })?;
            loaded.insert(rec.server_device_id.clone(), rec);
        }
        let mut guard = self.instances.write().unwrap_or_else(|p| p.into_inner());
        *guard = loaded;
        Ok(())
    }

    pub fn add(
        &self,
        server_device_id: &str,
        gate_url: &str,
    ) -> Result<ClientConnectConfig, InstanceStoreError> {
        if !is_valid_server_device_id(server_device_id) {
            return Err(InstanceStoreError::InvalidInstance(
                server_device_id.to_string(),
            ));
        }
        let secret = generate_secret()?;
        let now = Utc::now();
        let rec = InstanceRecord {
            server_device_id: server_device_id.to_string(),
            secret_hash: hash_secret(&secret),
            revoked: false,
            created_at: now,
            updated_at: now,
            revoked_at: None,
            last_connected_at: None,
            last_disconnected_at: None,
            last_app_version: None,
            last_platform: None,
            last_arch: None,
        };

        let mut guard = self.instances.write().unwrap_or_else(|p| p.into_inner());
        if guard.contains_key(server_device_id) {
            return Err(InstanceStoreError::Exists(server_device_id.to_string()));
        }
        guard.insert(server_device_id.to_string(), rec);
        if let Err(err) = self.save_locked(&guard) {
            guard.remove(server_device_id);
            return Err(err);
        }
        Ok(ClientConnectConfig {
            gate_url: gate_url.trim_end_matches('/').to_string(),
            server_device_id: server_device_id.to_string(),
            device_secret: secret,
        })
    }

    pub fn rotate(
        &self,
        server_device_id: &str,
        gate_url: &str,
    ) -> Result<ClientConnectConfig, InstanceStoreError> {
        if !is_valid_server_device_id(server_device_id) {
            return Err(InstanceStoreError::InvalidInstance(
                server_device_id.to_string(),
            ));
        }
        let secret = generate_secret()?;
        let mut guard = self.instances.write().unwrap_or_else(|p| p.into_inner());
        let Some(prev) = guard.get(server_device_id).cloned() else {
            return Err(InstanceStoreError::NotFound(server_device_id.to_string()));
        };
        if prev.revoked {
            return Err(InstanceStoreError::Revoked(server_device_id.to_string()));
        }
        let mut next = prev.clone();
        next.secret_hash = hash_secret(&secret);
        next.updated_at = Utc::now();
        guard.insert(server_device_id.to_string(), next);
        if let Err(err) = self.save_locked(&guard) {
            guard.insert(server_device_id.to_string(), prev);
            return Err(err);
        }
        Ok(ClientConnectConfig {
            gate_url: gate_url.trim_end_matches('/').to_string(),
            server_device_id: server_device_id.to_string(),
            device_secret: secret,
        })
    }

    pub fn revoke(&self, server_device_id: &str) -> Result<(), InstanceStoreError> {
        if !is_valid_server_device_id(server_device_id) {
            return Err(InstanceStoreError::InvalidInstance(
                server_device_id.to_string(),
            ));
        }
        let mut guard = self.instances.write().unwrap_or_else(|p| p.into_inner());
        let Some(prev) = guard.get(server_device_id).cloned() else {
            return Err(InstanceStoreError::NotFound(server_device_id.to_string()));
        };
        if prev.revoked {
            return Ok(());
        }
        let now = Utc::now();
        let mut next = prev.clone();
        next.revoked = true;
        next.updated_at = now;
        next.revoked_at = Some(now);
        guard.insert(server_device_id.to_string(), next);
        if let Err(err) = self.save_locked(&guard) {
            guard.insert(server_device_id.to_string(), prev);
            return Err(err);
        }
        Ok(())
    }

    pub fn list(&self) -> Vec<InstanceSummary> {
        let guard = self.instances.read().unwrap_or_else(|p| p.into_inner());
        let mut out: Vec<InstanceSummary> = guard
            .values()
            .map(|rec| {
                let status = if rec.revoked { "revoked" } else { "active" };
                let hint = if rec.secret_hash.len() > 19 {
                    format!("{}...", &rec.secret_hash[..19])
                } else {
                    rec.secret_hash.clone()
                };
                InstanceSummary {
                    server_device_id: rec.server_device_id.clone(),
                    status: status.to_string(),
                    created_at: rec.created_at,
                    updated_at: rec.updated_at,
                    revoked_at: rec.revoked_at,
                    secret_digest_hint: hint,
                    last_connected_at: rec.last_connected_at,
                    last_disconnected_at: rec.last_disconnected_at,
                    last_app_version: rec.last_app_version.clone(),
                    last_platform: rec.last_platform.clone(),
                    last_arch: rec.last_arch.clone(),
                }
            })
            .collect();
        out.sort_by(|a, b| a.server_device_id.cmp(&b.server_device_id));
        out
    }

    pub fn list_records(&self) -> Vec<InstanceRecord> {
        let guard = self.instances.read().unwrap_or_else(|p| p.into_inner());
        let mut out: Vec<InstanceRecord> = guard.values().cloned().collect();
        out.sort_by(|a, b| a.server_device_id.cmp(&b.server_device_id));
        out
    }

    /// Best-effort persistence of client version/platform metadata on tunnel connect.
    pub fn record_tunnel_connected(
        &self,
        server_device_id: &str,
        meta: &TunnelClientMetadata,
        connected_at: DateTime<Utc>,
    ) {
        let mut guard = self.instances.write().unwrap_or_else(|p| p.into_inner());
        let Some(rec) = guard.get_mut(server_device_id) else {
            return;
        };
        rec.last_connected_at = Some(connected_at);
        if meta.app_version.is_some() {
            rec.last_app_version = meta.app_version.clone();
        }
        if meta.platform.is_some() {
            rec.last_platform = meta.platform.clone();
        }
        if meta.arch.is_some() {
            rec.last_arch = meta.arch.clone();
        }
        if let Err(err) = self.save_locked(&guard) {
            tracing::warn!(
                serverDeviceId = server_device_id,
                path = ?self.path,
                error = %err,
                "persist tunnel connect metadata failed"
            );
        }
    }

    /// Best-effort persistence of disconnect timestamp when the active tunnel generation closes.
    pub fn record_tunnel_disconnected(
        &self,
        server_device_id: &str,
        disconnected_at: DateTime<Utc>,
    ) {
        let mut guard = self.instances.write().unwrap_or_else(|p| p.into_inner());
        let Some(rec) = guard.get_mut(server_device_id) else {
            return;
        };
        rec.last_disconnected_at = Some(disconnected_at);
        if let Err(err) = self.save_locked(&guard) {
            tracing::warn!(
                serverDeviceId = server_device_id,
                path = ?self.path,
                error = %err,
                "persist tunnel disconnect metadata failed"
            );
        }
    }

    pub fn has_active_instance(&self, server_device_id: &str) -> bool {
        if !is_valid_server_device_id(server_device_id) {
            return false;
        }
        let guard = self.instances.read().unwrap_or_else(|p| p.into_inner());
        guard.get(server_device_id).is_some_and(|rec| !rec.revoked)
    }

    /// Verify credentials for an existing instance or, when `auto_register` is enabled and the
    /// instance ID is unseen, persist its SHA-256 digest on first connect (TOFU).
    /// Revoked instances are never re-registered.
    pub fn authenticate_or_register(
        &self,
        server_device_id: &str,
        secret: &str,
        auto_register: bool,
        max_instances: usize,
    ) -> bool {
        if !is_valid_server_device_id(server_device_id) || secret.is_empty() {
            tracing::warn!(
                serverDeviceId = server_device_id,
                reason = "invalid_request",
                "tunnel auth rejected"
            );
            return false;
        }
        let candidate = Sha256::digest(secret.as_bytes());
        let dummy = [0u8; 32];
        let mut guard = self.instances.write().unwrap_or_else(|p| p.into_inner());

        if let Some(rec) = guard.get(server_device_id) {
            if rec.revoked {
                let _ = candidate.as_slice().ct_eq(&dummy);
                tracing::warn!(
                    serverDeviceId = server_device_id,
                    reason = "instance_revoked",
                    "tunnel auth rejected"
                );
                return false;
            }
            let expected = match parse_digest_hex(&rec.secret_hash) {
                Ok(bytes) => bytes,
                Err(err) => {
                    tracing::error!(
                        serverDeviceId = server_device_id,
                        reason = "corrupt_digest",
                        error = %err,
                        "tunnel auth rejected"
                    );
                    return false;
                }
            };
            if !bool::from(candidate.as_slice().ct_eq(&expected)) {
                tracing::warn!(
                    serverDeviceId = server_device_id,
                    reason = "secret_mismatch",
                    "tunnel auth rejected"
                );
                return false;
            }
            return true;
        }

        if !auto_register {
            let _ = candidate.as_slice().ct_eq(&dummy);
            tracing::warn!(
                serverDeviceId = server_device_id,
                reason = "auto_register_disabled",
                "tunnel auth rejected"
            );
            return false;
        }
        if secret.trim().len() < MIN_AUTO_REGISTER_SECRET_LEN {
            let _ = candidate.as_slice().ct_eq(&dummy);
            tracing::warn!(
                serverDeviceId = server_device_id,
                reason = "secret_too_short",
                "tunnel auth rejected"
            );
            return false;
        }

        if max_instances > 0 {
            let active = guard.values().filter(|rec| !rec.revoked).count();
            if active >= max_instances {
                tracing::warn!(
                    serverDeviceId = server_device_id,
                    reason = "max_instances_reached",
                    maxInstances = max_instances,
                    "tunnel auth rejected"
                );
                return false;
            }
        }

        let now = Utc::now();
        guard.insert(
            server_device_id.to_string(),
            InstanceRecord {
                server_device_id: server_device_id.to_string(),
                secret_hash: hash_secret(secret),
                revoked: false,
                created_at: now,
                updated_at: now,
                revoked_at: None,
                last_connected_at: None,
                last_disconnected_at: None,
                last_app_version: None,
                last_platform: None,
                last_arch: None,
            },
        );
        if let Err(err) = self.save_locked(&guard) {
            guard.remove(server_device_id);
            tracing::error!(
                serverDeviceId = server_device_id,
                path = ?self.path,
                error = %err,
                "tunnel auto-register persist failed"
            );
            return false;
        }
        tracing::info!(
            serverDeviceId = server_device_id,
            path = ?self.path,
            "tunnel instance auto-registered"
        );
        true
    }

    fn save_locked(
        &self,
        instances: &HashMap<String, InstanceRecord>,
    ) -> Result<(), InstanceStoreError> {
        let Some(ref path) = self.path else {
            return Ok(());
        };
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)
            .map_err(|err| InstanceStoreError::Io(format!("create instances dir: {err}")))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }

        let payload = PersistedInstances {
            version: INSTANCE_STORE_VERSION,
            instances: instances.clone(),
        };
        let mut raw = serde_json::to_vec_pretty(&payload)
            .map_err(|err| InstanceStoreError::Io(format!("marshal instances file: {err}")))?;
        raw.push(b'\n');

        let mut rand_suffix = [0u8; 8];
        let _ = getrandom::getrandom(&mut rand_suffix);
        let tmp_path = parent.join(format!(".gate-instances-{}.tmp", hex::encode(rand_suffix)));

        let mut tmp_file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp_path)
            .map_err(|err| InstanceStoreError::Io(format!("create temp instances file: {err}")))?;

        let write_result: Result<(), InstanceStoreError> = (|| {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = tmp_file.set_permissions(fs::Permissions::from_mode(0o600));
            }
            tmp_file.write_all(&raw).map_err(|err| {
                InstanceStoreError::Io(format!("write temp instances file: {err}"))
            })?;
            tmp_file.sync_all().map_err(|err| {
                InstanceStoreError::Io(format!("sync temp instances file: {err}"))
            })?;
            Ok(())
        })();
        drop(tmp_file);
        if let Err(err) = write_result {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }

        if let Err(first_err) = fs::rename(&tmp_path, path) {
            let _ = fs::remove_file(path);
            if let Err(second_err) = fs::rename(&tmp_path, path) {
                let _ = fs::remove_file(&tmp_path);
                return Err(InstanceStoreError::Io(format!(
                    "replace instances file: {first_err}; retry failed: {second_err}"
                )));
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }
}

pub fn generate_secret() -> Result<String, InstanceStoreError> {
    let mut buf = [0u8; 32];
    getrandom::getrandom(&mut buf)
        .map_err(|err| InstanceStoreError::Io(format!("generate instance secret: {err}")))?;
    Ok(format!("sec_{}", URL_SAFE_NO_PAD.encode(buf)))
}

pub fn hash_secret(secret: &str) -> String {
    let digest = Sha256::digest(secret.as_bytes());
    format!("{SHA256_PREFIX}{}", hex::encode(digest))
}

fn parse_digest_hex(raw: &str) -> Result<[u8; 32], String> {
    let trimmed = raw.trim().strip_prefix(SHA256_PREFIX).unwrap_or(raw.trim());
    let decoded = hex::decode(trimmed).map_err(|_| "expected 32-byte sha256 hex digest")?;
    let arr: [u8; 32] = decoded
        .try_into()
        .map_err(|_| "expected 32-byte sha256 hex digest")?;
    Ok(arr)
}
