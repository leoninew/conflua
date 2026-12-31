use std::path::{Path, PathBuf};

use url::Url;

use crate::{DbBackend, StorageError};

const SENSITIVE_QUERY_KEYS: &[&str] = &["password", "sslpassword", "sslkey", "oauth_client_secret"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedDatabaseUrl {
    Sqlite {
        /// Canonical sqlx connection URL (e.g. `sqlite://...` or `sqlite::memory:`).
        url: String,
        /// Resolved filesystem path when not in-memory.
        file_path: Option<PathBuf>,
        /// Original raw URL kept only for secret redaction.
        raw_secret: String,
    },
    Postgres {
        /// Normalized `postgresql://...` URL accepted by sqlx.
        url: String,
        /// Secrets extracted for log/error redaction.
        secrets: Vec<String>,
    },
}

impl ParsedDatabaseUrl {
    pub fn backend(&self) -> DbBackend {
        match self {
            Self::Sqlite { .. } => DbBackend::Sqlite,
            Self::Postgres { .. } => DbBackend::Postgres,
        }
    }

    pub fn redact(&self, message: &str) -> String {
        match self {
            Self::Sqlite { raw_secret, .. } => redact_secrets(message, &[raw_secret.as_str()]),
            Self::Postgres { secrets, .. } => {
                let refs: Vec<&str> = secrets.iter().map(String::as_str).collect();
                redact_secrets(message, &refs)
            }
        }
    }
}

/// Normalize SQLAlchemy-style or standard database URLs for `sqlx`.
pub fn normalize_database_url(
    raw: &str,
    path_root: &Path,
) -> Result<ParsedDatabaseUrl, StorageError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(StorageError::InvalidConfig(
            "Invalid database.url: value is empty".into(),
        ));
    }

    let (scheme, rest) = trimmed.split_once("://").ok_or_else(|| {
        StorageError::InvalidConfig("Invalid database.url: missing '://' separator".into())
    })?;
    let scheme_lower = scheme.to_ascii_lowercase();

    match scheme_lower.as_str() {
        "sqlite" | "sqlite+pysqlite" | "sqlite+aiosqlite" => {
            parse_sqlite_url(trimmed, rest, path_root)
        }
        "postgresql"
        | "postgres"
        | "postgresql+psycopg"
        | "postgresql+psycopg2"
        | "postgresql+asyncpg" => parse_postgres_url(trimmed, rest),
        other => Err(StorageError::InvalidConfig(format!(
            "Unsupported database backend scheme: {other}"
        ))),
    }
}

fn parse_sqlite_url(
    raw: &str,
    rest: &str,
    path_root: &Path,
) -> Result<ParsedDatabaseUrl, StorageError> {
    // Strip query string if any; preserve it when building path if needed.
    let (path_part, _query) = match rest.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (rest, None),
    };

    if path_part == ":memory:" || path_part == "/:memory:" {
        return Ok(ParsedDatabaseUrl::Sqlite {
            url: "sqlite::memory:".into(),
            file_path: None,
            raw_secret: raw.into(),
        });
    }

    // In SQLAlchemy URLs:
    // - `sqlite:///rel/path.db` => rest is `/rel/path.db` (relative to path_root)
    // - `sqlite:////abs/path.db` => rest is `//abs/path.db` (absolute `/abs/path.db`)
    // - `sqlite:///C:/abs/path.db` => rest is `/C:/abs/path.db` (Windows drive absolute)
    let raw_db_path = if let Some(abs) = path_part.strip_prefix("//") {
        format!("/{abs}")
    } else if let Some(after_slash) = path_part.strip_prefix('/') {
        after_slash.to_string()
    } else {
        path_part.to_string()
    };

    if raw_db_path.is_empty() {
        return Err(StorageError::InvalidConfig(
            "Invalid database.url: SQLite database path is empty".into(),
        ));
    }

    let candidate = Path::new(&raw_db_path);
    let resolved = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        path_root.join(candidate)
    };

    Ok(ParsedDatabaseUrl::Sqlite {
        url: format!("sqlite://{}", resolved.display()),
        file_path: Some(resolved),
        raw_secret: raw.into(),
    })
}

