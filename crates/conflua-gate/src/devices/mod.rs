//! SQLite (WAL) device credential and telemetry store with automatic legacy `instances.json` import.

pub mod queries;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::time::Duration;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, SecondsFormat, Utc};
use conflua_protocol::is_valid_server_device_id;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Row, SqlitePool};
use subtle::ConstantTimeEq;
use thiserror::Error;

pub use queries::{DevicePage, OverviewAggregates, OverviewFilter, OverviewStatusFilter};

const SHA256_PREFIX: &str = "sha256:";
const MIN_AUTO_REGISTER_SECRET_LEN: usize = 16;
const MAX_APP_VERSION_LEN: usize = 64;
const MAX_PLATFORM_META_LEN: usize = 32;
const SQLITE_BUSY_TIMEOUT_SECS: u64 = 5;
const SQLITE_READ_MAX_CONNECTIONS: u32 = 8;
const MIGRATION_0001_SQL: &str = include_str!("../../migrations/0001_initial.sql");

#[derive(Debug, Error)]
pub enum DeviceStoreError {
    #[error("device already exists: {0}")]
    Exists(String),
    #[error("device not found: {0}")]
    NotFound(String),
    #[error("device is revoked: {0}")]
    Revoked(String),
    #[error("invalid device identifier: {0}")]
    InvalidDevice(String),
    #[error("{0}")]
    Io(String),
}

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
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("unknown") {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceRecord {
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
    #[serde(default)]
    pub revision: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceSummary {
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

/// Legacy JSON format (`instances.json` written by earlier Gate versions) used only for one-time import.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyPersistedDevices {
    #[serde(default, alias = "devices")]
    instances: HashMap<String, DeviceRecord>,
}

/// Derive the sibling SQLite path when a legacy `.json` file path is passed.
pub fn resolve_sqlite_path_and_legacy_source(path: &Path) -> (PathBuf, Option<PathBuf>) {
    let is_json = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"));
    if is_json {
        (path.with_extension("db"), Some(path.to_path_buf()))
    } else {
        (path.to_path_buf(), None)
    }
}

/// Thread-safe SQLite WAL device store with a write-through active ID index
/// so hot-path proxy device checks stay O(1) in-memory without database queries.
pub struct DeviceStore {
    db_path: Option<PathBuf>,
    write_pool: SqlitePool,
    read_pool: SqlitePool,
    is_split: bool,
    active_ids: RwLock<HashSet<String>>,
}

impl DeviceStore {
    pub async fn new_memory<I, K, V>(initial: I) -> Result<Self, DeviceStoreError>
    where
        I: IntoIterator<Item = (K, V)>,
        K: Into<String>,
        V: Into<String>,
    {
        let opts = SqliteConnectOptions::new()
            .in_memory(true)
            .busy_timeout(Duration::from_secs(SQLITE_BUSY_TIMEOUT_SECS));
        let pool = SqlitePoolOptions::new()
            .min_connections(1)
            .max_connections(1)
            .connect_with(opts)
            .await
            .map_err(|err| DeviceStoreError::Io(format!("open in-memory sqlite: {err}")))?;

        apply_migrations(&pool).await?;

        let now = Utc::now();
        let now_str = format_utc_ts(now);
        let mut active = HashSet::new();
        let mut tx = pool
            .begin()
            .await
            .map_err(|err| DeviceStoreError::Io(format!("begin seed tx: {err}")))?;
        for (raw_id, raw_secret) in initial {
            let id = raw_id.into();
            let secret = raw_secret.into();
            if !is_valid_server_device_id(&id) {
                return Err(DeviceStoreError::InvalidDevice(id));
            }
            if secret.trim().is_empty() {
                return Err(DeviceStoreError::Io(format!(
                    "empty secret for device {id}"
                )));
            }
            let secret_hash = hash_secret(&secret);
            sqlx::query(
                "INSERT INTO gate_devices (
                    server_device_id, secret_hash, revoked, created_at, updated_at, revision
                 ) VALUES (?, ?, 0, ?, ?, 0)",
            )
            .bind(&id)
            .bind(&secret_hash)
            .bind(&now_str)
            .bind(&now_str)
            .execute(&mut *tx)
            .await
            .map_err(|err| DeviceStoreError::Io(format!("seed device {id}: {err}")))?;
            active.insert(id);
        }
        tx.commit()
            .await
            .map_err(|err| DeviceStoreError::Io(format!("commit seed tx: {err}")))?;

        Ok(Self {
            db_path: None,
            write_pool: pool.clone(),
            read_pool: pool,
            is_split: false,
            active_ids: RwLock::new(active),
        })
    }

    /// Open a SQLite device store. If `path` ends with `.json`, opens the sibling `.db`
    /// file and performs an idempotent one-time import from the legacy JSON file if present.
    pub async fn open(path: impl AsRef<Path>) -> Result<Self, DeviceStoreError> {
        let (db_path, legacy_json) = resolve_sqlite_path_and_legacy_source(path.as_ref());
        Self::open_with_legacy_json(db_path, legacy_json).await
    }

    /// Open a SQLite store at `db_path` and optionally perform an idempotent one-time import
    /// from `legacy_json_path` if that file exists on disk.
    pub async fn open_with_legacy_json(
        db_path: impl AsRef<Path>,
        legacy_json_path: Option<PathBuf>,
    ) -> Result<Self, DeviceStoreError> {
        let abs_db = to_abs_path(db_path.as_ref())?;
        if let Some(parent) = abs_db.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| DeviceStoreError::Io(format!("create db dir: {err}")))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
            }
        }

        let write_opts = SqliteConnectOptions::new()
            .filename(&abs_db)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(Duration::from_secs(SQLITE_BUSY_TIMEOUT_SECS));
        let mut last_open_err = None;
        let mut write_pool = None;
        for attempt in 0..10u32 {
            match SqlitePoolOptions::new()
                .max_connections(1)
                .connect_with(write_opts.clone())
                .await
            {
                Ok(pool) => {
                    write_pool = Some(pool);
                    break;
                }
                Err(err) => {
                    let is_locked = err.as_database_error().is_some_and(|db_err| {
                        matches!(db_err.code().as_deref(), Some("5" | "6" | "261" | "517"))
                    }) || err.to_string().contains("database is locked");
                    if !is_locked || attempt == 9 {
                        last_open_err = Some(err);
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(15 * u64::from(attempt + 1))).await;
                }
            }
        }
        let write_pool = match write_pool {
            Some(pool) => pool,
            None => {
                let err = last_open_err.expect("connect_with failed without error");
                return Err(DeviceStoreError::Io(format!(
                    "open gate sqlite write pool {}: {err}",
                    abs_db.display()
                )));
            }
        };

        apply_migrations(&write_pool).await?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&abs_db, fs::Permissions::from_mode(0o600));
        }

        let read_opts = SqliteConnectOptions::new()
            .filename(&abs_db)
            .read_only(true)
            .busy_timeout(Duration::from_secs(SQLITE_BUSY_TIMEOUT_SECS));
        let read_pool = SqlitePoolOptions::new()
            .max_connections(SQLITE_READ_MAX_CONNECTIONS)
            .connect_with(read_opts)
            .await
            .map_err(|err| {
                DeviceStoreError::Io(format!(
                    "open gate sqlite read pool {}: {err}",
                    abs_db.display()
                ))
            })?;

        let store = Self {
            db_path: Some(abs_db),
            write_pool,
            read_pool,
            is_split: true,
            active_ids: RwLock::new(HashSet::new()),
        };

        if let Some(json_path) = legacy_json_path {
            let abs_json = to_abs_path(&json_path)?;
            if abs_json.is_file() {
                store.import_legacy_json(&abs_json).await?;
            }
        }

        store.reload().await?;
        Ok(store)
    }

    pub fn db_path(&self) -> Option<&Path> {
        self.db_path.as_deref()
    }

    pub async fn close(&self) {
        if self.is_split {
            self.read_pool.close().await;
        }
        self.write_pool.close().await;
    }

    /// Refresh the in-memory active device ID index from SQLite.
    pub async fn reload(&self) -> Result<(), DeviceStoreError> {
        let rows = sqlx::query("SELECT server_device_id FROM gate_devices WHERE revoked = 0")
            .fetch_all(&self.read_pool)
            .await
            .map_err(|err| DeviceStoreError::Io(format!("reload active devices: {err}")))?;
        let mut active = HashSet::with_capacity(rows.len());
        for row in rows {
            active.insert(row.get::<String, _>(0));
        }
        let mut guard = self.active_ids.write().unwrap_or_else(|p| p.into_inner());
        *guard = active;
        Ok(())
    }

    /// Idempotently import existing records from a legacy `instances.json` file.
    /// Existing rows in SQLite are preserved via `INSERT OR IGNORE`.
    pub async fn import_legacy_json(&self, json_path: &Path) -> Result<usize, DeviceStoreError> {
        let raw = fs::read(json_path).map_err(|err| {
            DeviceStoreError::Io(format!(
                "read legacy json file {}: {err}",
                json_path.display()
            ))
        })?;
        if std::str::from_utf8(&raw)
            .map(|s| s.trim().is_empty())
            .unwrap_or(false)
        {
            return Ok(0);
        }
        let parsed: LegacyPersistedDevices = serde_json::from_slice(&raw).map_err(|err| {
            DeviceStoreError::Io(format!(
                "parse legacy json file {}: {err}",
                json_path.display()
            ))
        })?;
        if parsed.instances.is_empty() {
            return Ok(0);
        }

        let mut tx = self
            .write_pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|err| DeviceStoreError::Io(format!("begin legacy import tx: {err}")))?;
        let mut imported = 0usize;
        let mut imported_active_ids = Vec::new();
        for (id, mut rec) in parsed.instances {
            if rec.server_device_id.is_empty() {
                rec.server_device_id = id;
            }
            if !is_valid_server_device_id(&rec.server_device_id) {
                return Err(DeviceStoreError::InvalidDevice(rec.server_device_id));
            }
            parse_digest_hex(&rec.secret_hash).map_err(|err| {
                DeviceStoreError::Io(format!(
                    "invalid digest for device {}: {err}",
                    rec.server_device_id
                ))
            })?;
            let meta = TunnelClientMetadata::sanitize(
                rec.last_app_version.as_deref(),
                rec.last_platform.as_deref(),
                rec.last_arch.as_deref(),
            );
            let res = sqlx::query(
                "INSERT OR IGNORE INTO gate_devices (
                    server_device_id, secret_hash, revoked,
                    created_at, updated_at, revoked_at,
                    last_connected_at, last_disconnected_at,
                    last_app_version, last_platform, last_arch, revision
                 ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)",
            )
            .bind(&rec.server_device_id)
            .bind(&rec.secret_hash)
            .bind(if rec.revoked { 1i64 } else { 0i64 })
            .bind(format_utc_ts(rec.created_at))
            .bind(format_utc_ts(rec.updated_at))
            .bind(rec.revoked_at.map(format_utc_ts))
            .bind(rec.last_connected_at.map(format_utc_ts))
            .bind(rec.last_disconnected_at.map(format_utc_ts))
            .bind(meta.app_version)
            .bind(meta.platform)
            .bind(meta.arch)
            .execute(&mut *tx)
            .await
            .map_err(|err| {
                DeviceStoreError::Io(format!(
                    "import legacy device {}: {err}",
                    rec.server_device_id
                ))
            })?;
            if res.rows_affected() > 0 {
                imported += 1;
                if !rec.revoked {
                    imported_active_ids.push(rec.server_device_id);
                }
            }
        }
        tx.commit()
            .await
            .map_err(|err| DeviceStoreError::Io(format!("commit legacy import tx: {err}")))?;

        if !imported_active_ids.is_empty() {
            let mut guard = self.active_ids.write().unwrap_or_else(|p| p.into_inner());
            guard.extend(imported_active_ids);
        }

        if imported > 0 {
            tracing::info!(
                legacyPath = %json_path.display(),
                dbPath = ?self.db_path,
                importedCount = imported,
                "imported legacy instances.json into gate_devices sqlite"
            );
        }
        Ok(imported)
    }

    pub async fn add(
        &self,
        server_device_id: &str,
        gate_url: &str,
    ) -> Result<ClientConnectConfig, DeviceStoreError> {
        if !is_valid_server_device_id(server_device_id) {
            return Err(DeviceStoreError::InvalidDevice(
                server_device_id.to_string(),
            ));
        }
        let secret = generate_secret()?;
        let secret_hash = hash_secret(&secret);
        let now_str = format_utc_ts(Utc::now());

        let res = sqlx::query(
            "INSERT INTO gate_devices (
                server_device_id, secret_hash, revoked, created_at, updated_at, revision
             ) VALUES (?, ?, 0, ?, ?, 0)",
        )
        .bind(server_device_id)
        .bind(&secret_hash)
        .bind(&now_str)
        .bind(&now_str)
        .execute(&self.write_pool)
        .await;

        match res {
            Ok(_) => {
                let mut guard = self.active_ids.write().unwrap_or_else(|p| p.into_inner());
                guard.insert(server_device_id.to_string());
                Ok(ClientConnectConfig {
                    gate_url: gate_url.trim_end_matches('/').to_string(),
                    server_device_id: server_device_id.to_string(),
                    device_secret: secret,
                })
            }
            Err(err) if is_unique_constraint(&err) => {
                Err(DeviceStoreError::Exists(server_device_id.to_string()))
            }
            Err(err) => Err(DeviceStoreError::Io(format!("add device: {err}"))),
        }
    }

    pub async fn rotate(
        &self,
        server_device_id: &str,
        gate_url: &str,
    ) -> Result<ClientConnectConfig, DeviceStoreError> {
        if !is_valid_server_device_id(server_device_id) {
            return Err(DeviceStoreError::InvalidDevice(
                server_device_id.to_string(),
            ));
        }
        let secret = generate_secret()?;
        let secret_hash = hash_secret(&secret);
        let now_str = format_utc_ts(Utc::now());

        let mut tx = self
            .write_pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|err| DeviceStoreError::Io(format!("begin rotate tx: {err}")))?;
        let row = sqlx::query("SELECT revoked FROM gate_devices WHERE server_device_id = ?")
            .bind(server_device_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|err| DeviceStoreError::Io(format!("lookup device: {err}")))?;
        let Some(row) = row else {
            return Err(DeviceStoreError::NotFound(server_device_id.to_string()));
        };
        if row.get::<i64, _>(0) != 0 {
            return Err(DeviceStoreError::Revoked(server_device_id.to_string()));
        }
        sqlx::query(
            "UPDATE gate_devices
             SET secret_hash = ?, updated_at = ?, revision = revision + 1
             WHERE server_device_id = ? AND revoked = 0",
        )
        .bind(&secret_hash)
        .bind(&now_str)
        .bind(server_device_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| DeviceStoreError::Io(format!("rotate device: {err}")))?;
        tx.commit()
            .await
            .map_err(|err| DeviceStoreError::Io(format!("commit rotate tx: {err}")))?;

        Ok(ClientConnectConfig {
            gate_url: gate_url.trim_end_matches('/').to_string(),
            server_device_id: server_device_id.to_string(),
            device_secret: secret,
        })
    }

    pub async fn revoke(&self, server_device_id: &str) -> Result<(), DeviceStoreError> {
        if !is_valid_server_device_id(server_device_id) {
            return Err(DeviceStoreError::InvalidDevice(
                server_device_id.to_string(),
            ));
        }
        let now_str = format_utc_ts(Utc::now());
        let mut tx = self
            .write_pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(|err| DeviceStoreError::Io(format!("begin revoke tx: {err}")))?;
        let row = sqlx::query("SELECT revoked FROM gate_devices WHERE server_device_id = ?")
            .bind(server_device_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|err| DeviceStoreError::Io(format!("lookup device: {err}")))?;
        let Some(row) = row else {
            return Err(DeviceStoreError::NotFound(server_device_id.to_string()));
        };
        if row.get::<i64, _>(0) != 0 {
            let mut guard = self.active_ids.write().unwrap_or_else(|p| p.into_inner());
            guard.remove(server_device_id);
            return Ok(());
        }
        sqlx::query(
            "UPDATE gate_devices
             SET revoked = 1, updated_at = ?, revoked_at = ?, revision = revision + 1
             WHERE server_device_id = ?",
        )
        .bind(&now_str)
        .bind(&now_str)
        .bind(server_device_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| DeviceStoreError::Io(format!("revoke device: {err}")))?;
        tx.commit()
            .await
            .map_err(|err| DeviceStoreError::Io(format!("commit revoke tx: {err}")))?;

        let mut guard = self.active_ids.write().unwrap_or_else(|p| p.into_inner());
        guard.remove(server_device_id);
        Ok(())
    }

    pub async fn count_all(&self) -> Result<usize, DeviceStoreError> {
        let total: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM gate_devices")
            .fetch_one(&self.read_pool)
            .await
            .map_err(|err| DeviceStoreError::Io(format!("count devices: {err}")))?;
        Ok(total.max(0) as usize)
    }

    pub async fn list(&self) -> Result<Vec<DeviceSummary>, DeviceStoreError> {
        let records = self.list_records().await?;
        Ok(records.into_iter().map(record_to_summary).collect())
    }

    pub async fn list_records(&self) -> Result<Vec<DeviceRecord>, DeviceStoreError> {
        let rows = sqlx::query(
            "SELECT server_device_id, secret_hash, revoked,
                    created_at, updated_at, revoked_at,
                    last_connected_at, last_disconnected_at,
                    last_app_version, last_platform, last_arch, revision
             FROM gate_devices
             ORDER BY server_device_id ASC",
        )
        .fetch_all(&self.read_pool)
        .await
        .map_err(|err| DeviceStoreError::Io(format!("list devices: {err}")))?;
        rows.iter().map(row_to_record).collect()
    }

    /// O(1) in-memory write-through check used on hot-path proxy and pairing requests.
    pub fn has_active_device(&self, server_device_id: &str) -> bool {
        if !is_valid_server_device_id(server_device_id) {
            return false;
        }
        let guard = self.active_ids.read().unwrap_or_else(|p| p.into_inner());
        guard.contains(server_device_id)
    }

    /// Verify credentials for an existing device via the concurrent read pool, or when
    /// `auto_register` is enabled and the device ID is unseen, atomically enforce
    /// `max_devices` and persist its SHA-256 digest in a short SQLite transaction (TOFU).
    pub async fn authenticate_or_register(
        &self,
        server_device_id: &str,
        secret: &str,
        auto_register: bool,
        max_devices: usize,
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

        let existing =
            sqlx::query("SELECT secret_hash, revoked FROM gate_devices WHERE server_device_id = ?")
                .bind(server_device_id)
                .fetch_optional(&self.read_pool)
                .await;

        let existing_row = match existing {
            Ok(row) => row,
            Err(err) => {
                tracing::error!(
                    serverDeviceId = server_device_id,
                    error = %err,
                    "tunnel auth lookup failed"
                );
                return false;
            }
        };

        if let Some(row) = existing_row {
            return self.verify_existing_row(server_device_id, &row, &candidate, &dummy);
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

        let mut tx = match self.write_pool.begin_with("BEGIN IMMEDIATE").await {
            Ok(tx) => tx,
            Err(err) => {
                tracing::error!(
                    serverDeviceId = server_device_id,
                    error = %err,
                    "tunnel auto-register begin failed"
                );
                return false;
            }
        };

        let recheck =
            sqlx::query("SELECT secret_hash, revoked FROM gate_devices WHERE server_device_id = ?")
                .bind(server_device_id)
                .fetch_optional(&mut *tx)
                .await;

        match recheck {
            Ok(Some(row)) => {
                let _ = tx.rollback().await;
                return self.verify_existing_row(server_device_id, &row, &candidate, &dummy);
            }
            Err(err) => {
                let _ = tx.rollback().await;
                tracing::error!(
                    serverDeviceId = server_device_id,
                    error = %err,
                    "tunnel auto-register recheck failed"
                );
                return false;
            }
            Ok(None) => {}
        }

        if max_devices > 0 {
            let active_count: i64 =
                match sqlx::query_scalar("SELECT COUNT(*) FROM gate_devices WHERE revoked = 0")
                    .fetch_one(&mut *tx)
                    .await
                {
                    Ok(c) => c,
                    Err(err) => {
                        let _ = tx.rollback().await;
                        tracing::error!(
                            serverDeviceId = server_device_id,
                            error = %err,
                            "tunnel auto-register count failed"
                        );
                        return false;
                    }
                };
            if active_count >= max_devices as i64 {
                let _ = tx.rollback().await;
                tracing::warn!(
                    serverDeviceId = server_device_id,
                    reason = "max_devices_reached",
                    maxDevices = max_devices,
                    "tunnel auth rejected"
                );
                return false;
            }
        }

        let now_str = format_utc_ts(Utc::now());
        let secret_hash = hash_secret(secret);
        let insert_res = sqlx::query(
            "INSERT INTO gate_devices (
                server_device_id, secret_hash, revoked, created_at, updated_at, revision
             ) VALUES (?, ?, 0, ?, ?, 0)",
        )
        .bind(server_device_id)
        .bind(&secret_hash)
        .bind(&now_str)
        .bind(&now_str)
        .execute(&mut *tx)
        .await;

        if let Err(err) = insert_res {
            let _ = tx.rollback().await;
            tracing::error!(
                serverDeviceId = server_device_id,
                path = ?self.db_path,
                error = %err,
                "tunnel auto-register persist failed"
            );
            return false;
        }
        if let Err(err) = tx.commit().await {
            tracing::error!(
                serverDeviceId = server_device_id,
                path = ?self.db_path,
                error = %err,
                "tunnel auto-register commit failed"
            );
            return false;
        }

        {
            let mut guard = self.active_ids.write().unwrap_or_else(|p| p.into_inner());
            guard.insert(server_device_id.to_string());
        }
        tracing::info!(
            serverDeviceId = server_device_id,
            path = ?self.db_path,
            "tunnel device auto-registered"
        );
        true
    }

    fn verify_existing_row(
        &self,
        server_device_id: &str,
        row: &sqlx::sqlite::SqliteRow,
        candidate: &[u8],
        dummy: &[u8; 32],
    ) -> bool {
        let secret_hash: String = row.get(0);
        let revoked = row.get::<i64, _>(1) != 0;
        if revoked {
            let _ = candidate.ct_eq(dummy);
            let mut guard = self.active_ids.write().unwrap_or_else(|p| p.into_inner());
            guard.remove(server_device_id);
            tracing::warn!(
                serverDeviceId = server_device_id,
                reason = "device_revoked",
                "tunnel auth rejected"
            );
            return false;
        }
        let expected = match parse_digest_hex(&secret_hash) {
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
        if !bool::from(candidate.ct_eq(&expected)) {
            tracing::warn!(
                serverDeviceId = server_device_id,
                reason = "secret_mismatch",
                "tunnel auth rejected"
            );
            return false;
        }
        {
            let mut guard = self.active_ids.write().unwrap_or_else(|p| p.into_inner());
            guard.insert(server_device_id.to_string());
        }
        true
    }

    /// O(1) single-row SQLite WAL update of client version/platform metadata on tunnel connect.
    pub async fn record_tunnel_connected(
        &self,
        server_device_id: &str,
        meta: &TunnelClientMetadata,
        connected_at: DateTime<Utc>,
    ) {
        let connected_str = format_utc_ts(connected_at);
        if let Err(err) = sqlx::query(
            "UPDATE gate_devices
             SET last_connected_at = ?,
                 last_app_version = COALESCE(?, last_app_version),
                 last_platform = COALESCE(?, last_platform),
                 last_arch = COALESCE(?, last_arch)
             WHERE server_device_id = ?",
        )
        .bind(&connected_str)
        .bind(meta.app_version.as_deref())
        .bind(meta.platform.as_deref())
        .bind(meta.arch.as_deref())
        .bind(server_device_id)
        .execute(&self.write_pool)
        .await
        {
            tracing::warn!(
                serverDeviceId = server_device_id,
                path = ?self.db_path,
                error = %err,
                "persist tunnel connect metadata failed"
            );
        }
    }

    /// O(1) single-row SQLite WAL update of disconnect timestamp when the active generation closes.
    pub async fn record_tunnel_disconnected(
        &self,
        server_device_id: &str,
        disconnected_at: DateTime<Utc>,
    ) {
        let disconnected_str = format_utc_ts(disconnected_at);
        if let Err(err) = sqlx::query(
            "UPDATE gate_devices
             SET last_disconnected_at = ?
             WHERE server_device_id = ?",
        )
        .bind(&disconnected_str)
        .bind(server_device_id)
        .execute(&self.write_pool)
        .await
        {
            tracing::warn!(
                serverDeviceId = server_device_id,
                path = ?self.db_path,
                error = %err,
                "persist tunnel disconnect metadata failed"
            );
        }
    }
}

