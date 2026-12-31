use std::collections::HashMap;
use std::path::{Path, PathBuf};

use conflua_domain::config::default_user_data_root;
use conflua_domain::errors::{ErrorEnvelope, SuccessEnvelope};
use conflua_storage::{
    migrate_database_from_url, normalize_database_url, DEFAULT_SQLITE_BUSY_TIMEOUT_MS,
};

use crate::OutputFormat;

const DEFAULT_DATABASE_URL: &str = "sqlite+pysqlite:///./data/conflua.db";
const DEFAULT_POSTGRESQL_SCHEMA: &str = "public";
const DEFAULT_CONNECT_TIMEOUT_SECS: u64 = 5;

const EXIT_OK: i32 = 0;
const EXIT_CONFIG_INVALID: i32 = 2;
const EXIT_MIGRATION_FAILED: i32 = 5;

#[derive(Debug, Clone)]
pub struct MigrateConfig {
    pub database_url: String,
    pub path_root: PathBuf,
    pub sqlite_busy_timeout_ms: u64,
    pub postgresql_schema: String,
    pub connect_timeout_secs: u64,
}

fn load_dotenv_file(path: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if !path.is_file() {
        return map;
    }
    if let Ok(iter) = dotenvy::from_path_iter(path) {
        for item in iter.flatten() {
            map.insert(item.0, item.1);
        }
    }
    map
}

fn get_setting(key: &str, dotenv: &HashMap<String, String>) -> Option<String> {
    std::env::var(key).ok().or_else(|| dotenv.get(key).cloned())
}

pub fn load_migrate_config(
    user_root_override: Option<&Path>,
    cwd_override: Option<&Path>,
) -> Result<MigrateConfig, String> {
    let env_profile = std::env::var("CONFLUA_PROFILE")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let (dotenv_path, path_root) = if let Some(profile) = env_profile {
        let base = cwd_override
            .map(Path::to_path_buf)
            .or_else(|| std::env::current_dir().ok())
            .ok_or_else(|| "Unable to determine current working directory".to_string())?;
        (base.join(format!(".env.{profile}")), base)
    } else {
        let root = user_root_override
            .map(Path::to_path_buf)
            .or_else(default_user_data_root)
            .ok_or_else(|| "Unable to determine user data root (~/.conflua)".to_string())?;
        (root.join(".env"), root)
    };

    let dotenv = load_dotenv_file(&dotenv_path);

    let database_url = get_setting("CONFLUA_DATABASE__URL", &dotenv)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_DATABASE_URL.to_string());

    let sqlite_busy_timeout_ms =
        match get_setting("CONFLUA_DATABASE__SQLITE_BUSY_TIMEOUT_MS", &dotenv) {
            Some(raw) if !raw.trim().is_empty() => raw
                .trim()
                .parse::<u64>()
                .ok()
                .filter(|v| (1000..=300_000).contains(v))
                .ok_or_else(|| {
                    "Invalid database.sqlite_busy_timeout_ms: expected integer in 1000..=300000"
                        .to_string()
                })?,
            _ => DEFAULT_SQLITE_BUSY_TIMEOUT_MS,
        };

    let connect_timeout_secs = match get_setting("CONFLUA_DATABASE__CONNECT_TIMEOUT", &dotenv) {
        Some(raw) if !raw.trim().is_empty() => raw
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|v| (1..=300).contains(v))
            .ok_or_else(|| {
                "Invalid database.connect_timeout: expected integer in 1..=300".to_string()
            })?,
        _ => DEFAULT_CONNECT_TIMEOUT_SECS,
    };

    let postgresql_schema = get_setting("CONFLUA_DATABASE__POSTGRESQL_SCHEMA", &dotenv)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_POSTGRESQL_SCHEMA.to_string());

    Ok(MigrateConfig {
        database_url,
        path_root,
        sqlite_busy_timeout_ms,
        postgresql_schema,
        connect_timeout_secs,
    })
}

fn emit_error(output: OutputFormat, code: &str, message: &str) {
    match output {
        OutputFormat::Json => {
            let envelope = ErrorEnvelope::new(code, message);
            let serialized = serde_json::to_string_pretty(&envelope)
                .unwrap_or_else(|_| r#"{"requestId":null,"error":{"code":"internal_error","message":"serialization failed"}}"#.into());
            eprintln!("{serialized}");
        }
        OutputFormat::Text => {
            eprintln!("{message}");
        }
    }
}

pub async fn run(output: OutputFormat) -> i32 {
    let config = match load_migrate_config(None, None) {
        Ok(cfg) => cfg,
        Err(message) => {
            emit_error(output, "migration_config_invalid", &message);
            return EXIT_CONFIG_INVALID;
        }
    };

    let parsed = match normalize_database_url(&config.database_url, &config.path_root) {
        Ok(url) => url,
        Err(err) => {
            emit_error(output, err.code(), &err.to_string());
            return EXIT_CONFIG_INVALID;
        }
    };

    let result = match migrate_database_from_url(
        &parsed,
        Some(config.sqlite_busy_timeout_ms),
        &config.postgresql_schema,
        config.connect_timeout_secs,
    )
    .await
    {
        Ok(res) => res,
        Err(err) => {
            let exit_code = if err.code() == "migration_config_invalid" {
                EXIT_CONFIG_INVALID
            } else {
                EXIT_MIGRATION_FAILED
            };
            emit_error(output, err.code(), &err.to_string());
            return exit_code;
        }
    };

    match output {
        OutputFormat::Json => {
            let envelope = SuccessEnvelope::new(&result);
            let serialized = serde_json::to_string_pretty(&envelope)
                .expect("MigrationResult serializes cleanly");
            println!("{serialized}");
        }
        OutputFormat::Text => {
            println!("backend: {}", result.backend);
            println!("status: {}", result.status);
        }
    }

    EXIT_OK
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn loads_database_url_from_user_root_dotenv() {
        // Only run when ambient env var is unset to stay deterministic.
        if std::env::var_os("CONFLUA_DATABASE__URL").is_some()
            || std::env::var_os("CONFLUA_PROFILE").is_some()
        {
            return;
        }
        let dir = tempdir().unwrap();
        let env_path = dir.path().join(".env");
        std::fs::write(
            &env_path,
            "CONFLUA_DATABASE__URL=sqlite+pysqlite:///./custom.db\n",
        )
        .unwrap();

        let cfg = load_migrate_config(Some(dir.path()), None).unwrap();
        assert_eq!(cfg.database_url, "sqlite+pysqlite:///./custom.db");
        assert_eq!(cfg.path_root, dir.path());
        assert_eq!(cfg.sqlite_busy_timeout_ms, DEFAULT_SQLITE_BUSY_TIMEOUT_MS);
    }
}
