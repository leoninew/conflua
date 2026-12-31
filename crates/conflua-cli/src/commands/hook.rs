use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::Path;

use clap::{Args, Subcommand};
use serde_json::Value;
use uuid::Uuid;

#[derive(Debug, Args)]
#[command(hide = true)]
pub struct HookArgs {
    #[command(subcommand)]
    pub command: HookCommand,
}

#[derive(Debug, Subcommand)]
pub enum HookCommand {
    /// Export Claude Code SessionStart session_id to CLAUDE_ENV_FILE.
    #[command(name = "claude-session-start", hide = true)]
    ClaudeSessionStart,
}

/// Extract and canonicalize a UUID `session_id` from Claude Code hook stdin JSON.
pub fn extract_session_id(raw_stdin: &str) -> Option<String> {
    let trimmed = raw_stdin.trim();
    if trimmed.is_empty() {
        return None;
    }
    let payload: Value = serde_json::from_str(trimmed).ok()?;
    let raw_session_id = payload.as_object()?.get("session_id")?.as_str()?;
    let candidate = raw_session_id.trim();
    if candidate.is_empty() {
        return None;
    }
    let parsed = Uuid::parse_str(candidate).ok()?;
    Some(parsed.hyphenated().to_string())
}

/// Append a shell-safe LF-terminated `CONFLUA_SESSION_ID` export line to `env_file`.
pub fn append_session_env(env_file: &Path, session_id: &str) -> bool {
    let Ok(parsed) = Uuid::parse_str(session_id.trim()) else {
        return false;
    };
    let canonical = parsed.hyphenated().to_string();
    if let Some(parent) = env_file.parent() {
        if !parent.as_os_str().is_empty() && fs::create_dir_all(parent).is_err() {
            return false;
        }
    }
    let Ok(mut file) = OpenOptions::new().create(true).append(true).open(env_file) else {
        return false;
    };
    let line = format!("export CONFLUA_SESSION_ID='{canonical}'\n");
    file.write_all(line.as_bytes()).is_ok()
}

fn run_claude_session_start_io(raw_env_file: Option<&str>, mut reader: impl Read) -> i32 {
    let Some(env_file) = raw_env_file
        .map(str::trim)
        .filter(|value| !value.is_empty())
    else {
        return 0;
    };
    let mut raw_stdin = String::new();
    if reader.read_to_string(&mut raw_stdin).is_err() {
        return 0;
    }
    let Some(session_id) = extract_session_id(&raw_stdin) else {
        return 0;
    };
    let _ = append_session_env(Path::new(env_file), &session_id);
    0
}

pub fn run(args: HookArgs) -> i32 {
    match args.command {
        HookCommand::ClaudeSessionStart => {
            let env_file = std::env::var("CLAUDE_ENV_FILE").ok();
            let stdin = io::stdin();
            run_claude_session_start_io(env_file.as_deref(), stdin.lock())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    const VALID_UPPER: &str = "A853EDAE-E83F-4509-8DCF-6C8F13B9CE53";
    const VALID_CANONICAL: &str = "a853edae-e83f-4509-8dcf-6c8f13b9ce53";
    const VALID_COMPACT: &str = "A853EDAEE83F45098DCF6C8F13B9CE53";

    const INVALID_PAYLOADS: &[&str] = &[
        "",
        "not-json",
        "[]",
        "{}",
        r#"{"session_id": ""}"#,
        r#"{"session_id": 12345}"#,
        r#"{"session_id": "not-a-uuid"}"#,
        r#"{"session_id": "$(whoami)"}"#,
        r#"{"session_id": "a853edae-e83f-4509-8dcf-6c8f13b9ce53'; rm -rf /"}"#,
    ];

    #[test]
    fn extract_session_id_normalizes_case_and_compact_uuid() {
        let hyphenated =
            format!(r#"{{"session_id": "  {VALID_UPPER}  ", "hook_event_name": "SessionStart"}}"#);
        assert_eq!(
            extract_session_id(&hyphenated).as_deref(),
            Some(VALID_CANONICAL)
        );

        let compact = format!(r#"{{"session_id": "{VALID_COMPACT}"}}"#);
        assert_eq!(
            extract_session_id(&compact).as_deref(),
            Some(VALID_CANONICAL)
        );
    }

    #[test]
    fn extract_session_id_rejects_all_invalid_and_injection_payloads() {
        for raw in INVALID_PAYLOADS {
            assert_eq!(extract_session_id(raw), None, "expected None for {raw:?}");
        }
        assert_eq!(
            extract_session_id(
                r#"{"session_id": "a853edae-e83f-4509-8dcf-6c8f13b9ce53\necho pwn"}"#
            ),
            None
        );
    }

    #[test]
    fn append_session_env_creates_parent_preserves_existing_and_uses_lf() {
        let dir = tempdir().unwrap();
        let env_file = dir.path().join("env dir with spaces").join("claude.env");
        fs::create_dir_all(env_file.parent().unwrap()).unwrap();
        fs::write(&env_file, b"export EXISTING_VAR='keep'\n").unwrap();

        let payload = format!(r#"{{"session_id": "  {VALID_UPPER}  "}}"#);
        let rc = run_claude_session_start_io(env_file.to_str(), payload.as_bytes());
        assert_eq!(rc, 0);
        assert_eq!(
            fs::read(&env_file).unwrap(),
            b"export EXISTING_VAR='keep'\nexport CONFLUA_SESSION_ID='a853edae-e83f-4509-8dcf-6c8f13b9ce53'\n"
        );

        let nested_file = dir.path().join("a").join("b").join("claude.env");
        assert!(append_session_env(&nested_file, VALID_COMPACT));
        assert_eq!(
            fs::read(&nested_file).unwrap(),
            b"export CONFLUA_SESSION_ID='a853edae-e83f-4509-8dcf-6c8f13b9ce53'\n"
        );
    }

    #[test]
    fn ignores_missing_env_file_invalid_payloads_and_unwritable_parent() {
        let dir = tempdir().unwrap();
        let missing_target = dir.path().join("should-not-exist.env");
        let valid_payload = format!(r#"{{"session_id": "{VALID_CANONICAL}"}}"#);

        assert_eq!(
            run_claude_session_start_io(None, valid_payload.as_bytes()),
            0
        );
        assert_eq!(
            run_claude_session_start_io(Some("   "), valid_payload.as_bytes()),
            0
        );
        assert!(!missing_target.exists());

        for raw in INVALID_PAYLOADS {
            assert_eq!(
                run_claude_session_start_io(missing_target.to_str(), raw.as_bytes()),
                0
            );
            assert!(!missing_target.exists(), "file created for {raw:?}");
        }

        // Using a regular file as the parent directory deterministically fails create_dir_all/open.
        let blocking_file = dir.path().join("not-a-dir");
        fs::write(&blocking_file, b"file").unwrap();
        let unwritable_target = blocking_file.join("claude.env");
        assert!(!append_session_env(&unwritable_target, VALID_CANONICAL));
        assert_eq!(
            run_claude_session_start_io(unwritable_target.to_str(), valid_payload.as_bytes()),
            0
        );
    }
}
