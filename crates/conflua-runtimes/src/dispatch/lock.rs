use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tokio::sync::Mutex as AsyncMutex;

use crate::traits::BoxFuture;

/// Exclusive dispatcher ownership guard (file lock for SQLite, advisory lock for PostgreSQL).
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

/// Backend port for PostgreSQL session-level advisory locks (`pg_try_advisory_lock`).
/// Keeps `conflua-runtimes` decoupled from direct `sqlx` dependencies; `T22` wires the
/// concrete `conflua-storage` PostgreSQL implementation.
pub trait PostgresAdvisoryLockClient: Send + Sync {
    fn try_lock<'a>(&'a self, lock_key: i64) -> BoxFuture<'a, Result<bool, String>>;
    fn ping<'a>(&'a self) -> BoxFuture<'a, Result<(), String>>;
    fn unlock<'a>(&'a self, lock_key: i64) -> BoxFuture<'a, Result<(), String>>;
}

/// PostgreSQL session-level advisory lock wrapper with verify/release lifecycle.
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
                    tracing::warn!(schema = %self.schema, error = %err, "PostgreSQL dispatch lock acquire failed");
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
                    tracing::warn!(schema = %self.schema, error = %err, "PostgreSQL dispatch lock verify failed");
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
                    tracing::warn!(schema = %self.schema, error = %err, "PostgreSQL dispatch lock release failed");
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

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
