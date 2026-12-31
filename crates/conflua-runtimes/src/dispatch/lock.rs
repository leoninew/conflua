use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use conflua_domain::tsid::new_tsid;
use regex::Regex;
use tokio::sync::Mutex as AsyncMutex;

use crate::traits::BoxFuture;

pub const DEFAULT_DISPATCH_LEASE_SCOPE: &str = "dispatch";
pub const DEFAULT_DISPATCH_LEASE_TTL_SECS: f64 = 30.0;
pub const DEFAULT_BUSY_LOG_INTERVAL: Duration = Duration::from_secs(30);

/// Exclusive dispatcher ownership guard (file lock for SQLite, short-transaction lease for PostgreSQL).
pub trait DispatchLock: Send + Sync {
    fn acquire<'a>(&'a self) -> BoxFuture<'a, bool>;
    fn verify<'a>(&'a self) -> BoxFuture<'a, bool>;
    fn release<'a>(&'a self) -> BoxFuture<'a, ()>;
}

/// Non-blocking exclusive OS advisory file lock scoped to `<db_path>.dispatch.lock`.
pub struct FileDispatchLock {
    path: PathBuf,
    file: Mutex<Option<File>>,
}

impl FileDispatchLock {
    pub fn new(db_path: impl AsRef<Path>) -> Self {
        let mut s = db_path.as_ref().as_os_str().to_os_string();
        s.push(".dispatch.lock");
        Self {
            path: PathBuf::from(s),
            file: Mutex::new(None),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl DispatchLock for FileDispatchLock {
    fn acquire<'a>(&'a self) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            let mut guard = match self.file.lock() {
                Ok(g) => g,
                Err(_) => return false,
            };
            if guard.is_some() {
                return true;
            }
            if let Some(parent) = self.path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let Ok(file) = OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(&self.path)
            else {
                return false;
            };
            match file.try_lock() {
                Ok(()) => {
                    *guard = Some(file);
                    true
                }
                Err(TryLockError::WouldBlock) | Err(TryLockError::Error(_)) => false,
            }
        })
    }

    fn verify<'a>(&'a self) -> BoxFuture<'a, bool> {
        Box::pin(async move { self.file.lock().map(|g| g.is_some()).unwrap_or(false) })
    }

    fn release<'a>(&'a self) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if let Ok(mut guard) = self.file.lock() {
                if let Some(file) = guard.take() {
                    let _ = file.unlock();
                }
            }
        })
    }
}

impl Drop for FileDispatchLock {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.file.lock() {
            if let Some(file) = guard.take() {
                let _ = file.unlock();
            }
        }
    }
}

/// Decoupled persistence port for short-transaction PostgreSQL `dispatch_leases` operations.
pub trait PostgresLeaseStore: Send + Sync {
    fn acquire_lease<'a>(
        &'a self,
        scope: &'a str,
        owner_id: &'a str,
        ttl_secs: f64,
    ) -> BoxFuture<'a, Result<bool, String>>;

    fn renew_lease<'a>(
        &'a self,
        scope: &'a str,
        owner_id: &'a str,
        ttl_secs: f64,
    ) -> BoxFuture<'a, Result<bool, String>>;

    fn release_lease<'a>(
        &'a self,
        scope: &'a str,
        owner_id: &'a str,
    ) -> BoxFuture<'a, Result<(), String>>;
}

/// Redact any DSN/URL credentials or sensitive key=value pairs from lease error messages
/// so lease warning logs never leak database passwords or connection strings.
pub fn sanitize_lease_error(raw: &str) -> String {
    static URL_CREDS_RE: OnceLock<Regex> = OnceLock::new();
    static KV_SECRET_RE: OnceLock<Regex> = OnceLock::new();

    // Redact `scheme://userinfo@host...` URLs completely from credentials.
    let url_creds = URL_CREDS_RE.get_or_init(|| {
        Regex::new(r"(?i)\b([a-z][a-z0-9+.-]*://)([^\s/@]+)@").expect("valid url credentials regex")
    });
    let step1 = url_creds.replace_all(raw, "${1}***@");

    // Redact query or libpq key=value secrets (`password=...`, `sslpassword=...`, etc.).
    let kv_secret = KV_SECRET_RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(password|sslpassword|sslkey|oauth_client_secret)\s*=\s*([^\s&;,']+|'[^']*')",
        )
        .expect("valid kv secret regex")
    });
    kv_secret.replace_all(&step1, "${1}=***").into_owned()
}

