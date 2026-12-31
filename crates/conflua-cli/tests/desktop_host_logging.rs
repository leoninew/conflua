use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;
use tempfile::tempdir;

#[test]
fn desktop_host_writes_logs_to_conflua_log_without_polluting_stdout() {
    let tmp_home = tempdir().expect("create isolated temp HOME");
    let bin = env!("CARGO_BIN_EXE_conflua-cli");

    let mut cmd = Command::new(bin);
    cmd.args([
        "desktop-host",
        "--shell",
        "tauri",
        "--updater-mode",
        "bridge",
        "--port",
        "0",
    ])
    .env("HOME", tmp_home.path())
    .env("USERPROFILE", tmp_home.path())
    .env_remove("RUST_LOG")
    .env_remove("CONFLUA_PROFILE")
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

    let mut child = cmd.spawn().expect("spawn conflua-cli desktop-host");
    let stdin = child.stdin.take().expect("stdin pipe");
    let stdout = child.stdout.take().expect("stdout pipe");
    let mut reader = BufReader::new(stdout);

    // 1. First stdout line MUST be a valid D02 `ready` JSONL event (no log pollution).
    let mut ready_line = String::new();
    let n = reader
        .read_line(&mut ready_line)
        .expect("read ready line from stdout");
    assert!(n > 0, "expected ready JSON line on stdout");
    let ready: Value = serde_json::from_str(ready_line.trim())
        .unwrap_or_else(|err| panic!("stdout polluted with non-JSON line {ready_line:?}: {err}"));
    assert_eq!(ready["event"], "ready");
    let url = ready["url"].as_str().expect("ready.url");
    let desktop_token = ready["desktopToken"].as_str().expect("ready.desktopToken");
    let activation_token = ready["activationToken"]
        .as_str()
        .expect("ready.activationToken");

    // 2. Verify `/healthz` and `/local/remote-access/state` respond cleanly over loopback HTTP
    //    while legacy `/local/desktop/*` HTTP control-plane routes are no longer mounted.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    let remote_state_json: Value = rt.block_on(async {
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .expect("reqwest client");
        let health_resp = client
            .get(format!("{url}/healthz"))
            .send()
            .await
            .expect("GET /healthz");
        assert_eq!(health_resp.status().as_u16(), 200);

        let legacy_resp = client
            .get(format!("{url}/local/desktop/shell"))
            .send()
            .await
            .expect("GET /local/desktop/shell");
        assert_eq!(legacy_resp.status().as_u16(), 404);

        let resp = client
            .get(format!("{url}/local/remote-access/state"))
            .send()
            .await
            .expect("GET /local/remote-access/state");
        assert_eq!(resp.status().as_u16(), 200);
        resp.json::<Value>()
            .await
            .expect("parse remote access state json")
    });
    assert!(remote_state_json.is_object());

    // 3. Close stdin to trigger graceful shutdown and read remaining stdout lines.
    drop(stdin);
    let mut remaining_lines = Vec::new();
    let mut buf = String::new();
    loop {
        buf.clear();
        let read = reader.read_line(&mut buf).expect("read stdout");
        if read == 0 {
            break;
        }
        remaining_lines.push(buf.trim().to_string());
    }

    let status = child.wait().expect("wait for desktop-host exit");
    assert!(status.success(), "expected exit 0, got {status}");

    // Every stdout line emitted after `ready` MUST also be valid D02 JSONL (`stopped`).
    assert_eq!(
        remaining_lines.len(),
        1,
        "expected only stopped event on stdout, got: {remaining_lines:?}"
    );
    let stopped: Value = serde_json::from_str(&remaining_lines[0]).unwrap_or_else(|err| {
        panic!(
            "stdout polluted with non-JSON line {:?}: {err}",
            remaining_lines[0]
        )
    });
    assert_eq!(stopped["event"], "stopped");

    // 4. Verify `<HOME>/.conflua/logs/conflua.log` exists, has lifecycle logs, and leaks no tokens.
    let log_path = tmp_home
        .path()
        .join(".conflua")
        .join("logs")
        .join("conflua.log");
    assert!(
        log_path.is_file(),
        "expected log file to exist at {}",
        log_path.display()
    );
    let log_contents = std::fs::read_to_string(&log_path).expect("read conflua.log");
    assert!(
        log_contents.contains("starting desktop host sidecar"),
        "expected startup log in conflua.log, got:\n{log_contents}"
    );
    assert!(
        log_contents.contains("desktop host sidecar ready"),
        "expected ready log in conflua.log, got:\n{log_contents}"
    );
    assert!(
        log_contents.contains("desktop host sidecar stopped"),
        "expected stopped log in conflua.log, got:\n{log_contents}"
    );
    assert!(
        !log_contents.contains(desktop_token),
        "desktopToken must never be logged to conflua.log"
    );
    assert!(
        !log_contents.contains(activation_token),
        "activationToken must never be logged to conflua.log"
    );
}