fn parse_postgres_url(raw: &str, rest: &str) -> Result<ParsedDatabaseUrl, StorageError> {
    let normalized = format!("postgresql://{rest}");
    let parsed = Url::parse(&normalized)
        .map_err(|_| StorageError::InvalidConfig("Invalid database.url".into()))?;
    if parsed.host_str().is_none() {
        return Err(StorageError::InvalidConfig(
            "Invalid database.url: PostgreSQL host is required".into(),
        ));
    }

    let mut secrets = vec![raw.to_string(), normalized.clone()];
    if let Some(password) = parsed.password() {
        if !password.is_empty() {
            secrets.push(password.to_string());
            if let Ok(decoded) = percent_decode(password) {
                if decoded != password {
                    secrets.push(decoded);
                }
            }
        }
    }
    for (k, v) in parsed.query_pairs() {
        if SENSITIVE_QUERY_KEYS.contains(&k.to_ascii_lowercase().as_str()) && !v.is_empty() {
            secrets.push(v.into_owned());
        }
    }

    Ok(ParsedDatabaseUrl::Postgres {
        url: normalized,
        secrets,
    })
}

fn percent_decode(input: &str) -> Result<String, ()> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = hex_val(bytes[i + 1]).ok_or(())?;
            let lo = hex_val(bytes[i + 2]).ok_or(())?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| ())
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn redact_secrets(message: &str, secrets: &[&str]) -> String {
    let mut sorted: Vec<&str> = secrets.iter().copied().filter(|s| !s.is_empty()).collect();
    sorted.sort_by_key(|s| std::cmp::Reverse(s.len()));
    sorted.dedup();
    let mut out = message.to_string();
    for secret in sorted {
        out = out.replace(secret, "***");
    }
    out
}

pub fn validate_postgresql_schema(schema: &str) -> Result<&str, StorageError> {
    let trimmed = schema.trim();
    if trimmed.is_empty() || trimmed.len() > 63 {
        return Err(StorageError::InvalidConfig(
            "database.postgresql_schema must match ^[a-z_][a-z0-9_]{0,62}$".into(),
        ));
    }
    let mut chars = trimmed.chars();
    let first = chars.next().expect("non-empty");
    if !(first.is_ascii_lowercase() || first == '_') {
        return Err(StorageError::InvalidConfig(
            "database.postgresql_schema must match ^[a-z_][a-z0-9_]{0,62}$".into(),
        ));
    }
    if !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
        return Err(StorageError::InvalidConfig(
            "database.postgresql_schema must match ^[a-z_][a-z0-9_]{0,62}$".into(),
        ));
    }
    if trimmed.starts_with("pg_") {
        return Err(StorageError::InvalidConfig(
            "database.postgresql_schema cannot use reserved 'pg_' prefix".into(),
        ));
    }
    Ok(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_sqlite_relative_absolute_and_memory_urls() {
        let root = Path::new("/opt/conflua");

        let rel = normalize_database_url("sqlite+pysqlite:///./data/conflua.db", root).unwrap();
        assert_eq!(rel.backend(), DbBackend::Sqlite);
        assert!(matches!(
            rel,
            ParsedDatabaseUrl::Sqlite { file_path: Some(p), .. } if p == Path::new("/opt/conflua/./data/conflua.db")
        ));

        let abs = normalize_database_url("sqlite+pysqlite:////tmp/test.db", root).unwrap();
        assert!(matches!(
            abs,
            ParsedDatabaseUrl::Sqlite { file_path: Some(p), .. } if p == Path::new("/tmp/test.db")
        ));

        let mem = normalize_database_url("sqlite:///:memory:", root).unwrap();
        assert!(matches!(
            mem,
            ParsedDatabaseUrl::Sqlite { ref url, file_path: None, .. } if url == "sqlite::memory:"
        ));
    }

    #[test]
    fn normalizes_postgres_url_and_redacts_password() {
        let root = Path::new("/opt/conflua");
        let parsed = normalize_database_url(
            "postgresql+psycopg://app:s3cr3t%21@127.0.0.1:5432/conflua",
            root,
        )
        .unwrap();
        assert_eq!(parsed.backend(), DbBackend::Postgres);
        let redacted = parsed.redact("connect failed for s3cr3t! on postgresql+psycopg://app:s3cr3t%21@127.0.0.1:5432/conflua");
        assert!(!redacted.contains("s3cr3t"));
        assert!(redacted.contains("***"));
    }

    #[test]
    fn rejects_invalid_and_unsupported_urls() {
        let root = Path::new("/opt/conflua");
        assert!(normalize_database_url("", root).is_err());
        assert!(normalize_database_url("not-a-url", root).is_err());
        assert!(normalize_database_url("mysql://root@localhost/db", root).is_err());
    }

    #[test]
    fn validates_postgresql_schema_names() {
        assert_eq!(validate_postgresql_schema("public").unwrap(), "public");
        assert_eq!(validate_postgresql_schema("app_v2").unwrap(), "app_v2");
        assert!(validate_postgresql_schema("pg_catalog").is_err());
        assert!(validate_postgresql_schema("Bad-Name").is_err());
        assert!(validate_postgresql_schema("").is_err());
    }
}