async fn apply_migrations(pool: &SqlitePool) -> Result<(), DeviceStoreError> {
    let mut tx = pool
        .begin_with("BEGIN IMMEDIATE")
        .await
        .map_err(|err| DeviceStoreError::Io(format!("begin migration tx: {err}")))?;
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS gate_schema_migrations (
            version INTEGER PRIMARY KEY,
            applied_at TEXT NOT NULL
         )",
    )
    .execute(&mut *tx)
    .await
    .map_err(|err| DeviceStoreError::Io(format!("create migrations table: {err}")))?;

    let applied: Option<i64> =
        sqlx::query_scalar("SELECT version FROM gate_schema_migrations WHERE version = 1")
            .fetch_optional(&mut *tx)
            .await
            .map_err(|err| DeviceStoreError::Io(format!("check migration v1: {err}")))?;

    if applied.is_none() {
        sqlx::raw_sql(MIGRATION_0001_SQL)
            .execute(&mut *tx)
            .await
            .map_err(|err| DeviceStoreError::Io(format!("apply migration v1: {err}")))?;
        sqlx::query(
            "INSERT OR IGNORE INTO gate_schema_migrations (version, applied_at) VALUES (1, ?)",
        )
        .bind(format_utc_ts(Utc::now()))
        .execute(&mut *tx)
        .await
        .map_err(|err| DeviceStoreError::Io(format!("record migration v1: {err}")))?;
    }
    tx.commit()
        .await
        .map_err(|err| DeviceStoreError::Io(format!("commit migration tx: {err}")))?;
    Ok(())
}

