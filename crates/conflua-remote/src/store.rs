use crate::crypto::{
    format_iso_utc, generate_device_token, generate_grant_id, hash_token, parse_iso_utc,
    random_hex_32, verify_device_auth_signature, verify_pairing_proof,
};
use crate::device_identity::DeviceIdentityStore;
use crate::types::{
    default_gateway_label, ensure_gateway_for_url, is_valid_client_device_id, lan_ipv4_subnet_key,
    resolve_existing_device_label, sanitize_printable_label, stable_gateway_id, validate_gate_url,
    AccessMode, CreatePeerRequest, DeviceAuthChallenge, DeviceGrant, PairingApprovalResult,
    PeerStatus, PendingPairing, RemoteAccessError, RemoteGateway, RemoteInstanceConfig,
    RemotePeerTarget, TrustedDevice, DEFAULT_LAN_PORT,
};
use chrono::{DateTime, Duration, Utc};
use conflua_domain::preferences::StoredRemoteAccessPreferences;
use conflua_storage::files::preferences::PreferencesStore;
use serde_json::{json, Value};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, SqlitePool};
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

pub const REMOTE_ACCESS_SCHEMA_VERSION: i64 = 2;
pub const MAX_PAIRING_TTL_SECONDS: i64 = 180;
pub const DEVICE_AUTH_CHALLENGE_TTL_SECONDS: i64 = 30;
const MAX_DECIDED_HISTORY: usize = 512;
const MAX_AUTH_CHALLENGES: usize = 512;
const MAX_SESSION_REVOKED_GRANTS: usize = 512;

fn decode_dt(raw: Option<String>) -> Option<DateTime<Utc>> {
    raw.and_then(|s| {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            None
        } else {
            parse_iso_utc(trimmed).ok()
        }
    })
}

fn sqlx_err(err: sqlx::Error) -> RemoteAccessError {
    RemoteAccessError::Storage(err.to_string())
}

async fn existing_remote_tables(pool: &SqlitePool) -> Result<HashSet<String>, RemoteAccessError> {
    let rows =
        sqlx::query("SELECT name FROM sqlite_master WHERE type = 'table' AND name LIKE 'remote_%'")
            .fetch_all(pool)
            .await
            .map_err(sqlx_err)?;
    Ok(rows
        .into_iter()
        .map(|r| r.get::<String, _>(0))
        .collect::<HashSet<_>>())
}

async fn table_columns(
    pool: &SqlitePool,
    table_name: &str,
) -> Result<HashSet<String>, RemoteAccessError> {
    let query = format!("PRAGMA table_info({table_name})");
    let rows = sqlx::query(&query)
        .fetch_all(pool)
        .await
        .map_err(sqlx_err)?;
    Ok(rows
        .into_iter()
        .map(|r| r.get::<String, _>("name"))
        .collect::<HashSet<_>>())
}

async fn create_latest_schema(pool: &SqlitePool) -> Result<(), RemoteAccessError> {
    sqlx::query(
        r#"CREATE TABLE IF NOT EXISTS remote_peer_targets (
            target_id TEXT PRIMARY KEY, label TEXT NOT NULL,
            mode TEXT NOT NULL CHECK(mode IN ('lan', 'gate')), base_url TEXT NOT NULL,
            server_device_id TEXT NOT NULL DEFAULT '', grant_id TEXT, grant_token TEXT,
            status TEXT NOT NULL DEFAULT 'unpaired'
                CHECK(status IN ('unpaired', 'authorized', 'revoked')),
            created_at TEXT NOT NULL, updated_at TEXT NOT NULL, last_used_at TEXT
        )"#,
    )
    .execute(pool)
    .await
    .map_err(sqlx_err)?;

    sqlx::query(
        r#"CREATE TABLE IF NOT EXISTS remote_device_grants (
            grant_id TEXT PRIMARY KEY,
            server_device_id TEXT NOT NULL,
            access_mode TEXT NOT NULL DEFAULT 'gate'
                CHECK(access_mode IN ('gate','lan')),
            device_label TEXT NOT NULL,
            fingerprint TEXT NOT NULL,
            token_hash TEXT NOT NULL,
            created_at TEXT NOT NULL,
            first_used_at TEXT,
            last_seen_at TEXT,
            revoked_at TEXT,
            client_device_id TEXT
        )"#,
    )
    .execute(pool)
    .await
    .map_err(sqlx_err)?;

    sqlx::query(
        r#"CREATE UNIQUE INDEX IF NOT EXISTS ix_remote_device_grants_token_hash
        ON remote_device_grants (server_device_id, token_hash)"#,
    )
    .execute(pool)
    .await
    .map_err(sqlx_err)?;

    sqlx::query(
        r#"CREATE INDEX IF NOT EXISTS ix_remote_device_grants_server_device_created
        ON remote_device_grants (server_device_id, created_at DESC)"#,
    )
    .execute(pool)
    .await
    .map_err(sqlx_err)?;

    sqlx::query(
        r#"CREATE INDEX IF NOT EXISTS ix_remote_device_grants_client_device
        ON remote_device_grants (server_device_id, client_device_id)"#,
    )
    .execute(pool)
    .await
    .map_err(sqlx_err)?;

    sqlx::query(
        r#"CREATE TABLE IF NOT EXISTS remote_trusted_devices (
            client_device_id TEXT PRIMARY KEY,
            server_device_id TEXT NOT NULL,
            device_label TEXT NOT NULL,
            key_algorithm TEXT NOT NULL DEFAULT 'ecdsa-p256',
            public_key TEXT NOT NULL,
            fingerprint TEXT NOT NULL,
            created_at TEXT NOT NULL,
            last_seen_at TEXT,
            revoked_at TEXT
        )"#,
    )
    .execute(pool)
    .await
    .map_err(sqlx_err)?;

    sqlx::query(
        r#"CREATE INDEX IF NOT EXISTS ix_remote_trusted_devices_server_device
        ON remote_trusted_devices (server_device_id, revoked_at)"#,
    )
    .execute(pool)
    .await
    .map_err(sqlx_err)?;
    Ok(())
}

async fn migrate_to_v2(pool: &SqlitePool) -> Result<(), RemoteAccessError> {
    let tables = existing_remote_tables(pool).await?;
    if tables.contains("remote_peer_targets") {
        let cols = table_columns(pool, "remote_peer_targets").await?;
        if cols.contains("instance_id") && !cols.contains("server_device_id") {
            sqlx::query(
                "ALTER TABLE remote_peer_targets RENAME COLUMN instance_id TO server_device_id",
            )
            .execute(pool)
            .await
            .map_err(sqlx_err)?;
        }
    }
    if tables.contains("remote_device_grants") {
        let _ = sqlx::query("DROP INDEX IF EXISTS ix_remote_device_grants_instance_created")
            .execute(pool)
            .await;
        let _ = sqlx::query("DROP INDEX IF EXISTS ix_remote_device_grants_token_hash")
            .execute(pool)
            .await;
        let cols = table_columns(pool, "remote_device_grants").await?;
        if !cols.contains("access_mode") {
            sqlx::query(
                "ALTER TABLE remote_device_grants ADD COLUMN access_mode TEXT NOT NULL DEFAULT 'gate' CHECK(access_mode IN ('gate','lan'))",
            )
            .execute(pool)
            .await
            .map_err(sqlx_err)?;
        }
        if !cols.contains("client_device_id") {
            sqlx::query("ALTER TABLE remote_device_grants ADD COLUMN client_device_id TEXT")
                .execute(pool)
                .await
                .map_err(sqlx_err)?;
        }
        if cols.contains("instance_id") && !cols.contains("server_device_id") {
            sqlx::query(
                "ALTER TABLE remote_device_grants RENAME COLUMN instance_id TO server_device_id",
            )
            .execute(pool)
            .await
            .map_err(sqlx_err)?;
        }
    }
    create_latest_schema(pool).await
}

