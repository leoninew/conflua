pub mod config;
pub mod domain_error;
pub mod errors;
pub mod markdown;
pub mod models;
pub mod preferences;
pub mod sidecar;
pub mod tsid;
pub mod ui_order;

pub const APP_NAME: &str = "conflua";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Format version string matching Python Click's `@click.version_option`.
pub fn cli_version_line() -> String {
    format!("{APP_NAME}, version {VERSION}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_version_line_matches_python_click_format() {
        assert_eq!(cli_version_line(), format!("conflua, version {VERSION}"));
        assert_eq!(VERSION, "0.239.2");
    }
}