struct LeaseState {
    held: bool,
    last_busy_log_at: Option<Instant>,
}

/// Short-transaction PostgreSQL dispatch lease backed by the `dispatch_leases` table.
///
/// Mirrors `develop`'s `PostgresDispatchLease`: each acquire/verify/release runs inside an
/// independent short transaction instead of holding a long-lived session advisory lock.
pub struct PostgresDispatchLease {
    store: Arc<dyn PostgresLeaseStore>,
    schema: String,
    scope: String,
    owner_id: String,
    lease_ttl_secs: f64,
    busy_log_interval: Duration,
    state: AsyncMutex<LeaseState>,
    busy_log_count: AtomicU64,
}

impl PostgresDispatchLease {
    pub fn new(store: Arc<dyn PostgresLeaseStore>, schema: impl Into<String>) -> Self {
        Self::with_options(
            store,
            schema,
            DEFAULT_DISPATCH_LEASE_SCOPE,
            None,
            DEFAULT_DISPATCH_LEASE_TTL_SECS,
            DEFAULT_BUSY_LOG_INTERVAL,
        )
        .expect("default dispatch lease options must be valid")
    }

    pub fn with_options(
        store: Arc<dyn PostgresLeaseStore>,
        schema: impl Into<String>,
        scope: impl Into<String>,
        owner_id: Option<String>,
        lease_ttl_secs: f64,
        busy_log_interval: Duration,
    ) -> Result<Self, String> {
        let schema = schema.into().trim().to_string();
        if schema.is_empty() {
            return Err("Dispatch lease schema must not be empty".into());
        }
        let scope = scope.into().trim().to_string();
        if scope.is_empty() {
            return Err("Dispatch lease scope must not be empty".into());
        }
        if !lease_ttl_secs.is_finite() || lease_ttl_secs <= 0.0 {
            return Err("lease_ttl_secs must be positive".into());
        }
        let owner_id = match owner_id {
            Some(id) if !id.trim().is_empty() => id.trim().to_string(),
            Some(_) => return Err("Dispatch lease owner_id must not be empty".into()),
            None => {
                let suffix = new_tsid().to_ascii_lowercase();
                format!("pid-{}-{suffix}", std::process::id())
            }
        };
        Ok(Self {
            store,
            schema,
            scope,
            owner_id,
            lease_ttl_secs,
            busy_log_interval,
            state: AsyncMutex::new(LeaseState {
                held: false,
                last_busy_log_at: None,
            }),
            busy_log_count: AtomicU64::new(0),
        })
    }

    pub fn schema(&self) -> &str {
        &self.schema
    }

    pub fn scope(&self) -> &str {
        &self.scope
    }

    pub fn owner_id(&self) -> &str {
        &self.owner_id
    }

    pub fn lease_ttl_secs(&self) -> f64 {
        self.lease_ttl_secs
    }

    #[cfg(test)]
    fn busy_log_count(&self) -> u64 {
        self.busy_log_count.load(Ordering::SeqCst)
    }
}

impl DispatchLock for PostgresDispatchLease {
    fn acquire<'a>(&'a self) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            let mut state = self.state.lock().await;
            match self
                .store
                .acquire_lease(&self.scope, &self.owner_id, self.lease_ttl_secs)
                .await
            {
                Ok(true) => {
                    state.held = true;
                    state.last_busy_log_at = None;
                    true
                }
                Ok(false) => {
                    state.held = false;
                    let now = Instant::now();
                    let should_log = match state.last_busy_log_at {
                        None => true,
                        Some(last) => now.duration_since(last) >= self.busy_log_interval,
                    };
                    if should_log {
                        state.last_busy_log_at = Some(now);
                        self.busy_log_count.fetch_add(1, Ordering::SeqCst);
                        tracing::warn!(
                            schema = %self.schema,
                            scope = %self.scope,
                            "PostgreSQL dispatch lease is currently held by another instance; retrying"
                        );
                    }
                    false
                }
                Err(err) => {
                    state.held = false;
                    let safe_err = sanitize_lease_error(&err);
                    tracing::warn!(
                        schema = %self.schema,
                        scope = %self.scope,
                        error = %safe_err,
                        "PostgreSQL dispatch lease acquire failed"
                    );
                    false
                }
            }
        })
    }

    fn verify<'a>(&'a self) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            let mut state = self.state.lock().await;
            if !state.held {
                return false;
            }
            match self
                .store
                .renew_lease(&self.scope, &self.owner_id, self.lease_ttl_secs)
                .await
            {
                Ok(true) => true,
                Ok(false) => {
                    state.held = false;
                    tracing::warn!(
                        schema = %self.schema,
                        scope = %self.scope,
                        "PostgreSQL dispatch lease verification lost ownership"
                    );
                    false
                }
                Err(err) => {
                    state.held = false;
                    let safe_err = sanitize_lease_error(&err);
                    tracing::warn!(
                        schema = %self.schema,
                        scope = %self.scope,
                        error = %safe_err,
                        "PostgreSQL dispatch lease verify failed"
                    );
                    false
                }
            }
        })
    }

    fn release<'a>(&'a self) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let mut state = self.state.lock().await;
            let was_held = std::mem::replace(&mut state.held, false);
            state.last_busy_log_at = None;
            if !was_held {
                return;
            }
            if let Err(err) = self.store.release_lease(&self.scope, &self.owner_id).await {
                let safe_err = sanitize_lease_error(&err);
                tracing::warn!(
                    schema = %self.schema,
                    scope = %self.scope,
                    error = %safe_err,
                    "PostgreSQL dispatch lease release failed"
                );
            }
        })
    }
}