async fn init_schema(pool: &SqlitePool) -> Result<(), RemoteAccessError> {
    let row = sqlx::query("PRAGMA user_version")
        .fetch_one(pool)
        .await
        .map_err(sqlx_err)?;
    let version = row.get::<i64, _>(0);
    if version > REMOTE_ACCESS_SCHEMA_VERSION {
        return Err(RemoteAccessError::Storage(format!(
            "Unsupported remote_access.db schema version {version} (max supported: {REMOTE_ACCESS_SCHEMA_VERSION})"
        )));
    }
    if version == REMOTE_ACCESS_SCHEMA_VERSION {
        return Ok(());
    }
    let tables = existing_remote_tables(pool).await?;
    if version == 0 && tables.is_empty() {
        create_latest_schema(pool).await?;
        sqlx::query(&format!(
            "PRAGMA user_version = {REMOTE_ACCESS_SCHEMA_VERSION}"
        ))
        .execute(pool)
        .await
        .map_err(sqlx_err)?;
        return Ok(());
    }
    migrate_to_v2(pool).await?;
    sqlx::query(&format!(
        "PRAGMA user_version = {REMOTE_ACCESS_SCHEMA_VERSION}"
    ))
    .execute(pool)
    .await
    .map_err(sqlx_err)?;
    Ok(())
}

fn row_to_grant(row: &sqlx::sqlite::SqliteRow) -> DeviceGrant {
    let created_raw: String = row.get("created_at");
    let mode_raw: String = row.get("access_mode");
    DeviceGrant {
        grant_id: row.get("grant_id"),
        server_device_id: row.get("server_device_id"),
        access_mode: AccessMode::parse(&mode_raw).unwrap_or(AccessMode::Gate),
        device_label: row.get("device_label"),
        fingerprint: row.get("fingerprint"),
        created_at: decode_dt(Some(created_raw)).unwrap_or_else(Utc::now),
        first_used_at: decode_dt(row.get("first_used_at")),
        last_seen_at: decode_dt(row.get("last_seen_at")),
        revoked_at: decode_dt(row.get("revoked_at")),
        client_device_id: row.get("client_device_id"),
    }
}

fn row_to_trusted_device(row: &sqlx::sqlite::SqliteRow) -> TrustedDevice {
    let created_raw: String = row.get("created_at");
    TrustedDevice {
        client_device_id: row.get("client_device_id"),
        server_device_id: row.get("server_device_id"),
        device_label: row.get("device_label"),
        key_algorithm: row.get("key_algorithm"),
        public_key: row.get("public_key"),
        fingerprint: row.get("fingerprint"),
        created_at: decode_dt(Some(created_raw)).unwrap_or_else(Utc::now),
        last_seen_at: decode_dt(row.get("last_seen_at")),
        revoked_at: decode_dt(row.get("revoked_at")),
    }
}

fn row_to_peer(row: &sqlx::sqlite::SqliteRow) -> RemotePeerTarget {
    let mode_raw: String = row.get("mode");
    let status_raw: String = row.get("status");
    RemotePeerTarget {
        target_id: row.get("target_id"),
        label: row.get("label"),
        mode: AccessMode::parse(&mode_raw).unwrap_or(AccessMode::Lan),
        base_url: row.get("base_url"),
        server_device_id: row.get("server_device_id"),
        grant_id: row.get("grant_id"),
        grant_token: row.get("grant_token"),
        status: PeerStatus::parse(&status_raw).unwrap_or(PeerStatus::Unpaired),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
        last_used_at: row.get("last_used_at"),
    }
}

fn decode_gateways(stored: &StoredRemoteAccessPreferences, gate_url: &str) -> Vec<RemoteGateway> {
    let normalized_gate_url = validate_gate_url(gate_url).unwrap_or_default();
    let legacy_enabled = stored.enabled.unwrap_or(false);
    let raw_gateways = stored
        .extra
        .get("gateways")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let has_explicit_enabled = raw_gateways
        .iter()
        .any(|item| item.get("enabled").is_some_and(Value::is_boolean));

    let mut gateways = Vec::new();
    let mut seen_urls = HashSet::new();
    let mut seen_ids = HashSet::new();
    for item in raw_gateways {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(raw_url) = obj.get("url").and_then(Value::as_str) else {
            continue;
        };
        let Ok(normalized_url) = validate_gate_url(raw_url) else {
            continue;
        };
        if !seen_urls.insert(normalized_url.clone()) {
            continue;
        }
        let mut gw_id = obj
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| stable_gateway_id(&normalized_url));
        if !seen_ids.insert(gw_id.clone()) {
            gw_id = stable_gateway_id(&normalized_url);
            seen_ids.insert(gw_id.clone());
        }
        let label = obj
            .get("label")
            .and_then(Value::as_str)
            .map(|s| sanitize_printable_label(s, 128))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| default_gateway_label(&normalized_url));
        let enabled = if has_explicit_enabled {
            obj.get("enabled").and_then(Value::as_bool).unwrap_or(false)
        } else {
            legacy_enabled
                && !normalized_gate_url.is_empty()
                && normalized_url == normalized_gate_url
        };
        gateways.push(RemoteGateway {
            id: gw_id,
            label,
            url: normalized_url,
            enabled,
        });
    }
    let ensure_enabled = !has_explicit_enabled && legacy_enabled && !normalized_gate_url.is_empty();
    ensure_gateway_for_url(&gateways, &normalized_gate_url, ensure_enabled)
}

