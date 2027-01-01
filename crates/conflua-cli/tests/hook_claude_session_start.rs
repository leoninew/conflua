use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

use tempfile::tempdir;

const VALID_UPPER: &str = "A853EDAE-E83F-4509-8DCF-6C8F13B9CE53";

#[test]
fn subprocess_hook_is_silent_hidden_from_help_and_matches_contract() {
    let bin = env!("CARGO_BIN_EXE_conflua-cli");
    let help = Command::new(bin).arg("--help").output().unwrap();
    assert!(help.status.success());
    let help_stdout = String::from_utf8_lossy(&help.stdout);
    assert!(!help_stdout.contains("claude-session-start"));
    assert!(!help_stdout
        .lines()
        .any(|line| line.trim_start().starts_with("hook")));

    let dir = tempdir().unwrap();
    let env_file = dir.path().join("nested space dir").join("claude.env");
    let mut child = Command::new(bin)
        .args(["hook", "claude-session-start"])
        .env("CLAUDE_ENV_FILE", &env_file)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(format!(r#"{{"session_id":"{VALID_UPPER}"}}"#).as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
    assert_eq!(
        fs::read(&env_file).unwrap(),
        b"export CONFLUA_SESSION_ID='a853edae-e83f-4509-8dcf-6c8f13b9ce53'\n"
    );

    // Repeating with the same session_id is idempotent and does not duplicate the export line.
    let mut repeat_child = Command::new(bin)
        .args(["hook", "claude-session-start"])
        .env("CLAUDE_ENV_FILE", &env_file)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    repeat_child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(format!(r#"{{"session_id":"{VALID_UPPER}"}}"#).as_bytes())
        .unwrap();
    let repeat_output = repeat_child.wait_with_output().unwrap();
    assert_eq!(repeat_output.status.code(), Some(0));
    assert!(repeat_output.stdout.is_empty());
    assert!(repeat_output.stderr.is_empty());
    assert_eq!(
        fs::read(&env_file).unwrap(),
        b"export CONFLUA_SESSION_ID='a853edae-e83f-4509-8dcf-6c8f13b9ce53'\n"
    );

    let mut bad_child = Command::new(bin)
        .args(["hook", "claude-session-start"])
        .env("CLAUDE_ENV_FILE", &env_file)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    bad_child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(br#"{"session_id":"$(whoami)"}"#)
        .unwrap();
    let bad_output = bad_child.wait_with_output().unwrap();
    assert_eq!(bad_output.status.code(), Some(0));
    assert!(bad_output.stdout.is_empty());
    assert!(bad_output.stderr.is_empty());
    assert_eq!(
        fs::read(&env_file).unwrap(),
        b"export CONFLUA_SESSION_ID='a853edae-e83f-4509-8dcf-6c8f13b9ce53'\n"
    );

    let no_env = Command::new(bin)
        .args(["hook", "claude-session-start"])
        .env_remove("CLAUDE_ENV_FILE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert_eq!(no_env.status.code(), Some(0));
    assert!(no_env.stdout.is_empty());
    assert!(no_env.stderr.is_empty());
}