/// Deterministic 64-bit advisory lock key derived from PostgreSQL schema name.
pub fn postgresql_dispatch_lock_key(schema: &str) -> i64 {
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0100_0000_01b3;
    let mut hash = FNV_OFFSET;
    for byte in format!("conflua:dispatch:{schema}").bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash as i64
}

/// Legacy backend port for PostgreSQL session-level advisory locks (`pg_try_advisory_lock`).
/// Retained for backwards compatibility; prefer `PostgresLeaseStore` + `PostgresDispatchLease`.
pub trait PostgresAdvisoryLockClient: Send + Sync {
    fn try_lock<'a>(&'a self, lock_key: i64) -> BoxFuture<'a, Result<bool, String>>;
    fn ping<'a>(&'a self) -> BoxFuture<'a, Result<(), String>>;
    fn unlock<'a>(&'a self, lock_key: i64) -> BoxFuture<'a, Result<(), String>>;
}

/// Legacy PostgreSQL session-level advisory lock wrapper with verify/release lifecycle.
/// Prefer `PostgresDispatchLease` for short-transaction `dispatch_leases` ownership.
pub struct PostgresDispatchLock {
    client: Arc<dyn PostgresAdvisoryLockClient>,
    lock_key: i64,
    schema: String,
    held: AsyncMutex<bool>,
}

impl PostgresDispatchLock {
    pub fn new(client: Arc<dyn PostgresAdvisoryLockClient>, schema: impl Into<String>) -> Self {
        let schema = schema.into();
        let lock_key = postgresql_dispatch_lock_key(&schema);
        Self {
            client,
            lock_key,
            schema,
            held: AsyncMutex::new(false),
        }
    }

    pub fn lock_key(&self) -> i64 {
        self.lock_key
    }
}

