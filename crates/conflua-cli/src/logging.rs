use tracing_subscriber::EnvFilter;

/// Default stderr tracing filter when `RUST_LOG` is unset.
///
/// Suppresses transient `sqlx` slow-query / slow-acquire `WARN` noise (e.g. cold SQLite WAL init
/// on Windows NTFS) so JSON CLI commands keep `stderr` clean while still surfacing `sqlx` errors
/// and all Conflua warnings.
const DEFAULT_STDERR_FILTER: &str = "warn,sqlx::query=error,sqlx::pool=error";

/// Configure stderr-only tracing for normal CLI and stdio MCP subcommands (keeps stdout pure).
pub fn init_stderr_logging() {
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(DEFAULT_STDERR_FILTER));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .try_init();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_stderr_filter_is_valid_and_suppresses_sqlx_warn_noise() {
        let filter = EnvFilter::try_new(DEFAULT_STDERR_FILTER)
            .expect("default CLI stderr filter should parse");
        let rendered = filter.to_string();
        assert!(rendered.contains("warn"));
        assert!(rendered.contains("sqlx::query=error"));
        assert!(rendered.contains("sqlx::pool=error"));
    }
}