pub(crate) fn row_to_record(
    row: &sqlx::sqlite::SqliteRow,
) -> Result<DeviceRecord, DeviceStoreError> {
    Ok(DeviceRecord {
        server_device_id: row.get(0),
        secret_hash: row.get(1),
        revoked: row.get::<i64, _>(2) != 0,
        created_at: parse_utc_ts(&row.get::<String, _>(3))?,
        updated_at: parse_utc_ts(&row.get::<String, _>(4))?,
        revoked_at: parse_opt_utc_ts(row.get::<Option<String>, _>(5))?,
        last_connected_at: parse_opt_utc_ts(row.get::<Option<String>, _>(6))?,
        last_disconnected_at: parse_opt_utc_ts(row.get::<Option<String>, _>(7))?,
        last_app_version: row.get(8),
        last_platform: row.get(9),
        last_arch: row.get(10),
        revision: row.get(11),
    })
}

fn record_to_summary(rec: DeviceRecord) -> DeviceSummary {
    let status = if rec.revoked { "revoked" } else { "active" };
    let hint = if rec.secret_hash.len() > 19 {
        format!("{}...", &rec.secret_hash[..19])
    } else {
        rec.secret_hash.clone()
    };
    DeviceSummary {
        server_device_id: rec.server_device_id,
        status: status.to_string(),
        created_at: rec.created_at,
        updated_at: rec.updated_at,
        revoked_at: rec.revoked_at,
        secret_digest_hint: hint,
        last_connected_at: rec.last_connected_at,
        last_disconnected_at: rec.last_disconnected_at,
        last_app_version: rec.last_app_version,
        last_platform: rec.last_platform,
        last_arch: rec.last_arch,
    }
}

