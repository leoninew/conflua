pub mod files;
pub mod migrations;
pub mod pool;
pub mod repo;
pub mod sql_split;
pub mod url;

pub use files::{
    ChannelMessageHeadWithSeen, LocalImageStore, PreferencesStore, ReadCursorsLoadState,
    ReadCursorsSnapshot, ReadCursorsStore, UiOrderStore,
};
pub use migrations::{
    migrate_database_from_url, migrate_postgres, migrate_sqlite, MigrationResult,
    POSTGRESQL_MIGRATIONS, SQLITE_MIGRATIONS,
};
pub use pool::{
    begin_sqlite_write, open_postgres_pool, open_postgres_pool_with_config, open_sqlite_pool,
    DbBackend, DbPool, PostgresPoolConfig, DEFAULT_POSTGRES_IDLE_IN_TRANSACTION_TIMEOUT_SECS,
    DEFAULT_SQLITE_BUSY_TIMEOUT_MS,
};
pub use repo::{
    validate_publication_replay, ClaimedDeliveryRow, MessageFilter, MessageSearchFilter,
    MessageWindowPage, PublicationRecord, PublishOutcome, QueueMessagePage,
    QueuedActivationCandidate, Storage, UnitOfWork, QUEUED_NOTE,
};
pub use url::{normalize_database_url, redact_secrets, ParsedDatabaseUrl};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("{0}")]
    InvalidConfig(String),

    #[error("{0}")]
    MigrationFailed(String),

    #[error("database error: {0}")]
    Database(String),
}

impl StorageError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidConfig(_) => "migration_config_invalid",
            Self::MigrationFailed(_) | Self::Database(_) => "migration_failed",
        }
    }
}