impl DispatchLock for PostgresDispatchLock {
    fn acquire<'a>(&'a self) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            let mut held = self.held.lock().await;
            if *held {
                return true;
            }
            match self.client.try_lock(self.lock_key).await {
                Ok(true) => {
                    *held = true;
                    true
                }
                Ok(false) => false,
                Err(err) => {
                    let safe_err = sanitize_lease_error(&err);
                    tracing::warn!(schema = %self.schema, error = %safe_err, "PostgreSQL dispatch lock acquire failed");
                    false
                }
            }
        })
    }

    fn verify<'a>(&'a self) -> BoxFuture<'a, bool> {
        Box::pin(async move {
            let mut held = self.held.lock().await;
            if !*held {
                return false;
            }
            match self.client.ping().await {
                Ok(()) => true,
                Err(err) => {
                    let safe_err = sanitize_lease_error(&err);
                    tracing::warn!(schema = %self.schema, error = %safe_err, "PostgreSQL dispatch lock verify failed");
                    *held = false;
                    false
                }
            }
        })
    }

    fn release<'a>(&'a self) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let mut held = self.held.lock().await;
            if *held {
                *held = false;
                if let Err(err) = self.client.unlock(self.lock_key).await {
                    let safe_err = sanitize_lease_error(&err);
                    tracing::warn!(schema = %self.schema, error = %safe_err, "PostgreSQL dispatch lock release failed");
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use tempfile::tempdir;

    #[derive(Default)]
    struct InMemoryLeaseStore {
        rows: Mutex<HashMap<String, (String, Instant)>>,
        release_calls: AtomicU64,
        fail_next: Mutex<Option<String>>,
    }

    impl InMemoryLeaseStore {
        fn expire_now(&self, scope: &str) {
            let mut rows = self.rows.lock().unwrap();
            if let Some((_, exp)) = rows.get_mut(scope) {
                *exp = Instant::now() - Duration::from_secs(1);
            }
        }

        fn set_fail(&self, msg: Option<String>) {
            *self.fail_next.lock().unwrap() = msg;
        }
    }

    impl PostgresLeaseStore for InMemoryLeaseStore {
        fn acquire_lease<'a>(
            &'a self,
            scope: &'a str,
            owner_id: &'a str,
            ttl_secs: f64,
        ) -> BoxFuture<'a, Result<bool, String>> {
            Box::pin(async move {
                if let Some(err) = self.fail_next.lock().unwrap().take() {
                    return Err(err);
                }
                let mut rows = self.rows.lock().unwrap();
                let now = Instant::now();
                let next_exp = now + Duration::from_secs_f64(ttl_secs);
                match rows.get(scope) {
                    Some((cur_owner, exp)) if cur_owner != owner_id && *exp > now => Ok(false),
                    _ => {
                        rows.insert(scope.to_string(), (owner_id.to_string(), next_exp));
                        Ok(true)
                    }
                }
            })
        }

        fn renew_lease<'a>(
            &'a self,
            scope: &'a str,
            owner_id: &'a str,
            ttl_secs: f64,
        ) -> BoxFuture<'a, Result<bool, String>> {
            Box::pin(async move {
                if let Some(err) = self.fail_next.lock().unwrap().take() {
                    return Err(err);
                }
                let mut rows = self.rows.lock().unwrap();
                let now = Instant::now();
                match rows.get_mut(scope) {
                    Some((cur_owner, exp)) if cur_owner == owner_id && *exp > now => {
                        *exp = now + Duration::from_secs_f64(ttl_secs);
                        Ok(true)
                    }
                    _ => Ok(false),
                }
            })
        }

        fn release_lease<'a>(
            &'a self,
            scope: &'a str,
            owner_id: &'a str,
        ) -> BoxFuture<'a, Result<(), String>> {
            Box::pin(async move {
                self.release_calls.fetch_add(1, Ordering::SeqCst);
                if let Some(err) = self.fail_next.lock().unwrap().take() {
                    return Err(err);
                }
                let mut rows = self.rows.lock().unwrap();
                if rows
                    .get(scope)
                    .map(|(cur, _)| cur == owner_id)
                    .unwrap_or(false)
                {
                    rows.remove(scope);
                }
                Ok(())
            })
        }
    }

    #[tokio::test]
    async fn file_dispatch_lock_is_exclusive_and_reacquirable() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("conflua.db");
        let lock1 = FileDispatchLock::new(&db_path);
        let lock2 = FileDispatchLock::new(&db_path);

        assert!(lock1.acquire().await);
        assert!(lock1.verify().await);
        assert!(!lock2.acquire().await);

        lock1.release().await;
        assert!(!lock1.verify().await);
        assert!(lock2.acquire().await);
        lock2.release().await;
    }

    #[tokio::test]
    async fn postgres_dispatch_lease_exclusivity_expiry_takeover_renew_loss_and_idempotent_release()
    {
        let store = Arc::new(InMemoryLeaseStore::default());
        let lease_a = PostgresDispatchLease::with_options(
            store.clone(),
            "public",
            "dispatch",
            Some("owner-a".into()),
            30.0,
            Duration::from_secs(60),
        )
        .unwrap();
        let lease_b = PostgresDispatchLease::with_options(
            store.clone(),
            "public",
            "dispatch",
            Some("owner-b".into()),
            30.0,
            Duration::from_secs(60),
        )
        .unwrap();

        // Owner A acquires; Owner B is rejected and busy logging is throttled.
        assert!(lease_a.acquire().await);
        assert!(lease_a.verify().await);
        assert!(!lease_b.acquire().await);
        assert!(!lease_b.acquire().await);
        assert_eq!(lease_b.busy_log_count(), 1);

        // Once lease expires, Owner B takes over and Owner A detects ownership loss on verify.
        store.expire_now("dispatch");
        assert!(lease_b.acquire().await);
        assert!(!lease_a.verify().await);
        // Second verify on lost owner does not succeed; release on unheld owner is a no-op.
        let calls_before = store.release_calls.load(Ordering::SeqCst);
        lease_a.release().await;
        assert_eq!(store.release_calls.load(Ordering::SeqCst), calls_before);

        // Owner B renews, then releases cleanly; second release is idempotent no-op.
        assert!(lease_b.verify().await);
        lease_b.release().await;
        assert_eq!(store.release_calls.load(Ordering::SeqCst), calls_before + 1);
        lease_b.release().await;
        assert_eq!(store.release_calls.load(Ordering::SeqCst), calls_before + 1);

        // Owner A can now acquire again, and transient error during verify drops local held state.
        assert!(lease_a.acquire().await);
        store.set_fail(Some(
            "failed connecting postgresql://app:supersecret@10.0.0.1:5432/conflua?password=leak"
                .into(),
        ));
        assert!(!lease_a.verify().await);
    }

    #[test]
    fn postgres_dispatch_lease_validates_options_and_redacts_secrets() {
        let store = Arc::new(InMemoryLeaseStore::default());
        assert!(PostgresDispatchLease::with_options(
            store.clone(),
            "public",
            "   ",
            None,
            30.0,
            Duration::from_secs(30)
        )
        .is_err());
        assert!(PostgresDispatchLease::with_options(
            store.clone(),
            "public",
            "dispatch",
            None,
            0.0,
            Duration::from_secs(30)
        )
        .is_err());
        assert!(PostgresDispatchLease::with_options(
            store.clone(),
            "public",
            "dispatch",
            None,
            f64::NAN,
            Duration::from_secs(30)
        )
        .is_err());

        let default_lease = PostgresDispatchLease::new(store, "tenant_a");
        assert_eq!(default_lease.schema(), "tenant_a");
        assert_eq!(default_lease.scope(), "dispatch");
        assert_eq!(default_lease.lease_ttl_secs(), 30.0);
        assert!(default_lease.owner_id().starts_with("pid-"));

        let sanitized = sanitize_lease_error(
            "connect failed for postgresql+psycopg://admin:s3cr3t!@db.internal:5432/conflua?sslpassword=keypass password='quoted secret'",
        );
        assert!(!sanitized.contains("s3cr3t"));
        assert!(!sanitized.contains("keypass"));
        assert!(!sanitized.contains("quoted secret"));
        assert!(sanitized.contains("postgresql+psycopg://***@db.internal:5432/conflua"));
        assert!(sanitized.contains("sslpassword=***"));
        assert!(sanitized.contains("password=***"));
    }

    #[test]
    fn postgres_lock_key_is_deterministic_per_schema() {
        assert_eq!(
            postgresql_dispatch_lock_key("public"),
            postgresql_dispatch_lock_key("public")
        );
        assert_ne!(
            postgresql_dispatch_lock_key("public"),
            postgresql_dispatch_lock_key("tenant_a")
        );
    }

    #[tokio::test]
    async fn postgres_dispatch_lock_handles_verify_loss_and_release() {
        use std::sync::atomic::{AtomicBool, Ordering};

        struct FakePg {
            alive: AtomicBool,
            unlocked: AtomicBool,
        }
        impl PostgresAdvisoryLockClient for FakePg {
            fn try_lock<'a>(&'a self, _k: i64) -> BoxFuture<'a, Result<bool, String>> {
                Box::pin(async { Ok(true) })
            }
            fn ping<'a>(&'a self) -> BoxFuture<'a, Result<(), String>> {
                Box::pin(async move {
                    if self.alive.load(Ordering::SeqCst) {
                        Ok(())
                    } else {
                        Err("connection lost".into())
                    }
                })
            }
            fn unlock<'a>(&'a self, _k: i64) -> BoxFuture<'a, Result<(), String>> {
                Box::pin(async move {
                    self.unlocked.store(true, Ordering::SeqCst);
                    Ok(())
                })
            }
        }

        let fake = Arc::new(FakePg {
            alive: AtomicBool::new(true),
            unlocked: AtomicBool::new(false),
        });
        let lock = PostgresDispatchLock::new(fake.clone(), "public");
        assert!(lock.acquire().await);
        assert!(lock.verify().await);
        lock.release().await;
        assert!(fake.unlocked.load(Ordering::SeqCst));

        assert!(lock.acquire().await);
        fake.alive.store(false, Ordering::SeqCst);
        assert!(!lock.verify().await);
    }
}
