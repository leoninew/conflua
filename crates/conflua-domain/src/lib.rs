pub mod config;
pub mod errors;
pub mod sidecar;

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
        let parts: Vec<&str> = VERSION.split('.').collect();
        assert_eq!(parts.len(), 3, "expected semver major.minor.patch");
        assert!(parts.iter().all(|part| part.parse::<u32>().is_ok()));
    }
}