fn decode_lan_interfaces(stored: &StoredRemoteAccessPreferences) -> Option<Vec<String>> {
    let arr = stored.extra.get("lanInterfaces")?.as_array()?;
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for item in arr {
        let Some(raw) = item.as_str() else {
            continue;
        };
        let cleaned = sanitize_printable_label(raw, 128);
        if !cleaned.is_empty() && seen.insert(cleaned.to_lowercase()) {
            out.push(cleaned);
        }
    }
    Some(out)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FileStamp {
    exists: bool,
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    ino: u64,
}

fn read_file_stamp(path: &Path) -> FileStamp {
    match std::fs::metadata(path) {
        Ok(meta) => {
            #[cfg(unix)]
            let ino = {
                use std::os::unix::fs::MetadataExt;
                meta.ino()
            };
            FileStamp {
                exists: true,
                len: meta.len(),
                modified: meta.modified().ok(),
                #[cfg(unix)]
                ino,
            }
        }
        Err(_) => FileStamp {
            exists: false,
            len: 0,
            modified: None,
            #[cfg(unix)]
            ino: 0,
        },
    }
}

#[derive(Debug, Clone)]
struct CachedConfig {
    prefs_stamp: FileStamp,
    identity_stamp: FileStamp,
    config: RemoteInstanceConfig,
    has_explicit_lan_enabled: bool,
}

/// Composing store uniting `remote_access.db`, `preferences.json`, and `device.json`.
#[derive(Clone)]
pub struct RemoteAccessStore {
    pool: SqlitePool,
    db_path: PathBuf,
    preferences: Arc<PreferencesStore>,
    device_identity: Arc<DeviceIdentityStore>,
    config_lock: Arc<Mutex<()>>,
    config_cache: Arc<Mutex<Option<CachedConfig>>>,
}

impl RemoteAccessStore {
    pub async fn open(
        db_path: impl AsRef<Path>,
        preferences_store: Option<Arc<PreferencesStore>>,
        device_identity_store: Option<Arc<DeviceIdentityStore>>,
    ) -> Result<Self, RemoteAccessError> {
        let path = db_path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| RemoteAccessError::Storage(e.to_string()))?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            if let Ok(f) = std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .mode(0o600)
                .open(&path)
            {
                drop(f);
                let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
            }
        }

        let resolved = path.canonicalize().unwrap_or(path);
        let opts = SqliteConnectOptions::new()
            .filename(&resolved)
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(std::time::Duration::from_secs(30));
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(opts)
            .await
            .map_err(sqlx_err)?;
        init_schema(&pool).await?;

        let base_dir = resolved.parent().unwrap_or_else(|| Path::new("."));
        let preferences = preferences_store
            .unwrap_or_else(|| Arc::new(PreferencesStore::new(base_dir.join("preferences.json"))));
        let device_identity = device_identity_store
            .unwrap_or_else(|| Arc::new(DeviceIdentityStore::new(base_dir.join("device.json"))));

        Ok(Self {
            pool,
            db_path: resolved,
            preferences,
            device_identity,
            config_lock: Arc::new(Mutex::new(())),
            config_cache: Arc::new(Mutex::new(None)),
        })
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    pub fn device_identity_store(&self) -> &Arc<DeviceIdentityStore> {
        &self.device_identity
    }

    pub async fn close(&self) {
        self.pool.close().await;
    }

    // --- Host configuration ---

    fn load_config_cached_unlocked(&self) -> (RemoteInstanceConfig, bool) {
        let prefs_stamp = read_file_stamp(self.preferences.path());
        let identity_stamp = read_file_stamp(self.device_identity.path());
        {
            let guard = self.config_cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(ref cached) = *guard {
                if cached.prefs_stamp == prefs_stamp && cached.identity_stamp == identity_stamp {
                    return (cached.config.clone(), cached.has_explicit_lan_enabled);
                }
            }
        }

        let stored = self.preferences.load().ok().and_then(|p| p.remote_access);
        let has_explicit_lan_enabled = stored
            .as_ref()
            .and_then(|r| r.extra.get("lanEnabled"))
            .is_some_and(Value::is_boolean);
        let identity = self.device_identity.load();
        let config = if stored.is_none() && identity.is_none() {
            RemoteInstanceConfig::default()
        } else {
            let stored_ref = stored.as_ref();
            let gate_url = stored_ref
                .and_then(|s| s.gate_url.clone())
                .unwrap_or_default();
            let gateways = stored_ref
                .map(|s| decode_gateways(s, &gate_url))
                .unwrap_or_default();
            let enabled_gws: Vec<&RemoteGateway> = gateways.iter().filter(|g| g.enabled).collect();
            let norm_gate = validate_gate_url(&gate_url).unwrap_or_default();
            let (effective_enabled, effective_gate_url) = if !enabled_gws.is_empty() {
                let keep_current =
                    !norm_gate.is_empty() && enabled_gws.iter().any(|g| g.url == norm_gate);
                (
                    true,
                    if keep_current {
                        gate_url
                    } else {
                        enabled_gws[0].url.clone()
                    },
                )
            } else {
                (false, gate_url)
            };
            let lan_enabled = stored_ref
                .and_then(|s| s.extra.get("lanEnabled"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let lan_port = stored_ref
                .and_then(|s| s.extra.get("lanPort"))
                .and_then(Value::as_u64)
                .and_then(|p| u16::try_from(p).ok())
                .filter(|&p| p >= 1024)
                .unwrap_or(DEFAULT_LAN_PORT);
            let lan_host = stored_ref
                .and_then(|s| s.extra.get("lanHost"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let lan_interfaces = stored_ref.and_then(decode_lan_interfaces);

            RemoteInstanceConfig {
                enabled: effective_enabled,
                gate_url: effective_gate_url,
                server_device_id: identity
                    .as_ref()
                    .map(|i| i.device_id.clone())
                    .unwrap_or_default(),
                device_secret: identity
                    .as_ref()
                    .map(|i| i.device_secret.clone())
                    .unwrap_or_default(),
                updated_at: None,
                lan_enabled,
                lan_port,
                lan_host,
                lan_interfaces,
                gateways,
            }
        };

        let mut guard = self.config_cache.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(CachedConfig {
            prefs_stamp,
            identity_stamp,
            config: config.clone(),
            has_explicit_lan_enabled,
        });
        (config, has_explicit_lan_enabled)
    }

    /// Return whether `preferences.json` already contains an explicit `remoteAccess.lanEnabled` boolean.
    pub fn has_explicit_lan_enabled(&self) -> bool {
        let _guard = self.config_lock.lock().unwrap_or_else(|e| e.into_inner());
        self.load_config_cached_unlocked().1
    }

    pub fn get_config(&self) -> RemoteInstanceConfig {
        let _guard = self.config_lock.lock().unwrap_or_else(|e| e.into_inner());
        self.load_config_cached_unlocked().0
    }

    pub fn save_config(
        &self,
        config: RemoteInstanceConfig,
    ) -> Result<RemoteInstanceConfig, RemoteAccessError> {
        let _guard = self.config_lock.lock().unwrap_or_else(|e| e.into_inner());
        let (resolved_id, resolved_secret) =
            if !config.server_device_id.is_empty() || !config.device_secret.is_empty() {
                let id = self
                    .device_identity
                    .ensure_identity(&config.server_device_id, &config.device_secret)?;
                (id.device_id, id.device_secret)
            } else {
                (String::new(), String::new())
            };

        let enabled_gws: Vec<&RemoteGateway> =
            config.gateways.iter().filter(|g| g.enabled).collect();
        let summary_enabled = !enabled_gws.is_empty();
        let norm_current = validate_gate_url(&config.gate_url).unwrap_or_default();
        let summary_gate_url = if summary_enabled {
            if !norm_current.is_empty() && enabled_gws.iter().any(|g| g.url == norm_current) {
                config.gate_url.clone()
            } else {
                enabled_gws[0].url.clone()
            }
        } else {
            config.gate_url.clone()
        };

        let mut extra = serde_json::Map::new();
        extra.insert("lanEnabled".into(), json!(config.lan_enabled));
        extra.insert("lanPort".into(), json!(config.lan_port));
        extra.insert("lanHost".into(), json!(config.lan_host));
        if let Some(ref ifaces) = config.lan_interfaces {
            extra.insert("lanInterfaces".into(), json!(ifaces));
        }
        let gw_json: Vec<Value> = config
            .gateways
            .iter()
            .map(|gw| {
                json!({
                    "id": gw.id,
                    "label": gw.label,
                    "url": gw.url,
                    "enabled": gw.enabled,
                })
            })
            .collect();
        extra.insert("gateways".into(), Value::Array(gw_json));

        self.preferences
            .update_remote_access(StoredRemoteAccessPreferences {
                enabled: Some(summary_enabled),
                gate_url: Some(summary_gate_url.clone()),
                extra,
            })
            .map_err(|e| RemoteAccessError::Storage(e.to_string()))?;

        let saved = RemoteInstanceConfig {
            enabled: summary_enabled,
            gate_url: summary_gate_url,
            server_device_id: resolved_id,
            device_secret: resolved_secret,
            ..config
        };

        // Write-through refresh of in-memory config cache with post-write file stamps.
        let mut cached_copy = saved.clone();
        cached_copy.updated_at = None;
        let mut cache_guard = self.config_cache.lock().unwrap_or_else(|e| e.into_inner());
        *cache_guard = Some(CachedConfig {
            prefs_stamp: read_file_stamp(self.preferences.path()),
            identity_stamp: read_file_stamp(self.device_identity.path()),
            config: cached_copy,
            has_explicit_lan_enabled: true,
        });

        Ok(saved)
    }

    // --- Grants & trusted devices ---

    #[allow(clippy::too_many_arguments)]
    pub async fn create_grant(
        &self,
        grant_id: &str,
        server_device_id: &str,
        device_label: &str,
        fingerprint: &str,
        token_hash: &str,
        created_at: DateTime<Utc>,
        access_mode: AccessMode,
        client_device_id: Option<&str>,
    ) -> Result<DeviceGrant, RemoteAccessError> {
        let encoded = format_iso_utc(created_at);
        sqlx::query(
            r#"INSERT INTO remote_device_grants (
                grant_id, server_device_id, device_label, fingerprint,
                token_hash, created_at, access_mode, client_device_id
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?)"#,
        )
        .bind(grant_id)
        .bind(server_device_id)
        .bind(device_label)
        .bind(fingerprint)
        .bind(token_hash)
        .bind(&encoded)
        .bind(access_mode.as_str())
        .bind(client_device_id)
        .execute(&self.pool)
        .await
        .map_err(sqlx_err)?;

        Ok(DeviceGrant {
            grant_id: grant_id.to_string(),
            server_device_id: server_device_id.to_string(),
            access_mode,
            device_label: device_label.to_string(),
            fingerprint: fingerprint.to_string(),
            created_at: decode_dt(Some(encoded)).unwrap_or(created_at),
            first_used_at: None,
            last_seen_at: None,
            revoked_at: None,
            client_device_id: client_device_id.map(ToOwned::to_owned),
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn approve_device_grant(
        &self,
        grant_id: &str,
        server_device_id: &str,
        device_label: &str,
        fingerprint: &str,
        token_hash: &str,
        created_at: DateTime<Utc>,
        access_mode: AccessMode,
        client_device_id: Option<&str>,
        client_key_algorithm: Option<&str>,
        client_public_key: Option<&str>,
    ) -> Result<DeviceGrant, RemoteAccessError> {
        if let (Some(cid), Some(alg), Some(pk)) =
            (client_device_id, client_key_algorithm, client_public_key)
        {
            self.upsert_trusted_device(
                cid,
                server_device_id,
                device_label,
                alg,
                pk,
                fingerprint,
                created_at,
            )
            .await?;
        }
        self.create_grant(
            grant_id,
            server_device_id,
            device_label,
            fingerprint,
            token_hash,
            created_at,
            access_mode,
            client_device_id,
        )
        .await
    }

    pub async fn list_grants(
        &self,
        server_device_id: Option<&str>,
        include_revoked: bool,
    ) -> Result<Vec<DeviceGrant>, RemoteAccessError> {
        let mut sql = String::from(
            "SELECT grant_id, server_device_id, access_mode, device_label, fingerprint, created_at, first_used_at, last_seen_at, revoked_at, client_device_id FROM remote_device_grants",
        );
        let mut conds = Vec::new();
        if server_device_id.is_some() {
            conds.push("server_device_id = ?");
        }
        if !include_revoked {
            conds.push("revoked_at IS NULL");
        }
        if !conds.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&conds.join(" AND "));
        }
        sql.push_str(" ORDER BY created_at DESC, grant_id DESC");

        let mut query = sqlx::query(&sql);
        if let Some(sid) = server_device_id {
            query = query.bind(sid);
        }
        let rows = query.fetch_all(&self.pool).await.map_err(sqlx_err)?;
        Ok(rows.iter().map(row_to_grant).collect())
    }

    pub async fn verify_grant_token(
        &self,
        server_device_id: &str,
        token_hash: &str,
        now: DateTime<Utc>,
        last_seen_throttle_seconds: f64,
        access_mode: AccessMode,
    ) -> Result<Option<DeviceGrant>, RemoteAccessError> {
        let row = sqlx::query(
            r#"SELECT grant_id, server_device_id, access_mode, device_label, fingerprint,
                      created_at, first_used_at, last_seen_at, revoked_at, client_device_id
               FROM remote_device_grants
               WHERE server_device_id = ? AND token_hash = ?
                 AND access_mode = ? AND revoked_at IS NULL"#,
        )
        .bind(server_device_id)
        .bind(token_hash)
        .bind(access_mode.as_str())
        .fetch_optional(&self.pool)
        .await
        .map_err(sqlx_err)?;

        let Some(row) = row else {
            return Ok(None);
        };
        let grant = row_to_grant(&row);
        let needs_update = grant.first_used_at.is_none()
            || grant.last_seen_at.is_none_or(|ls| {
                (now - ls).num_milliseconds() as f64 / 1000.0 >= last_seen_throttle_seconds
            });
        if !needs_update {
            return Ok(Some(grant));
        }

        let encoded_now = format_iso_utc(now);
        let result = sqlx::query(
            r#"UPDATE remote_device_grants
               SET first_used_at = COALESCE(first_used_at, ?), last_seen_at = ?
               WHERE grant_id = ? AND revoked_at IS NULL"#,
        )
        .bind(&encoded_now)
        .bind(&encoded_now)
        .bind(&grant.grant_id)
        .execute(&self.pool)
        .await
        .map_err(sqlx_err)?;
        if result.rows_affected() == 0 {
            return Ok(None);
        }

        let refreshed = sqlx::query(
            r#"SELECT grant_id, server_device_id, access_mode, device_label, fingerprint,
                      created_at, first_used_at, last_seen_at, revoked_at, client_device_id
               FROM remote_device_grants WHERE grant_id = ?"#,
        )
        .bind(&grant.grant_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(sqlx_err)?;
        Ok(refreshed.as_ref().map(row_to_grant))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn upsert_trusted_device(
        &self,
        client_device_id: &str,
        server_device_id: &str,
        device_label: &str,
        key_algorithm: &str,
        public_key: &str,
        fingerprint: &str,
        now: DateTime<Utc>,
    ) -> Result<TrustedDevice, RemoteAccessError> {
        let encoded_now = format_iso_utc(now);
        let row = sqlx::query(
            r#"INSERT INTO remote_trusted_devices (
                client_device_id, server_device_id, device_label, key_algorithm,
                public_key, fingerprint, created_at, last_seen_at, revoked_at
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, NULL)
            ON CONFLICT(client_device_id) DO UPDATE SET
                server_device_id = excluded.server_device_id,
                device_label = excluded.device_label,
                key_algorithm = excluded.key_algorithm,
                public_key = excluded.public_key,
                fingerprint = excluded.fingerprint,
                last_seen_at = excluded.last_seen_at,
                revoked_at = NULL
            RETURNING *"#,
        )
        .bind(client_device_id)
        .bind(server_device_id)
        .bind(device_label)
        .bind(key_algorithm)
        .bind(public_key)
        .bind(fingerprint)
        .bind(&encoded_now)
        .bind(&encoded_now)
        .fetch_one(&self.pool)
        .await
        .map_err(sqlx_err)?;
        Ok(row_to_trusted_device(&row))
    }

    pub async fn get_trusted_device(
        &self,
        client_device_id: &str,
    ) -> Result<Option<TrustedDevice>, RemoteAccessError> {
        let row = sqlx::query("SELECT * FROM remote_trusted_devices WHERE client_device_id = ?")
            .bind(client_device_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(sqlx_err)?;
        Ok(row.as_ref().map(row_to_trusted_device))
    }

    pub async fn touch_trusted_device(
        &self,
        client_device_id: &str,
        now: DateTime<Utc>,
    ) -> Result<(), RemoteAccessError> {
        let encoded_now = format_iso_utc(now);
        sqlx::query(
            "UPDATE remote_trusted_devices SET last_seen_at = ? WHERE client_device_id = ? AND revoked_at IS NULL",
        )
        .bind(&encoded_now)
        .bind(client_device_id)
        .execute(&self.pool)
        .await
        .map_err(sqlx_err)?;
        Ok(())
    }

    pub async fn revoke_grant_and_device(
        &self,
        grant_id: &str,
        revoked_at: DateTime<Utc>,
    ) -> Result<(Option<DeviceGrant>, Vec<DeviceGrant>), RemoteAccessError> {
        let encoded_rev = format_iso_utc(revoked_at);
        let row = sqlx::query(
            r#"SELECT grant_id, server_device_id, access_mode, device_label, fingerprint,
                      created_at, first_used_at, last_seen_at, revoked_at, client_device_id
               FROM remote_device_grants WHERE grant_id = ?"#,
        )
        .bind(grant_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(sqlx_err)?;
        let Some(row) = row else {
            return Ok((None, Vec::new()));
        };
        let initial = row_to_grant(&row);
        if initial.revoked_at.is_none() {
            sqlx::query(
                "UPDATE remote_device_grants SET revoked_at = ? WHERE grant_id = ? AND revoked_at IS NULL",
            )
            .bind(&encoded_rev)
            .bind(grant_id)
            .execute(&self.pool)
            .await
            .map_err(sqlx_err)?;
        }
        let updated_row = sqlx::query(
            r#"SELECT grant_id, server_device_id, access_mode, device_label, fingerprint,
                      created_at, first_used_at, last_seen_at, revoked_at, client_device_id
               FROM remote_device_grants WHERE grant_id = ?"#,
        )
        .bind(grant_id)
        .fetch_one(&self.pool)
        .await
        .map_err(sqlx_err)?;
        let revoked = row_to_grant(&updated_row);
        let mut all_revoked = vec![revoked.clone()];

        if let Some(ref cid) = revoked.client_device_id {
            sqlx::query(
                "UPDATE remote_trusted_devices SET revoked_at = COALESCE(revoked_at, ?) WHERE client_device_id = ? AND server_device_id = ?",
            )
            .bind(&encoded_rev)
            .bind(cid)
            .bind(&revoked.server_device_id)
            .execute(&self.pool)
            .await
            .map_err(sqlx_err)?;

            let extra_rows = sqlx::query(
                r#"UPDATE remote_device_grants SET revoked_at = ?
                   WHERE client_device_id = ? AND server_device_id = ? AND revoked_at IS NULL
                   RETURNING grant_id, server_device_id, access_mode, device_label, fingerprint,
                             created_at, first_used_at, last_seen_at, revoked_at, client_device_id"#,
            )
            .bind(&encoded_rev)
            .bind(cid)
            .bind(&revoked.server_device_id)
            .fetch_all(&self.pool)
            .await
            .map_err(sqlx_err)?;
            for extra in &extra_rows {
                let g = row_to_grant(extra);
                if g.grant_id != revoked.grant_id {
                    all_revoked.push(g);
                }
            }
        }
        Ok((Some(revoked), all_revoked))
    }

    // --- Peer targets ---

    pub async fn list_peers(&self) -> Result<Vec<RemotePeerTarget>, RemoteAccessError> {
        let rows = sqlx::query("SELECT * FROM remote_peer_targets ORDER BY created_at, target_id")
            .fetch_all(&self.pool)
            .await
            .map_err(sqlx_err)?;
        Ok(rows.iter().map(row_to_peer).collect())
    }

    pub async fn get_peer(&self, target_id: &str) -> Result<RemotePeerTarget, RemoteAccessError> {
        let row = sqlx::query("SELECT * FROM remote_peer_targets WHERE target_id = ?")
            .bind(target_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(sqlx_err)?;
        row.as_ref()
            .map(row_to_peer)
            .ok_or_else(|| RemoteAccessError::PeerNotFound(target_id.to_string()))
    }

    pub async fn list_peers_by_server_device(
        &self,
        server_device_id: &str,
    ) -> Result<Vec<RemotePeerTarget>, RemoteAccessError> {
        if server_device_id.is_empty() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(
            "SELECT * FROM remote_peer_targets WHERE server_device_id = ? ORDER BY created_at, target_id",
        )
        .bind(server_device_id)
        .fetch_all(&self.pool)
        .await
        .map_err(sqlx_err)?;
        Ok(rows.iter().map(row_to_peer).collect())
    }

    pub async fn upsert_peer(
        &self,
        request: &CreatePeerRequest,
        probed_server_device_id: &str,
        remote_label: Option<&str>,
    ) -> Result<RemotePeerTarget, RemoteAccessError> {
        let effective_id = if !request.server_device_id.is_empty() {
            request.server_device_id.as_str()
        } else {
            probed_server_device_id
        };
        let now = format_iso_utc(Utc::now());

        let existing = if request.mode == AccessMode::Lan {
            let mut found = None;
            if !effective_id.is_empty() {
                found = sqlx::query(
                    "SELECT * FROM remote_peer_targets WHERE mode='lan' AND base_url=? AND server_device_id=? ORDER BY created_at, target_id LIMIT 1",
                )
                .bind(&request.base_url)
                .bind(effective_id)
                .fetch_optional(&self.pool)
                .await
                .map_err(sqlx_err)?;
                if found.is_none() {
                    if let Some(subnet_key) = lan_ipv4_subnet_key(&request.base_url) {
                        let lan_rows = sqlx::query(
                            "SELECT * FROM remote_peer_targets WHERE mode='lan' AND server_device_id=? ORDER BY created_at, target_id",
                        )
                        .bind(effective_id)
                        .fetch_all(&self.pool)
                        .await
                        .map_err(sqlx_err)?;
                        for row in lan_rows {
                            let url: String = row.get("base_url");
                            if lan_ipv4_subnet_key(&url) == Some(subnet_key.clone()) {
                                found = Some(row);
                                break;
                            }
                        }
                    }
                }
            }
            if found.is_none() {
                let sql = if !effective_id.is_empty() {
                    "SELECT * FROM remote_peer_targets WHERE mode='lan' AND base_url=? AND server_device_id='' ORDER BY created_at, target_id LIMIT 1"
                } else {
                    "SELECT * FROM remote_peer_targets WHERE mode='lan' AND base_url=? ORDER BY created_at, target_id LIMIT 1"
                };
                found = sqlx::query(sql)
                    .bind(&request.base_url)
                    .fetch_optional(&self.pool)
                    .await
                    .map_err(sqlx_err)?;
            }
            found
        } else {
            sqlx::query(
                "SELECT * FROM remote_peer_targets WHERE mode='gate' AND base_url=? AND server_device_id=? ORDER BY created_at, target_id LIMIT 1",
            )
            .bind(&request.base_url)
            .bind(effective_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(sqlx_err)?
        };

        if let Some(row) = existing {
            let mut target = row_to_peer(&row);
            let next_id = if target.server_device_id.is_empty() {
                effective_id.to_string()
            } else {
                target.server_device_id.clone()
            };
            let siblings = self.list_peers_by_server_device(&next_id).await?;
            let inherited = resolve_existing_device_label(&siblings, Some(&target.target_id));
            let next_label = if request.has_explicit_label {
                Some(request.label.clone())
            } else if target.label == target.base_url {
                inherited
                    .or_else(|| remote_label.map(ToOwned::to_owned))
                    .filter(|l| l != &target.label)
            } else {
                None
            };
            if request.base_url != target.base_url
                || next_id != target.server_device_id
                || next_label.is_some()
            {
                let updated = sqlx::query(
                    "UPDATE remote_peer_targets SET base_url=?, label=COALESCE(?, label), server_device_id=?, updated_at=? WHERE target_id=? RETURNING *",
                )
                .bind(&request.base_url)
                .bind(next_label.as_deref())
                .bind(&next_id)
                .bind(&now)
                .bind(&target.target_id)
                .fetch_one(&self.pool)
                .await
                .map_err(sqlx_err)?;
                target = row_to_peer(&updated);
            }
            if request.has_explicit_label && !next_id.is_empty() && !siblings.is_empty() {
                sqlx::query(
                    "UPDATE remote_peer_targets SET label=?, updated_at=? WHERE server_device_id=?",
                )
                .bind(&request.label)
                .bind(&now)
                .bind(&next_id)
                .execute(&self.pool)
                .await
                .map_err(sqlx_err)?;
                return self.get_peer(&target.target_id).await;
            }
            return Ok(target);
        }

        let siblings = self.list_peers_by_server_device(effective_id).await?;
        let inherited = resolve_existing_device_label(&siblings, None);
        let initial_label = if request.has_explicit_label {
            request.label.clone()
        } else if let Some(inh) = inherited {
            inh
        } else if request.mode == AccessMode::Lan {
            remote_label
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| request.label.clone())
        } else {
            request.label.clone()
        };
        let target_id = random_hex_32();
        let created = sqlx::query(
            r#"INSERT INTO remote_peer_targets
               (target_id, label, mode, base_url, server_device_id, created_at, updated_at)
               VALUES (?, ?, ?, ?, ?, ?, ?) RETURNING *"#,
        )
        .bind(&target_id)
        .bind(&initial_label)
        .bind(request.mode.as_str())
        .bind(&request.base_url)
        .bind(effective_id)
        .bind(&now)
        .bind(&now)
        .fetch_one(&self.pool)
        .await
        .map_err(sqlx_err)?;
        if request.has_explicit_label && !effective_id.is_empty() && !siblings.is_empty() {
            sqlx::query(
                "UPDATE remote_peer_targets SET label=?, updated_at=? WHERE server_device_id=?",
            )
            .bind(&request.label)
            .bind(&now)
            .bind(effective_id)
            .execute(&self.pool)
            .await
            .map_err(sqlx_err)?;
            return self.get_peer(&target_id).await;
        }
        Ok(row_to_peer(&created))
    }

    pub async fn rename_peer(
        &self,
        target_id: &str,
        label: &str,
    ) -> Result<RemotePeerTarget, RemoteAccessError> {
        let now = format_iso_utc(Utc::now());
        let row = sqlx::query(
            "UPDATE remote_peer_targets SET label=?, updated_at=? WHERE target_id=? RETURNING *",
        )
        .bind(label)
        .bind(&now)
        .bind(target_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(sqlx_err)?;
        let Some(row) = row else {
            return Err(RemoteAccessError::PeerNotFound(target_id.to_string()));
        };
        let target = row_to_peer(&row);
        if !target.server_device_id.is_empty() {
            sqlx::query(
                "UPDATE remote_peer_targets SET label=?, updated_at=? WHERE server_device_id=?",
            )
            .bind(label)
            .bind(&now)
            .bind(&target.server_device_id)
            .execute(&self.pool)
            .await
            .map_err(sqlx_err)?;
        }
        Ok(target)
    }

    pub async fn delete_peer_scope(
        &self,
        target_id: &str,
        scope: &str,
    ) -> Result<Vec<String>, RemoteAccessError> {
        if scope == "device" {
            let row =
                sqlx::query("SELECT server_device_id FROM remote_peer_targets WHERE target_id=?")
                    .bind(target_id)
                    .fetch_optional(&self.pool)
                    .await
                    .map_err(sqlx_err)?;
            let Some(row) = row else {
                return Err(RemoteAccessError::PeerNotFound(target_id.to_string()));
            };
            let sid: String = row.get("server_device_id");
            if !sid.is_empty() {
                let deleted = sqlx::query(
                    "DELETE FROM remote_peer_targets WHERE server_device_id=? RETURNING target_id",
                )
                .bind(&sid)
                .fetch_all(&self.pool)
                .await
                .map_err(sqlx_err)?;
                return Ok(deleted.into_iter().map(|r| r.get("target_id")).collect());
            }
        }
        let res = sqlx::query("DELETE FROM remote_peer_targets WHERE target_id=?")
            .bind(target_id)
            .execute(&self.pool)
            .await
            .map_err(sqlx_err)?;
        if res.rows_affected() == 0 {
            return Err(RemoteAccessError::PeerNotFound(target_id.to_string()));
        }
        Ok(vec![target_id.to_string()])
    }

    /// Remove stale LAN endpoints at `base_url` belonging to another device that still has at least
    /// one other endpoint configured (aligned with Python `reclaim_stale_lan_base_url`).
    pub async fn reclaim_stale_lan_base_url(
        &self,
        base_url: &str,
        owner_server_device_id: &str,
    ) -> Result<Vec<String>, RemoteAccessError> {
        if owner_server_device_id.is_empty() {
            return Ok(Vec::new());
        }
        let stale_rows = sqlx::query(
            "SELECT target_id, server_device_id FROM remote_peer_targets
             WHERE mode='lan' AND base_url=? AND server_device_id != ''
               AND server_device_id != ?
             ORDER BY created_at, target_id",
        )
        .bind(base_url)
        .bind(owner_server_device_id)
        .fetch_all(&self.pool)
        .await
        .map_err(sqlx_err)?;

        let mut removed_ids = Vec::new();
        for row in stale_rows {
            let stale_target_id: String = row.get("target_id");
            let stale_server_device_id: String = row.get("server_device_id");
            let has_other: Option<i64> = sqlx::query_scalar(
                "SELECT 1 FROM remote_peer_targets
                 WHERE server_device_id=? AND target_id != ? LIMIT 1",
            )
            .bind(&stale_server_device_id)
            .bind(&stale_target_id)
            .fetch_optional(&self.pool)
            .await
            .map_err(sqlx_err)?;
            if has_other.is_none() {
                continue;
            }
            sqlx::query("DELETE FROM remote_peer_targets WHERE target_id=?")
                .bind(&stale_target_id)
                .execute(&self.pool)
                .await
                .map_err(sqlx_err)?;
            removed_ids.push(stale_target_id);
        }
        Ok(removed_ids)
    }

    pub async fn save_peer_access(
        &self,
        previous: &RemotePeerTarget,
        server_device_id: &str,
        status: PeerStatus,
        grant_id: Option<&str>,
        token: Option<&str>,
        label: Option<&str>,
    ) -> Result<RemotePeerTarget, RemoteAccessError> {
        let now = format_iso_utc(Utc::now());
        let last_used = (status == PeerStatus::Authorized).then_some(now.as_str());
        let row = sqlx::query(
            r#"UPDATE remote_peer_targets
               SET label=COALESCE(?,label), server_device_id=?, status=?, grant_id=?,
                   grant_token=?, updated_at=?, last_used_at=COALESCE(?,last_used_at)
               WHERE target_id=? AND grant_token IS ? AND grant_id IS ? AND status=?
                   AND server_device_id IN ('',?)
               RETURNING *"#,
        )
        .bind(label)
        .bind(server_device_id)
        .bind(status.as_str())
        .bind(grant_id)
        .bind(token)
        .bind(&now)
        .bind(last_used)
        .bind(&previous.target_id)
        .bind(previous.grant_token.as_deref())
        .bind(previous.grant_id.as_deref())
        .bind(previous.status.as_str())
        .bind(server_device_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(sqlx_err)?;

        match row {
            Some(r) => Ok(row_to_peer(&r)),
            None => {
                let _ = self.get_peer(&previous.target_id).await?;
                Err(RemoteAccessError::PeerConflict(previous.target_id.clone()))
            }
        }
    }
}

// --- Coordinators ---

struct PairingState {
    pending: Vec<(String, PendingPairing)>,
    in_flight: HashSet<String>,
    decided: VecDeque<(String, bool)>,
    generation: u64,
}

pub struct PairingCoordinator {
    store: RemoteAccessStore,
    state: Mutex<PairingState>,
}

impl PairingCoordinator {
    pub fn new(store: RemoteAccessStore) -> Self {
        Self {
            store,
            state: Mutex::new(PairingState {
                pending: Vec::new(),
                in_flight: HashSet::new(),
                decided: VecDeque::new(),
                generation: 0,
            }),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn validate_pairing_proof(
        &self,
        server_device_id: &str,
        access_mode: AccessMode,
        client_device_id: Option<&str>,
        client_key_algorithm: Option<&str>,
        client_public_key: Option<&str>,
        client_proof: Option<&str>,
        client_proof_issued_at: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<Option<String>, RemoteAccessError> {
        let fields = [
            client_device_id,
            client_key_algorithm,
            client_public_key,
            client_proof,
            client_proof_issued_at,
        ];
        if fields.iter().all(|f| f.is_none_or(str::is_empty)) {
            return Ok(None);
        }
        let (Some(cid), Some(alg), Some(pk), Some(proof), Some(ts)) = (
            client_device_id.filter(|s| !s.is_empty()),
            client_key_algorithm.filter(|s| !s.is_empty()),
            client_public_key.filter(|s| !s.is_empty()),
            client_proof.filter(|s| !s.is_empty()),
            client_proof_issued_at.filter(|s| !s.is_empty()),
        ) else {
            return Err(RemoteAccessError::device_auth(
                400,
                "invalid_device_auth",
                "Incomplete device pairing identity",
            ));
        };
        verify_pairing_proof(server_device_id, access_mode, cid, alg, pk, proof, ts, now).map(Some)
    }

    pub fn register_pair_request(
        &self,
        mut pending: PendingPairing,
        config: &RemoteInstanceConfig,
        verified_proof: bool,
        now: DateTime<Utc>,
    ) -> bool {
        if pending.expires_at <= now {
            return false;
        }
        let max_exp = now + Duration::seconds(MAX_PAIRING_TTL_SECONDS);
        if pending.expires_at > max_exp {
            pending.expires_at = max_exp;
        }
        if !config.mode_enabled(pending.access_mode)
            || config.server_device_id != pending.server_device_id
        {
            return false;
        }
        if pending.access_mode == AccessMode::Gate {
            if let Some(ref gw_id) = pending.gateway_id {
                if !config.gateway_enabled(gw_id) {
                    return false;
                }
            }
        }
        if !verified_proof {
            match self.validate_pairing_proof(
                &pending.server_device_id,
                pending.access_mode,
                pending.client_device_id.as_deref(),
                pending.client_key_algorithm.as_deref(),
                pending.client_public_key.as_deref(),
                pending.client_proof.as_deref(),
                pending.client_proof_issued_at.as_deref(),
                now,
            ) {
                Ok(Some(fp)) => pending.fingerprint = fp,
                Ok(None) => {}
                Err(_) => return false,
            }
        }

        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.pending.retain(|(_, item)| item.expires_at > now);
        if st.decided.iter().any(|(id, _)| id == &pending.request_id)
            || st.pending.iter().any(|(id, _)| id == &pending.request_id)
            || st.in_flight.contains(&pending.request_id)
        {
            return false;
        }
        let req_id = pending.request_id.clone();
        st.pending.push((req_id, pending));
        true
    }

    pub async fn approve_pairing(
        &self,
        request_id: &str,
        now: DateTime<Utc>,
    ) -> Result<(PendingPairing, PairingApprovalResult), RemoteAccessError> {
        let (pending, expired, generation) = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.decided.iter().any(|(id, _)| id == request_id)
                || st.in_flight.contains(request_id)
            {
                return Err(RemoteAccessError::PairingAlreadyDecided(
                    request_id.to_string(),
                ));
            }
            let pos = st.pending.iter().position(|(id, _)| id == request_id);
            let pending = pos.map(|idx| st.pending.remove(idx).1);
            st.pending.retain(|(_, item)| item.expires_at > now);
            let Some(pending) = pending else {
                return Err(RemoteAccessError::PairingNotFound(request_id.to_string()));
            };
            let is_expired = pending.expires_at <= now;
            if is_expired {
                record_decided(&mut st.decided, request_id, false);
            } else {
                st.in_flight.insert(request_id.to_string());
            }
            (pending, is_expired, st.generation)
        };
        if expired {
            return Err(RemoteAccessError::PairingExpired(request_id.to_string()));
        }

        let raw_token = generate_device_token();
        let grant_id = generate_grant_id();
        let grant_res = self
            .store
            .approve_device_grant(
                &grant_id,
                &pending.server_device_id,
                &pending.device_label,
                &pending.fingerprint,
                &hash_token(&raw_token),
                now,
                pending.access_mode,
                pending.client_device_id.as_deref(),
                pending.client_key_algorithm.as_deref(),
                pending.client_public_key.as_deref(),
            )
            .await;

        let grant = match grant_res {
            Ok(g) => g,
            Err(err) => {
                let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
                st.in_flight.remove(request_id);
                if st.generation == generation && pending.expires_at > Utc::now() {
                    st.pending.push((request_id.to_string(), pending));
                }
                return Err(err);
            }
        };

        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.in_flight.remove(request_id);
            record_decided(&mut st.decided, request_id, true);
        }

        let result = PairingApprovalResult {
            request_id: request_id.to_string(),
            approved: true,
            grant: Some(grant),
            device_token: Some(raw_token),
        };
        Ok((pending, result))
    }

    pub fn reject_pairing(
        &self,
        request_id: &str,
        now: DateTime<Utc>,
    ) -> Result<(PendingPairing, PairingApprovalResult, bool), RemoteAccessError> {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if st.decided.iter().any(|(id, _)| id == request_id) || st.in_flight.contains(request_id) {
            return Err(RemoteAccessError::PairingAlreadyDecided(
                request_id.to_string(),
            ));
        }
        let pos = st.pending.iter().position(|(id, _)| id == request_id);
        let pending = pos.map(|idx| st.pending.remove(idx).1);
        st.pending.retain(|(_, item)| item.expires_at > now);
        let Some(pending) = pending else {
            return Err(RemoteAccessError::PairingNotFound(request_id.to_string()));
        };
        let expired = pending.expires_at <= now;
        record_decided(&mut st.decided, request_id, false);
        Ok((
            pending,
            PairingApprovalResult {
                request_id: request_id.to_string(),
                approved: false,
                grant: None,
                device_token: None,
            },
            expired,
        ))
    }

    pub fn list_pending(&self, now: DateTime<Utc>) -> Vec<PendingPairing> {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.pending.retain(|(_, item)| item.expires_at > now);
        let mut list: Vec<PendingPairing> = st.pending.iter().map(|(_, p)| p.clone()).collect();
        list.sort_by(|a, b| (a.received_at, &a.request_id).cmp(&(b.received_at, &b.request_id)));
        list
    }

    pub fn clear_all(&self) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.pending.clear();
        st.generation += 1;
    }

    pub fn clear_mode(&self, mode: AccessMode) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.generation += 1;
        st.pending.retain(|(_, item)| item.access_mode != mode);
    }

    pub fn clear_gateway(&self, gateway_id: &str) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.generation += 1;
        st.pending.retain(|(_, item)| {
            !(item.access_mode == AccessMode::Gate
                && item.gateway_id.as_deref() == Some(gateway_id))
        });
    }
}

fn record_decided(decided: &mut VecDeque<(String, bool)>, request_id: &str, approved: bool) {
    decided.retain(|(id, _)| id != request_id);
    decided.push_back((request_id.to_string(), approved));
    while decided.len() > MAX_DECIDED_HISTORY {
        decided.pop_front();
    }
}

struct PendingAuthChallenge {
    challenge_id: String,
    nonce: String,
    server_device_id: String,
    access_mode: AccessMode,
    client_device_id: String,
    expires_at: DateTime<Utc>,
}

pub struct DeviceAuthCoordinator {
    store: RemoteAccessStore,
    last_seen_throttle_seconds: f64,
    challenges: Mutex<VecDeque<PendingAuthChallenge>>,
    session_revoked: Mutex<VecDeque<DeviceGrant>>,
}

impl DeviceAuthCoordinator {
    pub fn new(store: RemoteAccessStore, last_seen_throttle_seconds: f64) -> Self {
        Self {
            store,
            last_seen_throttle_seconds: last_seen_throttle_seconds.max(0.0),
            challenges: Mutex::new(VecDeque::new()),
            session_revoked: Mutex::new(VecDeque::new()),
        }
    }

    pub async fn verify_grant_token(
        &self,
        server_device_id: &str,
        grant_token: &str,
        access_mode: AccessMode,
        now: DateTime<Utc>,
    ) -> Option<DeviceGrant> {
        if server_device_id.is_empty() || grant_token.is_empty() {
            return None;
        }
        let config = self.store.get_config();
        if !config.mode_enabled(access_mode) || config.server_device_id != server_device_id {
            return None;
        }
        self.store
            .verify_grant_token(
                server_device_id,
                &hash_token(grant_token),
                now,
                self.last_seen_throttle_seconds,
                access_mode,
            )
            .await
            .ok()
            .flatten()
    }

    async fn require_trusted_device(
        &self,
        client_device_id: &str,
        access_mode: AccessMode,
        expected_server_device_id: Option<&str>,
    ) -> Result<(RemoteInstanceConfig, TrustedDevice), RemoteAccessError> {
        let config = self.store.get_config();
        let target_id = expected_server_device_id.unwrap_or(&config.server_device_id);
        if !config.mode_enabled(access_mode)
            || config.server_device_id.is_empty()
            || config.server_device_id != target_id
        {
            return Err(RemoteAccessError::device_auth(
                503,
                "device_offline",
                "Target access mode is disabled",
            ));
        }
        let trusted = self.store.get_trusted_device(client_device_id).await?;
        let Some(trusted) = trusted else {
            return Err(RemoteAccessError::device_auth(
                401,
                "device_not_trusted",
                "Device is not trusted",
            ));
        };
        if trusted.server_device_id != target_id || trusted.revoked_at.is_some() {
            return Err(RemoteAccessError::device_auth(
                401,
                "device_not_trusted",
                "Device is not trusted",
            ));
        }
        Ok((config, trusted))
    }

    pub async fn issue_challenge(
        &self,
        client_device_id: &str,
        access_mode: AccessMode,
        now: DateTime<Utc>,
    ) -> Result<DeviceAuthChallenge, RemoteAccessError> {
        if !is_valid_client_device_id(client_device_id) {
            return Err(RemoteAccessError::device_auth(
                400,
                "invalid_device_auth",
                "Invalid device auth parameters",
            ));
        }
        let (config, _) = self
            .require_trusted_device(client_device_id, access_mode, None)
            .await?;

        let challenge_id = format!("chl_{}", random_hex_32());
        let nonce = generate_device_token();
        let expires_at = now + Duration::seconds(DEVICE_AUTH_CHALLENGE_TTL_SECONDS);

        {
            let mut list = self.challenges.lock().unwrap_or_else(|e| e.into_inner());
            list.retain(|c| c.expires_at > now);
            while list.len() >= MAX_AUTH_CHALLENGES {
                list.pop_front();
            }
            list.push_back(PendingAuthChallenge {
                challenge_id: challenge_id.clone(),
                nonce: nonce.clone(),
                server_device_id: config.server_device_id.clone(),
                access_mode,
                client_device_id: client_device_id.to_string(),
                expires_at,
            });
        }

        Ok(DeviceAuthChallenge {
            challenge_id,
            nonce,
            server_device_id: config.server_device_id,
            expires_at,
        })
    }

    pub async fn exchange_challenge(
        &self,
        challenge_id: &str,
        client_device_id: &str,
        signature: &str,
        access_mode: AccessMode,
        now: DateTime<Utc>,
    ) -> Result<(DeviceGrant, String), RemoteAccessError> {
        if challenge_id.is_empty()
            || challenge_id.len() > 128
            || !is_valid_client_device_id(client_device_id)
            || signature.is_empty()
            || signature.len() > 512
        {
            return Err(RemoteAccessError::device_auth(
                400,
                "invalid_device_auth",
                "Invalid device auth exchange payload",
            ));
        }
        let challenge = {
            let mut list = self.challenges.lock().unwrap_or_else(|e| e.into_inner());
            list.retain(|c| c.expires_at > now);
            list.iter()
                .position(|c| c.challenge_id == challenge_id)
                .and_then(|idx| list.remove(idx))
        };
        let Some(challenge) = challenge else {
            return Err(RemoteAccessError::device_auth(
                410,
                "auth_challenge_expired",
                "Auth challenge expired or missing",
            ));
        };
        if challenge.expires_at <= now {
            return Err(RemoteAccessError::device_auth(
                410,
                "auth_challenge_expired",
                "Auth challenge expired or missing",
            ));
        }
        if challenge.access_mode != access_mode || challenge.client_device_id != client_device_id {
            return Err(RemoteAccessError::device_auth(
                401,
                "invalid_device_signature",
                "Challenge does not match device or mode",
            ));
        }
        let (_, trusted) = self
            .require_trusted_device(
                client_device_id,
                access_mode,
                Some(&challenge.server_device_id),
            )
            .await?;

        if !verify_device_auth_signature(
            &trusted.public_key,
            challenge_id,
            &challenge.nonce,
            &challenge.server_device_id,
            access_mode,
            client_device_id,
            signature,
        ) {
            return Err(RemoteAccessError::device_auth(
                401,
                "invalid_device_signature",
                "Invalid device signature",
            ));
        }

        self.store
            .touch_trusted_device(client_device_id, now)
            .await?;
        let raw_token = generate_device_token();
        let grant = self
            .store
            .create_grant(
                &generate_grant_id(),
                &challenge.server_device_id,
                &trusted.device_label,
                &trusted.fingerprint,
                &hash_token(&raw_token),
                now,
                access_mode,
                Some(client_device_id),
            )
            .await?;
        Ok((grant, raw_token))
    }

    pub fn record_revoked_grants(&self, revoked: &[DeviceGrant]) {
        let mut list = self
            .session_revoked
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for grant in revoked {
            list.retain(|g| g.grant_id != grant.grant_id);
            list.push_back(grant.clone());
        }
        while list.len() > MAX_SESSION_REVOKED_GRANTS {
            list.pop_front();
        }
    }

    pub fn snapshot_session_revoked_grants(&self) -> Vec<DeviceGrant> {
        self.session_revoked
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect()
    }

    pub fn clear_all_challenges(&self) {
        self.challenges
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    pub fn clear_mode_challenges(&self, mode: AccessMode) {
        self.challenges
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|c| c.access_mode != mode);
    }
}

#[cfg(test)]
mod cache_tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn config_cache_is_write_through_and_invalidates_on_external_disk_change() {
        let dir = tempdir().unwrap();
        let store = RemoteAccessStore::open(dir.path().join("ra.db"), None, None)
            .await
            .unwrap();

        let initial = store.get_config();
        assert!(!initial.lan_enabled);
        assert!(store
            .config_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some());

        let saved = store
            .save_config(RemoteInstanceConfig {
                lan_enabled: true,
                lan_port: 19234,
                server_device_id: "srv_cache_01".to_string(),
                device_secret: "secret_value_1".to_string(),
                ..initial
            })
            .unwrap();
        assert_eq!(saved.server_device_id, "srv_cache_01");
        assert!(store.has_explicit_lan_enabled());
        assert_eq!(store.get_config().lan_port, 19234);

        // External disk update to preferences.json must invalidate the stamp and reload.
        let prefs_path = dir.path().join("preferences.json");
        let raw = std::fs::read_to_string(&prefs_path).unwrap();
        let updated = raw.replace("19234", "19555");
        let tmp_path = dir.path().join("preferences.json.ext");
        std::fs::write(&tmp_path, &updated).unwrap();
        std::fs::rename(&tmp_path, &prefs_path).unwrap();

        assert_eq!(store.get_config().lan_port, 19555);
    }
}
