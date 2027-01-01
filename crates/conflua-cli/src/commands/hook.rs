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

/// Write or idempotently update a shell-safe LF-terminated `CONFLUA_SESSION_ID` export line in `env_file`.
pub fn append_session_env(env_file: &Path, session_id: &str) -> bool {
    let Ok(parsed) = Uuid::parse_str(session_id.trim()) else {
        return false;
    };
    let canonical = parsed.hyphenated().to_string();
    let export_line = format!("export CONFLUA_SESSION_ID='{canonical}'");
    if let Some(parent) = env_file.parent() {
        if !parent.as_os_str().is_empty() && fs::create_dir_all(parent).is_err() {
            return false;
        }
    }
    if env_file.exists() {
        match fs::read_to_string(env_file) {
            Ok(existing) => {
                let mut existing_session_lines = 0usize;
                let mut matches_canonical = false;
                let mut preserved = Vec::new();
                for raw_line in existing.lines() {
                    let trimmed = raw_line.trim_end_matches('\r');
                    if trimmed
                        .trim_start()
                        .starts_with("export CONFLUA_SESSION_ID=")
                    {
                        existing_session_lines += 1;
                        if trimmed == export_line {
                            matches_canonical = true;
                        }
                    } else {
                        preserved.push(trimmed);
                    }
                }
                if existing_session_lines == 1
                    && matches_canonical
                    && existing.ends_with('\n')
                    && !existing.contains('\r')
                {
                    return true;
                }
                if existing_session_lines > 0 || (!existing.is_empty() && !existing.ends_with('\n'))
                {
                    let mut out = String::new();
                    for line in preserved {
                        out.push_str(line);
                        out.push('\n');
                    }
                    out.push_str(&export_line);
                    out.push('\n');
                    return fs::write(env_file, out.as_bytes()).is_ok();
                }
            }
            Err(err) if err.kind() == io::ErrorKind::InvalidData => {
                // Non-UTF8 existing file: fall through to append-only write so we never corrupt bytes.
            }
            Err(_) => return false,
        }
    }
    let Ok(mut file) = OpenOptions::new().create(true).append(true).open(env_file) else {
        return false;
    };
    let line = format!("{export_line}\n");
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
    fn append_session_env_is_idempotent_updates_previous_and_fixes_missing_newline() {
        let dir = tempdir().unwrap();
        let env_file = dir.path().join("claude.env");
        fs::write(&env_file, b"export EXISTING_VAR='keep'").unwrap();

        // Missing trailing newline on existing file does not corrupt the prior export line.
        assert!(append_session_env(&env_file, VALID_UPPER));
        assert_eq!(
            fs::read(&env_file).unwrap(),
            b"export EXISTING_VAR='keep'\nexport CONFLUA_SESSION_ID='a853edae-e83f-4509-8dcf-6c8f13b9ce53'\n"
        );

        // Repeating the same UUID does not duplicate the export line.
        assert!(append_session_env(&env_file, VALID_CANONICAL));
        assert_eq!(
            fs::read(&env_file).unwrap(),
            b"export EXISTING_VAR='keep'\nexport CONFLUA_SESSION_ID='a853edae-e83f-4509-8dcf-6c8f13b9ce53'\n"
        );

        // A new UUID replaces the previous CONFLUA_SESSION_ID while preserving other vars.
        let other_uuid = "11111111-2222-3333-4444-555555555555";
        assert!(append_session_env(&env_file, other_uuid));
        assert_eq!(
            fs::read(&env_file).unwrap(),
            b"export EXISTING_VAR='keep'\nexport CONFLUA_SESSION_ID='11111111-2222-3333-4444-555555555555'\n"
        );

        // Pre-existing CRLF export line is normalized to LF without duplicating.
        let crlf_file = dir.path().join("crlf.env");
        fs::write(
            &crlf_file,
            b"export CONFLUA_SESSION_ID='a853edae-e83f-4509-8dcf-6c8f13b9ce53'\r\n",
        )
        .unwrap();
        assert!(append_session_env(&crlf_file, VALID_CANONICAL));
        assert_eq!(
            fs::read(&crlf_file).unwrap(),
            b"export CONFLUA_SESSION_ID='a853edae-e83f-4509-8dcf-6c8f13b9ce53'\n"
        );

        // Non-UTF8 existing file falls back to append-only write without corrupting prior bytes.
        let non_utf8_file = dir.path().join("non-utf8.env");
        fs::write(&non_utf8_file, b"\xff\xfe\n").unwrap();
        assert!(append_session_env(&non_utf8_file, VALID_CANONICAL));
        assert_eq!(
            fs::read(&non_utf8_file).unwrap(),
            b"\xff\xfe\nexport CONFLUA_SESSION_ID='a853edae-e83f-4509-8dcf-6c8f13b9ce53'\n"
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