pub(crate) fn format_utc_ts(dt: DateTime<Utc>) -> String {
    dt.to_rfc3339_opts(SecondsFormat::Micros, true)
}

fn parse_utc_ts(raw: &str) -> Result<DateTime<Utc>, DeviceStoreError> {
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&Utc))
        .map_err(|err| DeviceStoreError::Io(format!("invalid utc timestamp {raw:?}: {err}")))
}

fn parse_opt_utc_ts(raw: Option<String>) -> Result<Option<DateTime<Utc>>, DeviceStoreError> {
    match raw {
        Some(s) if !s.trim().is_empty() => Ok(Some(parse_utc_ts(s.trim())?)),
        _ => Ok(None),
    }
}

fn to_abs_path(path: &Path) -> Result<PathBuf, DeviceStoreError> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        Ok(std::env::current_dir()
            .map_err(|err| DeviceStoreError::Io(format!("resolve store path: {err}")))?
            .join(path))
    }
}

fn is_unique_constraint(err: &sqlx::Error) -> bool {
    match err {
        sqlx::Error::Database(db_err) => {
            db_err.is_unique_violation()
                || db_err.message().contains("UNIQUE constraint failed")
                || db_err.message().contains("PRIMARY KEY constraint failed")
        }
        _ => false,
    }
}

pub fn generate_secret() -> Result<String, DeviceStoreError> {
    let mut buf = [0u8; 32];
    getrandom::getrandom(&mut buf)
        .map_err(|err| DeviceStoreError::Io(format!("generate device secret: {err}")))?;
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
