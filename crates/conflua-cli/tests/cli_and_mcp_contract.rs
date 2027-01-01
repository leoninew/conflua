use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::SocketAddr;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use conflua_domain::models::{Presence, Room, Session};
use conflua_domain::{cli_version_line, VERSION};
use conflua_storage::{open_sqlite_pool, DbPool, Storage};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, Notify};
use tokio_tungstenite::tungstenite::Message as WsMessage;

const CLI_BIN: &str = env!("CARGO_BIN_EXE_conflua-cli");

#[derive(Debug, Clone)]
struct RecordedRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: String,
}

#[derive(Default)]
struct StubState {
    requests: Vec<RecordedRequest>,
    inbox_items: Vec<Value>,
    acked_ids: Vec<String>,
    tasks: Vec<Value>,
    event_id: i64,
    session_close_mode: String,
    rooms: Vec<Value>,
    channels: Vec<Value>,
    messages: Vec<Value>,
}

struct StubServer {
    addr: SocketAddr,
    state: Arc<Mutex<StubState>>,
    ws_tx: broadcast::Sender<Value>,
    ws_connected: Arc<Notify>,
    handle: tokio::task::JoinHandle<()>,
}

impl Drop for StubServer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

impl StubServer {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let state = Arc::new(Mutex::new(StubState {
            session_close_mode: "closed".to_string(),
            ..Default::default()
        }));
        let (ws_tx, _) = broadcast::channel::<Value>(32);
        let ws_connected = Arc::new(Notify::new());

        let state_bg = Arc::clone(&state);
        let ws_tx_bg = ws_tx.clone();
        let ws_conn_bg = Arc::clone(&ws_connected);
        let handle = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let st = Arc::clone(&state_bg);
                let tx = ws_tx_bg.clone();
                let connected = Arc::clone(&ws_conn_bg);
                tokio::spawn(async move {
                    handle_connection(stream, st, tx, connected).await;
                });
            }
        });

        Self {
            addr,
            state,
            ws_tx,
            ws_connected,
            handle,
        }
    }

    fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }
}

async fn read_http_head(stream: &mut TcpStream) -> Option<(Vec<u8>, usize)> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    loop {
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            return Some((buf, pos + 4));
        }
        if buf.len() > 64 * 1024 {
            return None;
        }
    }
}

async fn handle_connection(
    mut stream: TcpStream,
    state: Arc<Mutex<StubState>>,
    ws_tx: broadcast::Sender<Value>,
    ws_connected: Arc<Notify>,
) {
    let Some((mut buf, header_end)) = read_http_head(&mut stream).await else {
        return;
    };
    let head_str = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head_str.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let raw_target = parts.next().unwrap_or("/").to_string();
    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    if headers
        .get("upgrade")
        .is_some_and(|v| v.eq_ignore_ascii_case("websocket"))
    {
        // Complete RFC 6455 handshake directly so we keep the already-read request bytes intact.
        let Some(ws_key) = headers.get("sec-websocket-key") else {
            return;
        };
        let accept =
            tokio_tungstenite::tungstenite::handshake::derive_accept_key(ws_key.as_bytes());
        let resp = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
        );
        if stream.write_all(resp.as_bytes()).await.is_err() {
            return;
        }
        let mut ws = tokio_tungstenite::WebSocketStream::from_raw_socket(
            stream,
            tokio_tungstenite::tungstenite::protocol::Role::Server,
            None,
        )
        .await;
        let mut rx = ws_tx.subscribe();
        let initial_ev = state.lock().unwrap().event_id;
        let _ = ws
            .send(WsMessage::Text(
                json!({
                    "events": [],
                    "nextEventId": initial_ev,
                    "hasMore": false,
                    "resyncRequired": false,
                })
                .to_string()
                .into(),
            ))
            .await;
        ws_connected.notify_waiters();

        loop {
            tokio::select! {
                Ok(frame) = rx.recv() => {
                    if ws.send(WsMessage::Text(frame.to_string().into())).await.is_err() {
                        break;
                    }
                }
                incoming = ws.next() => {
                    match incoming {
                        Some(Ok(WsMessage::Ping(p))) => {
                            let _ = ws.send(WsMessage::Pong(p)).await;
                        }
                        Some(Ok(WsMessage::Close(_))) | None | Some(Err(_)) => break,
                        _ => {}
                    }
                }
            }
        }
        return;
    }

    let content_len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    while buf.len() < header_end + content_len {
        let mut tmp = vec![0u8; (header_end + content_len - buf.len()).min(4096)];
        let Ok(n) = stream.read(&mut tmp).await else {
            return;
        };
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    let body = String::from_utf8_lossy(&buf[header_end..buf.len().min(header_end + content_len)])
        .to_string();
    let path_only = raw_target
        .split('?')
        .next()
        .unwrap_or(&raw_target)
        .to_string();

    let (status, payload) = {
        let mut st = state.lock().unwrap();
        st.requests.push(RecordedRequest {
            method: method.clone(),
            path: raw_target.clone(),
            headers: headers.clone(),
            body: body.clone(),
        });
        route_stub_request(&mut st, &method, &path_only, &body)
    };

    let reason = match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        404 => "Not Found",
        409 => "Conflict",
        422 => "Unprocessable Entity",
        500 => "Internal Server Error",
        _ => "OK",
    };
    let body_bytes = if status == 204 {
        Vec::new()
    } else {
        serde_json::to_vec(&payload).unwrap()
    };
    let header_out = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nX-Request-Id: req-stub-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body_bytes.len()
    );
    let _ = stream.write_all(header_out.as_bytes()).await;
    if !body_bytes.is_empty() {
        let _ = stream.write_all(&body_bytes).await;
    }
}

fn route_stub_request(st: &mut StubState, method: &str, path: &str, body: &str) -> (u16, Value) {
    let parsed_body: Value = serde_json::from_str(body).unwrap_or_else(|_| json!({}));

    match (method, path) {
        ("GET", "/api/preferences") => (
            200,
            json!({"language": "zh-CN", "resolvedLanguage": "zh-CN"}),
        ),
        ("GET", "/api/room") => (200, json!(st.rooms)),
        ("POST", "/api/room") => {
            let room = json!({
                "id": "r_stub_1",
                "name": parsed_body.get("name").and_then(Value::as_str).unwrap_or("Room"),
                "workspacePath": parsed_body.get("workspacePath").and_then(Value::as_str).unwrap_or("/tmp"),
            });
            st.rooms.push(room.clone());
            (201, room)
        }
        ("DELETE", "/api/room/missing") => (
            404,
            json!({"error": "Room not found", "code": "room_not_found", "requestId": "req-stub-1"}),
        ),
        ("POST", "/api/room/r_stub_1/channel/issue-id") => (200, json!({"channelId": "ch_stub_1"})),
        ("POST", "/api/room/r_stub_1/channel") => {
            let ch = json!({
                "id": "ch_stub_1",
                "roomId": "r_stub_1",
                "name": parsed_body.get("name").and_then(Value::as_str).unwrap_or("General"),
            });
            st.channels.push(ch.clone());
            (201, ch)
        }
        ("GET", "/api/channel/ch_stub_1") => (
            200,
            st.channels.first().cloned().unwrap_or_else(
                || json!({"id": "ch_stub_1", "roomId": "r_stub_1", "name": "General"}),
            ),
        ),
        ("GET", p)
            if p.starts_with("/api/channel/ch_stub_1/session/") && p.ends_with("/member") =>
        {
            (
                200,
                json!({"id": "m_ext_1", "name": "ExternalWorker", "hostingMode": "external"}),
            )
        }
        ("POST", "/api/channel/ch_stub_1/member/add") => (
            201,
            json!({
                "id": "m_added_1",
                "name": parsed_body.get("name").and_then(Value::as_str).unwrap_or("worker"),
                "hostingMode": parsed_body.get("hostingMode").and_then(Value::as_str).unwrap_or("managed"),
            }),
        ),
        ("GET", "/api/channel/ch_stub_1/member/tree") => (
            200,
            json!({"groups": [], "members": [{"id": "m_ext_1", "name": "ExternalWorker"}]}),
        ),
        ("GET", "/api/channel/ch_stub_1/member/m_ext_1/catalog") => (
            200,
            json!({"channelId": "ch_stub_1", "members": [{"id": "m_ext_1", "name": "ExternalWorker"}]}),
        ),
        ("POST", "/api/channel/ch_stub_1/task") => {
            let task = json!({
                "id": "t_stub_1",
                "seq": 1,
                "title": parsed_body.get("title").and_then(Value::as_str).unwrap_or("Task 1"),
                "status": "todo",
            });
            st.tasks.push(task.clone());
            (201, task)
        }
        ("GET", "/api/channel/ch_stub_1/task") => (200, json!({"tasks": st.tasks})),
        ("PATCH", "/api/channel/ch_stub_1/task/t_stub_1") => {
            if let Some(t) = st.tasks.first_mut() {
                if let Some(status) = parsed_body.get("status").and_then(Value::as_str) {
                    t["status"] = json!(status);
                }
                (200, t.clone())
            } else {
                (
                    404,
                    json!({"error": "Task not found", "code": "task_not_found"}),
                )
            }
        }
        ("DELETE", "/api/channel/ch_stub_1/task/t_stub_1") => {
            st.tasks.retain(|t| t["id"] != "t_stub_1");
            (200, json!({"id": "t_stub_1", "deleted": true}))
        }
        ("POST", "/api/channel/ch_stub_1/member/m_ext_1/message") => {
            let msg = json!({
                "id": "msg_stub_1",
                "seq": 1,
                "content": parsed_body.get("content").and_then(Value::as_str).unwrap_or(""),
                "publicationId": parsed_body.get("publicationId").cloned().unwrap_or(Value::Null),
            });
            st.messages.push(msg.clone());
            (201, msg)
        }
        ("POST", "/api/channel/ch_stub_1/message") => {
            let msg = json!({
                "id": "msg_stub_1",
                "seq": 1,
                "content": parsed_body.get("content").and_then(Value::as_str).unwrap_or(""),
                "publicationId": parsed_body.get("publicationId").cloned().unwrap_or(Value::Null),
            });
            st.messages.push(msg.clone());
            (201, msg)
        }
        ("POST", "/api/channel/ch_cross/message") => {
            let src = parsed_body
                .get("sourceChannelId")
                .and_then(Value::as_str)
                .map(str::to_string);
            let mut msg = json!({
                "id": "msg_cross_1",
                "seq": 1,
                "content": parsed_body.get("content").and_then(Value::as_str).unwrap_or(""),
                "publicationId": parsed_body.get("publicationId").cloned().unwrap_or(Value::Null),
                "senderId": "m_src_1",
                "senderName": "产品",
            });
            if let Some(ref s) = src {
                msg["senderChannelId"] = json!(s);
                msg["senderChannelName"] = json!("main");
            }
            st.messages.push(msg.clone());
            (201, msg)
        }
        ("GET", "/api/channel/ch_cross/publication/pub-cross-1") => (
            200,
            st.messages
                .iter()
                .rev()
                .find(|m| m.get("publicationId").and_then(Value::as_str) == Some("pub-cross-1"))
                .cloned()
                .unwrap_or_else(|| json!({"id": "msg_cross_1", "seq": 1})),
        ),
        ("POST", "/api/channel/ch_err/member/m_ext_1/message")
        | ("POST", "/api/channel/ch_err/message") => (
            500,
            json!({"error": "Simulated server error", "code": "internal_error", "requestId": "req-stub-1"}),
        ),
        ("GET", "/api/channel/ch_stub_1/message") => {
            (200, json!({"messages": st.messages, "hasMore": false}))
        }
        ("GET", "/api/channel/ch_stub_1/member/m_ext_1/inbox") => {
            let pending: Vec<Value> = st
                .inbox_items
                .iter()
                .filter(|item| {
                    let did = item["deliveryId"].as_str().unwrap_or("");
                    !st.acked_ids.iter().any(|a| a == did)
                })
                .cloned()
                .collect();
            (
                200,
                json!({
                    "channelId": "ch_stub_1",
                    "memberId": "m_ext_1",
                    "eventId": st.event_id,
                    "items": pending,
                }),
            )
        }
        ("POST", "/api/channel/ch_stub_1/member/m_ext_1/inbox/ack") => {
            let mut newly_acked = Vec::new();
            if let Some(ids) = parsed_body.get("deliveryIds").and_then(Value::as_array) {
                for id in ids.iter().filter_map(Value::as_str) {
                    if !st.acked_ids.iter().any(|existing| existing == id) {
                        st.acked_ids.push(id.to_string());
                        newly_acked.push(id.to_string());
                    }
                }
            }
            st.event_id += 1;
            (
                200,
                json!({
                    "channelId": "ch_stub_1",
                    "memberId": "m_ext_1",
                    "ackedCount": newly_acked.len(),
                    "deliveryIds": newly_acked,
                    "eventId": st.event_id,
                }),
            )
        }
        ("POST", p) if p.starts_with("/api/session/") && p.ends_with("/close") => {
            let sid = p
                .trim_start_matches("/api/session/")
                .trim_end_matches("/close");
            match st.session_close_mode.as_str() {
                "closed" => (200, json!({"sessionId": sid, "status": "closed"})),
                "not_found" => (200, json!({"sessionId": sid, "status": "not_found"})),
                _ => (
                    200,
                    json!({"sessionId": sid, "status": "corrupted_receipt"}),
                ),
            }
        }
        _ => (
            404,
            json!({
                "error": format!("No stub route for {method} {path}"),
                "code": "not_found",
                "requestId": "req-stub-1"
            }),
        ),
    }
}

fn clean_cli_cmd() -> Command {
    let mut cmd = Command::new(CLI_BIN);
    for key in [
        "CONFLUA_URL",
        "CONFLUA_CHANNEL_ID",
        "CONFLUA_SESSION_ID",
        "CONFLUA_HTTP_TIMEOUT",
        "CONFLUA_DATABASE__URL",
        "CONFLUA_PROFILE",
        "CODEX_THREAD_ID",
        "ANTIGRAVITY_CONVERSATION_ID",
    ] {
        cmd.env_remove(key);
    }
    cmd
}

#[test]
fn cli_version_and_top_level_help_contract() {
    for flag in ["--version", "-V"] {
        let out = clean_cli_cmd().arg(flag).output().unwrap();
        assert_eq!(out.status.code(), Some(0));
        assert!(out.stderr.is_empty());
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert_eq!(stdout.trim(), cli_version_line());
        assert!(stdout.contains(VERSION));
    }

    let help = clean_cli_cmd().arg("--help").output().unwrap();
    assert_eq!(help.status.code(), Some(0));
    let help_text = String::from_utf8_lossy(&help.stdout);

    let expected_commands = [
        "mcp",
        "session",
        "preferences",
        "codex",
        "agy",
        "worktree",
        "migrate",
        "room",
        "channel",
        "member",
        "message",
        "task",
        "queue",
        "delivery",
        "image",
        "inbox",
    ];
    for cmd_name in expected_commands {
        assert!(
            help_text
                .lines()
                .any(|line| line.trim_start().starts_with(cmd_name)),
            "expected top-level command '{cmd_name}' in --help:\n{help_text}"
        );
    }
    assert!(
        !help_text
            .lines()
            .any(|line| line.trim_start().starts_with("hook")),
        "hidden internal 'hook' command must not appear in --help"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cli_crud_output_flag_positions_exit_codes_session_close_and_env_isolation() {
    let stub = StubServer::start().await;
    let base_url = stub.base_url();

    // 1. -o json before and after subcommand produce identical JSON envelopes.
    let before = clean_cli_cmd()
        .args(["--base-url", &base_url, "-o", "json", "room", "list"])
        .output()
        .unwrap();
    let after = clean_cli_cmd()
        .args(["--base-url", &base_url, "room", "list", "-o", "json"])
        .output()
        .unwrap();
    assert_eq!(before.status.code(), Some(0));
    assert_eq!(after.status.code(), Some(0));
    let j_before: Value = serde_json::from_slice(&before.stdout).unwrap();
    let j_after: Value = serde_json::from_slice(&after.stdout).unwrap();
    assert_eq!(j_before, j_after);
    assert_eq!(j_before["requestId"], "req-stub-1");

    // 2. Exit code 2: invalid local arguments (bad base URL, missing channel-id).
    let bad_url = clean_cli_cmd()
        .args(["--base-url", "not-a-url", "-o", "json", "room", "list"])
        .output()
        .unwrap();
    assert_eq!(bad_url.status.code(), Some(2));
    assert!(bad_url.stdout.is_empty());
    let err2: Value = serde_json::from_slice(&bad_url.stderr).unwrap();
    assert!(err2["error"]["code"].is_string());

    let missing_ch = clean_cli_cmd()
        .args(["--base-url", &base_url, "-o", "json", "message", "list"])
        .output()
        .unwrap();
    assert_eq!(missing_ch.status.code(), Some(2));

    // 3. Exit code 3: 4xx API rejection (404 room_not_found).
    let not_found = clean_cli_cmd()
        .args([
            "--base-url",
            &base_url,
            "-o",
            "json",
            "room",
            "delete",
            "missing",
        ])
        .output()
        .unwrap();
    assert_eq!(not_found.status.code(), Some(3));
    assert!(not_found.stdout.is_empty());
    let err3: Value = serde_json::from_slice(&not_found.stderr).unwrap();
    assert_eq!(err3["error"]["code"], "room_not_found");

    // 4. Exit code 4: 5xx API failure.
    let server_err = clean_cli_cmd()
        .env("CONFLUA_SESSION_ID", "0194f1c1-1111-7000-8000-0000000000aa")
        .args([
            "--base-url",
            &base_url,
            "--channel-id",
            "ch_err",
            "-o",
            "json",
            "message",
            "publish",
            "--content",
            "hello",
            "--publication-id",
            "pub-err-1",
            "--mention",
            "m_ext_1",
            "--as-member",
            "m_ext_1",
        ])
        .output()
        .unwrap();
    assert_eq!(server_err.status.code(), Some(4));
    let err4: Value = serde_json::from_slice(&server_err.stderr).unwrap();
    assert_eq!(err4["error"]["code"], "internal_error");

    // 5. Exit code 5: unreachable port transport failure.
    let unused_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dead_port = unused_listener.local_addr().unwrap().port();
    drop(unused_listener);
    let transport_err = clean_cli_cmd()
        .args([
            "--base-url",
            &format!("http://127.0.0.1:{dead_port}"),
            "--timeout",
            "1",
            "-o",
            "json",
            "room",
            "list",
        ])
        .output()
        .unwrap();
    assert_eq!(transport_err.status.code(), Some(5));
    let err5: Value = serde_json::from_slice(&transport_err.stderr).unwrap();
    assert!(err5["error"]["code"].is_string());

    // 6. session close receipts: closed (exit 0), not_found (exit 0), invalid receipt (exit 4 unknown).
    let sid = "0194f1c1-1111-7000-8000-000000000099";
    for mode in ["closed", "not_found"] {
        stub.state.lock().unwrap().session_close_mode = mode.to_string();
        let out = clean_cli_cmd()
            .args([
                "--base-url",
                &base_url,
                "-o",
                "json",
                "session",
                "close",
                sid,
            ])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0));
        let json_out: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(json_out["data"]["sessionId"], sid);
        assert_eq!(json_out["data"]["status"], mode);

        let txt = clean_cli_cmd()
            .args(["--base-url", &base_url, "session", "close", sid])
            .output()
            .unwrap();
        assert_eq!(txt.status.code(), Some(0));
        assert!(!String::from_utf8_lossy(&txt.stdout).trim().is_empty());
    }

    stub.state.lock().unwrap().session_close_mode = "invalid".to_string();
    let bad_close = clean_cli_cmd()
        .args([
            "--base-url",
            &base_url,
            "-o",
            "json",
            "session",
            "close",
            sid,
        ])
        .output()
        .unwrap();
    assert_eq!(bad_close.status.code(), Some(4));
    let bad_close_err: Value = serde_json::from_slice(&bad_close.stderr).unwrap();
    assert_eq!(bad_close_err["error"]["code"], "invalid_response");
    assert_eq!(bad_close_err["error"]["outcome"], "unknown");
    assert_eq!(bad_close_err["error"]["recovery"], "query_session");

    // 7. CONFLUA_SESSION_ID & CONFLUA_HTTP_TIMEOUT do not collide with subcommand --session-id / --timeout.
    let caller_sid = "0194f1c1-1111-7000-8000-000000000001";
    let target_sid = "0194f1c1-2222-7000-8000-000000000002";
    let add_out = clean_cli_cmd()
        .env("CONFLUA_SESSION_ID", caller_sid)
        .env("CONFLUA_HTTP_TIMEOUT", "10")
        .args([
            "--base-url",
            &base_url,
            "-o",
            "json",
            "member",
            "add",
            "--channel-id",
            "ch_stub_1",
            "--name",
            "ExtPeer",
            "--session-id",
            target_sid,
            "--hosting-mode",
            "external",
        ])
        .output()
        .unwrap();
    assert_eq!(
        add_out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&add_out.stderr)
    );
    let recorded_add = stub
        .state
        .lock()
        .unwrap()
        .requests
        .iter()
        .rfind(|r| r.method == "POST" && r.path == "/api/channel/ch_stub_1/member/add")
        .cloned()
        .expect("recorded POST member");
    assert_eq!(
        recorded_add
            .headers
            .get("x-conflua-session-id")
            .map(String::as_str),
        Some(caller_sid)
    );
    let add_body: Value = serde_json::from_str(&recorded_add.body).unwrap();
    assert_eq!(add_body["session"]["id"], target_sid);
    assert_eq!(add_body["hostingMode"], "external");
}

#[test]
fn cli_offline_worktree_create_and_help() {
    let help = clean_cli_cmd()
        .args(["worktree", "--help"])
        .output()
        .unwrap();
    assert_eq!(help.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&help.stdout).contains("create"));

    let root = tempdir().unwrap();
    let repo = root.path().join("demo-repo");
    std::fs::create_dir_all(&repo).unwrap();

    let run_git = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(&repo)
            .args(args)
            .output()
            .expect("git must be available");
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run_git(&["init", "-b", "main"]);
    run_git(&["config", "user.name", "Test"]);
    run_git(&["config", "user.email", "test@example.com"]);
    std::fs::write(repo.join("README.md"), "# demo\n").unwrap();
    run_git(&["add", "README.md"]);
    run_git(&["commit", "-m", "init"]);

    let out = clean_cli_cmd()
        .args([
            "-o",
            "json",
            "worktree",
            "create",
            "feature-box",
            "--repo",
            repo.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json_out: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json_out["data"]["branch"], "conflua/feature-box");
    let wt_path = root.path().join("demo-repo-feature-box");
    assert!(wt_path.is_dir(), "expected sibling worktree at {wt_path:?}");

    let _ = Command::new("git")
        .current_dir(&repo)
        .args(["worktree", "remove", "--force", wt_path.to_str().unwrap()])
        .output();
}

#[tokio::test]
async fn cli_migrate_sqlite_creates_schema_is_idempotent_and_rejects_invalid_dsn() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("migrated.db");
    let db_posix = db_path.to_string_lossy().replace('\\', "/");
    let db_url = format!("sqlite+pysqlite:///{db_posix}");

    // First run creates schema.
    let first = clean_cli_cmd()
        .env("HOME", dir.path())
        .env("USERPROFILE", dir.path())
        .env("CONFLUA_DATABASE__URL", &db_url)
        .args(["migrate", "-o", "json"])
        .output()
        .unwrap();
    assert_eq!(
        first.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&first.stderr)
    );
    let first_json: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(first_json["data"]["backend"], "sqlite");
    assert_eq!(first_json["data"]["status"], "migrated");

    // Verify the migrated schema (through 0008 reasoning_effort) is live directly via conflua-storage.
    let pool = open_sqlite_pool(Some(&db_path), 5000, 2).await.unwrap();
    let storage = Storage::new(DbPool::Sqlite(pool));
    assert!(storage.list_rooms().await.unwrap().is_empty());
    storage
        .insert_room(&Room {
            id: "r_mig".into(),
            name: "Mig".into(),
            workspace_path: "/tmp/ws".into(),
            raw_workspace_path: "/tmp/ws".into(),
            description: String::new(),
            created_at: None,
            archived_at: None,
            repository_key: None,
            room_kind: conflua_domain::models::RoomKind::Project,
        })
        .await
        .unwrap();
    storage
        .upsert_session(
            "r_mig",
            &Session {
                id: "sess-migrate-check".into(),
                name: "MigrateCheck".into(),
                provider: "codex".into(),
                runtime: "codex".into(),
                model: Some("gpt-5.4".into()),
                reasoning_effort: Some("high".into()),
                presence: Presence::Available,
                observed_at: None,
                can_rename: true,
            },
        )
        .await
        .unwrap();
    let sessions = storage.list_sessions("r_mig").await.unwrap();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].reasoning_effort.as_deref(), Some("high"));
    storage.pool().close().await;

    // Second run with -o json before subcommand is idempotent.
    let second = clean_cli_cmd()
        .env("HOME", dir.path())
        .env("USERPROFILE", dir.path())
        .env("CONFLUA_DATABASE__URL", &db_url)
        .args(["-o", "json", "migrate"])
        .output()
        .unwrap();
    assert_eq!(second.status.code(), Some(0));
    let second_json: Value = serde_json::from_slice(&second.stdout).unwrap();
    assert_eq!(second_json["data"]["backend"], "sqlite");

    // Invalid DSN exits with config error code 2, empty stdout, structured JSON stderr.
    let invalid = clean_cli_cmd()
        .env("HOME", dir.path())
        .env("USERPROFILE", dir.path())
        .env("CONFLUA_DATABASE__URL", "mysql://127.0.0.1/conflua")
        .args(["migrate", "-o", "json"])
        .output()
        .unwrap();
    assert_eq!(invalid.status.code(), Some(2));
    assert!(invalid.stdout.is_empty());
    let err_json: Value = serde_json::from_slice(&invalid.stderr).unwrap();
    assert!(err_json["error"]["code"].is_string());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_stdio_handshake_stdout_purity_errors_and_end_to_end_tools() {
    let stub = StubServer::start().await;
    stub.state.lock().unwrap().inbox_items.push(json!({
        "deliveryId": "del_mcp_1",
        "messageId": "msg_mcp_1",
        "seq": 1,
        "content": "ping via mcp",
    }));

    let mut child = clean_cli_cmd()
        .env("CONFLUA_URL", stub.base_url())
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);

    let mut rpc = |payload: Value, expect_reply: bool| -> Option<Value> {
        writeln!(stdin, "{}", serde_json::to_string(&payload).unwrap()).unwrap();
        stdin.flush().unwrap();
        if !expect_reply {
            return None;
        }
        let mut line = String::new();
        let n = reader.read_line(&mut line).unwrap();
        assert!(n > 0, "unexpected EOF reading MCP stdout");
        let parsed: Value = serde_json::from_str(line.trim()).unwrap_or_else(|e| {
            panic!("MCP stdout emitted non-JSON line ({e}): {line:?}");
        });
        Some(parsed)
    };

    // 1. Handshake + notifications/initialized + tools/list stdout purity.
    let init = rpc(
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": {"name": "test-client", "version": "1.0"}
            }
        }),
        true,
    )
    .unwrap();
    assert_eq!(init["jsonrpc"], "2.0");
    assert_eq!(init["id"], 1);
    assert_eq!(init["result"]["serverInfo"]["name"], "conflua");
    assert_eq!(init["result"]["serverInfo"]["version"], VERSION);

    rpc(
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        false,
    );

    let tools_resp = rpc(
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}),
        true,
    )
    .unwrap();
    let tools = tools_resp["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 57);
    for tool in tools {
        assert!(tool["name"].is_string());
        assert!(tool["description"].is_string());
        assert!(tool["inputSchema"].is_object());
        assert!(tool["annotations"].is_object());
    }

    // 2. Missing session -> isError=true with session_required.
    let no_session = rpc(
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "message_publish",
                "arguments": {
                    "channel_id": "ch_stub_1",
                    "publication_id": "pub-missing-sess",
                    "content": "hi"
                }
            }
        }),
        true,
    )
    .unwrap();
    assert_eq!(no_session["result"]["isError"], true);
    let no_sess_body: Value =
        serde_json::from_str(no_session["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(no_sess_body["error"]["code"], "session_required");

    // 3. Local tool codex_queue_list with nonexistent cwd -> codex_directory_invalid.
    let bad_codex = rpc(
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "codex_queue_list",
                "arguments": {
                    "session_id": "0194f1c1-1111-7000-8000-000000000011",
                    "cwd": "/definitely/does/not/exist/conflua-test-dir"
                }
            }
        }),
        true,
    )
    .unwrap();
    assert_eq!(bad_codex["result"]["isError"], true);
    let bad_codex_body: Value =
        serde_json::from_str(bad_codex["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(bad_codex_body["error"]["code"], "codex_directory_invalid");

    // 4. End-to-end tool loop with _meta.sessionId across rooms, channels, members, tasks, messages, inbox.
    let meta = json!({"sessionId": "0194f1c1-1111-7000-8000-0000000000aa"});
    let calls = [
        (10, "preferences_get", json!({})),
        (
            11,
            "room_create",
            json!({"name": "R1", "workspace_path": "/tmp/ws"}),
        ),
        (12, "room_list", json!({})),
        (
            13,
            "channel_create",
            json!({"room_id": "r_stub_1", "name": "General"}),
        ),
        (14, "channel_get", json!({"channel_id": "ch_stub_1"})),
        (15, "member_tree", json!({"channel_id": "ch_stub_1"})),
        (16, "member_catalog", json!({"channel_id": "ch_stub_1"})),
        (
            17,
            "task_create",
            json!({"channel_id": "ch_stub_1", "title": "Ship T7"}),
        ),
        (18, "task_list", json!({"channel_id": "ch_stub_1"})),
        (
            19,
            "task_update",
            json!({"channel_id": "ch_stub_1", "task_id": "t_stub_1", "status": "done"}),
        ),
        (
            20,
            "task_delete",
            json!({"channel_id": "ch_stub_1", "task_id": "t_stub_1"}),
        ),
        (
            21,
            "message_publish",
            json!({
                "channel_id": "ch_stub_1",
                "publication_id": "pub-mcp-1",
                "content": "hello from mcp",
                "mentioned_member_ids": ["m_ext_1"]
            }),
        ),
        (22, "message_list", json!({"channel_id": "ch_stub_1"})),
        (23, "inbox_pull", json!({"channel_id": "ch_stub_1"})),
        (
            24,
            "inbox_ack",
            json!({"channel_id": "ch_stub_1", "delivery_ids": ["del_mcp_1"]}),
        ),
    ];

    for (id, name, args) in calls {
        let resp = rpc(
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/call",
                "params": {
                    "_meta": meta,
                    "name": name,
                    "arguments": args,
                }
            }),
            true,
        )
        .unwrap();
        assert_eq!(
            resp["result"]["isError"], false,
            "tool {name} unexpectedly returned error: {resp}"
        );
    }

    drop(stdin);
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cli_external_inbox_pull_ack_wait_live_ws_watch_tasks_and_timeout() {
    let stub = StubServer::start().await;
    let base_url = stub.base_url();
    let sid = "0194f1c1-1111-7000-8000-0000000000ee";

    // Seed one pre-existing pending item.
    stub.state.lock().unwrap().inbox_items.push(json!({
        "deliveryId": "del_1",
        "messageId": "msg_1",
        "seq": 1,
        "content": "pre-existing work",
    }));

    // 1. inbox pull returns the pending item.
    let pull = clean_cli_cmd()
        .env("CONFLUA_SESSION_ID", sid)
        .args([
            "--base-url",
            &base_url,
            "--channel-id",
            "ch_stub_1",
            "-o",
            "json",
            "inbox",
            "pull",
        ])
        .output()
        .unwrap();
    assert_eq!(pull.status.code(), Some(0));
    let pull_json: Value = serde_json::from_slice(&pull.stdout).unwrap();
    assert_eq!(pull_json["data"]["items"].as_array().unwrap().len(), 1);
    assert_eq!(pull_json["data"]["items"][0]["deliveryId"], "del_1");

    // 2. inbox wait --auto-ack immediately hits Phase 1 snapshot and acks del_1.
    let wait_phase1 = clean_cli_cmd()
        .env("CONFLUA_SESSION_ID", sid)
        .env("CONFLUA_HTTP_TIMEOUT", "15")
        .args([
            "--base-url",
            &base_url,
            "--channel-id",
            "ch_stub_1",
            "-o",
            "json",
            "inbox",
            "wait",
            "--timeout",
            "5",
            "--auto-ack",
        ])
        .output()
        .unwrap();
    assert_eq!(wait_phase1.status.code(), Some(0));
    let wp1_json: Value = serde_json::from_slice(&wait_phase1.stdout).unwrap();
    assert_eq!(wp1_json["data"]["reason"], "inbox");
    assert_eq!(wp1_json["data"]["items"][0]["deliveryId"], "del_1");
    assert!(stub
        .state
        .lock()
        .unwrap()
        .acked_ids
        .contains(&"del_1".to_string()));

    // 3. inbox ack is idempotent on already-acked delivery.
    let reack = clean_cli_cmd()
        .env("CONFLUA_SESSION_ID", sid)
        .args([
            "--base-url",
            &base_url,
            "--channel-id",
            "ch_stub_1",
            "-o",
            "json",
            "inbox",
            "ack",
            "--delivery-id",
            "del_1",
        ])
        .output()
        .unwrap();
    assert_eq!(reack.status.code(), Some(0));
    let reack_json: Value = serde_json::from_slice(&reack.stdout).unwrap();
    assert_eq!(reack_json["data"]["ackedCount"], 0);

    // 4. inbox wait on empty inbox times out cleanly with reason=timeout and exit 0.
    let timeout_out = tokio::task::spawn_blocking({
        let base_url = base_url.clone();
        move || {
            clean_cli_cmd()
                .env("CONFLUA_SESSION_ID", sid)
                .args([
                    "--base-url",
                    &base_url,
                    "--channel-id",
                    "ch_stub_1",
                    "-o",
                    "json",
                    "inbox",
                    "wait",
                    "--timeout",
                    "0.5",
                ])
                .output()
                .unwrap()
        }
    })
    .await
    .unwrap();
    assert_eq!(timeout_out.status.code(), Some(0));
    let to_json: Value = serde_json::from_slice(&timeout_out.stdout).unwrap();
    assert_eq!(to_json["data"]["reason"], "timeout");
    assert_eq!(to_json["data"]["items"].as_array().unwrap().len(), 0);

    // 5. Phase 2 live WS delivery wakeup: waits until WS connects, then pushes del_2 + WS frame.
    let ws_ready = stub.ws_connected.notified();
    let wait_live_task = tokio::task::spawn_blocking({
        let base_url = base_url.clone();
        move || {
            clean_cli_cmd()
                .env("CONFLUA_SESSION_ID", sid)
                .args([
                    "--base-url",
                    &base_url,
                    "--channel-id",
                    "ch_stub_1",
                    "-o",
                    "json",
                    "inbox",
                    "wait",
                    "--timeout",
                    "5",
                    "--auto-ack",
                ])
                .output()
                .unwrap()
        }
    });
    tokio::time::timeout(Duration::from_secs(3), ws_ready)
        .await
        .expect("CLI inbox wait should open WS");
    {
        let mut st = stub.state.lock().unwrap();
        st.event_id += 1;
        let ev_id = st.event_id;
        st.inbox_items.push(json!({
            "deliveryId": "del_2",
            "messageId": "msg_2",
            "seq": 2,
            "content": "live wakeup",
        }));
        let _ = stub.ws_tx.send(json!({
            "events": [{"id": ev_id, "kind": "delivery"}],
            "nextEventId": ev_id,
            "hasMore": false,
            "resyncRequired": false,
        }));
    }
    let live_out = wait_live_task.await.unwrap();
    assert_eq!(live_out.status.code(), Some(0));
    let live_json: Value = serde_json::from_slice(&live_out.stdout).unwrap();
    assert_eq!(live_json["data"]["reason"], "inbox");
    assert_eq!(live_json["data"]["items"][0]["deliveryId"], "del_2");
    assert!(stub
        .state
        .lock()
        .unwrap()
        .acked_ids
        .contains(&"del_2".to_string()));

    // 6. Phase 2 --watch-tasks --task-id wakes up when watched task transitions to done.
    stub.state.lock().unwrap().tasks = vec![json!({
        "id": "t_watch_1",
        "seq": 1,
        "title": "Build",
        "status": "in_progress",
    })];
    let ws_ready_task = stub.ws_connected.notified();
    let watch_task = tokio::task::spawn_blocking({
        let base_url = base_url.clone();
        move || {
            clean_cli_cmd()
                .env("CONFLUA_SESSION_ID", sid)
                .args([
                    "--base-url",
                    &base_url,
                    "--channel-id",
                    "ch_stub_1",
                    "-o",
                    "json",
                    "inbox",
                    "wait",
                    "--timeout",
                    "5",
                    "--watch-tasks",
                    "--task-id",
                    "t_watch_1",
                ])
                .output()
                .unwrap()
        }
    });
    tokio::time::timeout(Duration::from_secs(3), ws_ready_task)
        .await
        .expect("CLI inbox wait --watch-tasks should open WS");
    {
        let mut st = stub.state.lock().unwrap();
        st.event_id += 1;
        let ev_id = st.event_id;
        st.tasks[0]["status"] = json!("done");
        let _ = stub.ws_tx.send(json!({
            "events": [{"id": ev_id, "kind": "task"}],
            "nextEventId": ev_id,
            "hasMore": false,
            "resyncRequired": false,
        }));
    }
    let watch_out = watch_task.await.unwrap();
    assert_eq!(watch_out.status.code(), Some(0));
    let watch_json: Value = serde_json::from_slice(&watch_out.stdout).unwrap();
    assert_eq!(watch_json["data"]["reason"], "task");
    assert_eq!(watch_json["data"]["tasks"][0]["id"], "t_watch_1");
    assert_eq!(watch_json["data"]["tasks"][0]["status"], "done");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cross_channel_cli_and_mcp_publish_and_publication_skip_target_member_lookup() {
    let stub = StubServer::start().await;
    let base_url = stub.base_url();
    let sid = "0194f1c1-1111-7000-8000-0000000000cc";

    // 1. CLI cross-channel message publish + publication lookup with --source-channel-id.
    let pub_out = clean_cli_cmd()
        .env("CONFLUA_SESSION_ID", sid)
        .args([
            "--base-url",
            &base_url,
            "--channel-id",
            "ch_cross",
            "-o",
            "json",
            "message",
            "publish",
            "--publication-id",
            "pub-cross-1",
            "--content",
            "cross hello",
            "--mention",
            "m_target_1",
            "--source-channel-id",
            "ch_origin",
        ])
        .output()
        .unwrap();
    assert_eq!(
        pub_out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&pub_out.stderr)
    );
    let pub_json: Value = serde_json::from_slice(&pub_out.stdout).unwrap();
    assert_eq!(pub_json["data"]["senderChannelId"], "ch_origin");

    let get_out = clean_cli_cmd()
        .env("CONFLUA_SESSION_ID", sid)
        .args([
            "--base-url",
            &base_url,
            "--channel-id",
            "ch_cross",
            "-o",
            "json",
            "message",
            "publication",
            "pub-cross-1",
            "--source-channel-id",
            "ch_origin",
        ])
        .output()
        .unwrap();
    assert_eq!(
        get_out.status.code(),
        Some(0),
        "stderr={}",
        String::from_utf8_lossy(&get_out.stderr)
    );
    let get_json: Value = serde_json::from_slice(&get_out.stdout).unwrap();
    assert_eq!(get_json["data"]["id"], "msg_cross_1");

    // 2. Verify NO preflight /session/.../member request was sent to ch_cross, and headers/params match.
    {
        let st = stub.state.lock().unwrap();
        assert!(
            !st.requests
                .iter()
                .any(|r| r.path.contains("/channel/ch_cross/session/")),
            "cross-channel publish/publication must not preflight target get_session_member"
        );
        let post_req = st
            .requests
            .iter()
            .find(|r| r.method == "POST" && r.path == "/api/channel/ch_cross/message")
            .expect("expected direct POST /api/channel/ch_cross/message");
        assert_eq!(
            post_req
                .headers
                .get("x-conflua-session-id")
                .map(String::as_str),
            Some(sid)
        );
        let post_body: Value = serde_json::from_str(&post_req.body).unwrap();
        assert_eq!(post_body["sourceChannelId"], "ch_origin");
        let get_req = st
            .requests
            .iter()
            .find(|r| {
                r.method == "GET"
                    && r.path
                        .starts_with("/api/channel/ch_cross/publication/pub-cross-1")
            })
            .expect("expected direct GET publication");
        assert_eq!(
            get_req.path,
            "/api/channel/ch_cross/publication/pub-cross-1?sourceChannelId=ch_origin"
        );
        assert_eq!(
            get_req
                .headers
                .get("x-conflua-session-id")
                .map(String::as_str),
            Some(sid)
        );
    }

    // 3. MCP initialize instructions & tools/list expose source_channel_id and user-notice guidance.
    let mut child = clean_cli_cmd()
        .args(["mcp", "--base-url", &base_url])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut rpc = |payload: Value, expect_reply: bool| -> Option<Value> {
        writeln!(stdin, "{}", serde_json::to_string(&payload).unwrap()).unwrap();
        stdin.flush().unwrap();
        if !expect_reply {
            return None;
        }
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        Some(serde_json::from_str(&line).unwrap())
    };
    let init = rpc(
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {"protocolVersion": "2024-11-05", "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}}
        }),
        true,
    )
    .unwrap();
    let instructions = init["result"]["instructions"].as_str().unwrap();
    assert!(instructions.contains("senderChannelId"));
    assert!(instructions.contains("source_channel_id"));
    assert!(instructions.contains("@用户"));
    rpc(
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        false,
    );

    let tools_resp = rpc(
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}),
        true,
    )
    .unwrap();
    let tools = tools_resp["result"]["tools"].as_array().unwrap();
    for tool_name in ["message_publish", "message_publication_get"] {
        let tool = tools.iter().find(|t| t["name"] == tool_name).unwrap();
        assert!(tool["inputSchema"]["properties"]["source_channel_id"].is_object());
    }

    let pub_resp = rpc(
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "_meta": {"sessionId": sid},
                "name": "message_publish",
                "arguments": {
                    "channel_id": "ch_cross",
                    "publication_id": "pub-cross-1",
                    "content": "mcp cross",
                    "mentioned_member_ids": ["m_target_1"],
                    "source_channel_id": "ch_origin"
                }
            }
        }),
        true,
    )
    .unwrap();
    assert_eq!(pub_resp["result"]["isError"], false);

    let get_resp = rpc(
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "_meta": {"sessionId": sid},
                "name": "message_publication_get",
                "arguments": {
                    "channel_id": "ch_cross",
                    "publication_id": "pub-cross-1",
                    "source_channel_id": "ch_origin"
                }
            }
        }),
        true,
    )
    .unwrap();
    assert_eq!(get_resp["result"]["isError"], false);

    drop(stdin);
    let _ = child.wait();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_and_cli_direct_room_guards_and_cross_project_tasks() {
    use tokio::io::{AsyncBufReadExt, BufReader};

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");
    let seen_sessions = Arc::new(Mutex::new(Vec::<(String, String, Option<String>)>::new()));
    let seen_clone = Arc::clone(&seen_sessions);

    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let seen = Arc::clone(&seen_clone);
            tokio::spawn(async move {
                let mut reader = BufReader::new(&mut stream);
                let mut req_line = String::new();
                if reader.read_line(&mut req_line).await.unwrap_or(0) == 0 {
                    return;
                }
                let mut parts = req_line.split_whitespace();
                let method = parts.next().unwrap_or("").to_string();
                let raw_target = parts.next().unwrap_or("").to_string();
                let path_only = raw_target
                    .split('?')
                    .next()
                    .unwrap_or(&raw_target)
                    .to_string();

                let mut content_len = 0usize;
                let mut session_id = None;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                        break;
                    }
                    let trimmed = line.trim_end_matches(['\r', '\n']);
                    if trimmed.is_empty() {
                        break;
                    }
                    if let Some((k, v)) = trimmed.split_once(':') {
                        if k.eq_ignore_ascii_case("content-length") {
                            content_len = v.trim().parse().unwrap_or(0);
                        } else if k.eq_ignore_ascii_case("x-conflua-session-id") {
                            session_id = Some(v.trim().to_string());
                        }
                    }
                }
                let mut body_buf = vec![0u8; content_len];
                if content_len > 0 {
                    let _ = tokio::io::AsyncReadExt::read_exact(&mut reader, &mut body_buf).await;
                }
                let body: Value = serde_json::from_slice(&body_buf).unwrap_or_else(|_| json!({}));
                seen.lock()
                    .unwrap()
                    .push((method.clone(), path_only.clone(), session_id.clone()));

                let (status, payload) = match (method.as_str(), path_only.as_str()) {
                    ("GET", "/api/room") => (
                        200,
                        json!([{
                            "id": "r_direct",
                            "name": "Chats",
                            "workspacePath": "/home/u/.conflua/chats",
                            "rawWorkspacePath": "/home/u/.conflua/chats",
                            "description": "",
                            "repositoryKey": null,
                            "roomKind": "direct",
                        }]),
                    ),
                    ("DELETE", "/api/room/r_direct") => (
                        409,
                        json!({
                            "code": "system_room_protected",
                            "error": "内置默认对话项目不可删除",
                            "requestId": "req-guard-del"
                        }),
                    ),
                    ("PATCH", "/api/room/r_direct") => (
                        409,
                        json!({
                            "code": "system_room_protected",
                            "error": "内置默认对话项目的工作目录不可修改",
                            "requestId": "req-guard-upd"
                        }),
                    ),
                    ("POST", "/api/room/r_direct/channel/issue-id") => {
                        (200, json!({"channelId": "ch_wt_denied"}))
                    }
                    ("POST", "/api/room/r_direct/channel") => {
                        if body["useWorktree"].as_bool() == Some(true) {
                            (
                                409,
                                json!({
                                    "code": "worktree_not_supported",
                                    "error": "内置默认对话项目不支持创建 Git Worktree 频道",
                                    "requestId": "req-guard-wt"
                                }),
                            )
                        } else {
                            (201, json!({"id": "ch_plain", "roomId": "r_direct"}))
                        }
                    }
                    ("GET", "/api/channel/ch_other/task") => {
                        if session_id.as_deref() == Some("sess-unknown") {
                            (
                                404,
                                json!({
                                    "code": "session_not_found",
                                    "error": "未找到对应的会话",
                                    "requestId": "req-task-unknown"
                                }),
                            )
                        } else {
                            (
                                200,
                                json!({"tasks": [{"id": "t1", "seq": 1, "title": "Cross"}]}),
                            )
                        }
                    }
                    ("POST", "/api/channel/ch_other/task") => (
                        201,
                        json!({"id": "t2", "seq": 2, "title": body["title"], "createdByMemberId": "u_human"}),
                    ),
                    ("GET", "/api/channel/ch_other/task/t2") => {
                        (200, json!({"id": "t2", "seq": 2, "title": "Created Cross"}))
                    }
                    ("PATCH", "/api/channel/ch_other/task/t2") => (
                        200,
                        json!({"id": "t2", "seq": 2, "title": "Created Cross", "status": body["status"]}),
                    ),
                    ("DELETE", "/api/channel/ch_other/task/t2") => (204, json!({})),
                    ("POST", "/api/channel/ch_arch/task") => (
                        409,
                        json!({
                            "code": "channel_archived",
                            "error": "频道已归档，当前为只读",
                            "requestId": "req-task-arch"
                        }),
                    ),
                    _ => (
                        404,
                        json!({"code": "not_found", "error": "unhandled", "requestId": "req-404"}),
                    ),
                };

                let reason = match status {
                    200 => "OK",
                    201 => "Created",
                    204 => "No Content",
                    404 => "Not Found",
                    409 => "Conflict",
                    _ => "OK",
                };
                let body_out = if status == 204 {
                    Vec::new()
                } else {
                    serde_json::to_vec(&payload).unwrap()
                };
                let hdr = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nX-Request-Id: req-stub\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body_out.len()
                );
                let _ = stream.write_all(hdr.as_bytes()).await;
                if !body_out.is_empty() {
                    let _ = stream.write_all(&body_out).await;
                }
            });
        }
    });

    // CLI room list preserves roomKind="direct", and room delete surfaces system_room_protected
    let room_list = clean_cli_cmd()
        .env("CONFLUA_URL", &base_url)
        .args(["room", "list", "-o", "json"])
        .output()
        .unwrap();
    assert_eq!(room_list.status.code(), Some(0));
    let listed_json: Value = serde_json::from_slice(&room_list.stdout).unwrap();
    assert_eq!(listed_json["data"][0]["roomKind"], "direct");

    let room_del = clean_cli_cmd()
        .env("CONFLUA_URL", &base_url)
        .args(["room", "delete", "r_direct", "-o", "json"])
        .output()
        .unwrap();
    assert_eq!(room_del.status.code(), Some(3));
    let del_err: Value = serde_json::from_slice(&room_del.stderr).unwrap();
    assert_eq!(del_err["error"]["code"], "system_room_protected");
    assert_eq!(del_err["error"]["httpStatus"], 409);

    // MCP handshake + cross-project task CRUD + protected direct-room guards
    let mut child = clean_cli_cmd()
        .env("CONFLUA_URL", &base_url)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = std::io::BufReader::new(child.stdout.take().unwrap());

    let mut rpc = |msg: Value, expect_reply: bool| -> Option<Value> {
        let line = serde_json::to_string(&msg).unwrap();
        stdin.write_all(line.as_bytes()).unwrap();
        stdin.write_all(b"\n").unwrap();
        stdin.flush().unwrap();
        if !expect_reply {
            return None;
        }
        let mut out = String::new();
        std::io::BufRead::read_line(&mut stdout, &mut out).unwrap();
        Some(serde_json::from_str(&out).unwrap())
    };

    let init = rpc(
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {"protocolVersion": "2024-11-05", "capabilities": {}, "clientInfo": {"name": "t03", "version": "1"}}
        }),
        true,
    )
    .unwrap();
    let instructions = init["result"]["instructions"].as_str().unwrap();
    assert!(instructions.contains("task_list"));
    assert!(instructions.contains("cross-project"));
    assert!(instructions.contains("system_room_protected"));
    assert!(instructions.contains("worktree_not_supported"));
    rpc(
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        false,
    );

    let call = |rpc: &mut dyn FnMut(Value, bool) -> Option<Value>,
                id: i64,
                name: &str,
                sid: &str,
                args: Value| {
        rpc(
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/call",
                "params": {
                    "_meta": {"sessionId": sid},
                    "name": name,
                    "arguments": args
                }
            }),
            true,
        )
        .unwrap()
    };

    let parse_tool_json = |resp: &Value| -> Value {
        let txt = resp["result"]["content"][0]["text"].as_str().unwrap();
        serde_json::from_str(txt).unwrap()
    };

    // room_delete / room_update / channel_create(use_worktree=true) on direct room
    let r_del = call(
        &mut rpc,
        2,
        "room_delete",
        "sess-direct",
        json!({"room_id": "r_direct"}),
    );
    assert_eq!(r_del["result"]["isError"], true);
    assert_eq!(
        parse_tool_json(&r_del)["error"]["code"],
        "system_room_protected"
    );

    let r_upd = call(
        &mut rpc,
        3,
        "room_update",
        "sess-direct",
        json!({"room_id": "r_direct", "name": "X", "workspace_path": "/tmp/other"}),
    );
    assert_eq!(r_upd["result"]["isError"], true);
    assert_eq!(
        parse_tool_json(&r_upd)["error"]["code"],
        "system_room_protected"
    );

    let wt_ch = call(
        &mut rpc,
        4,
        "channel_create",
        "sess-direct",
        json!({"room_id": "r_direct", "name": "wt", "use_worktree": true}),
    );
    assert_eq!(wt_ch["result"]["isError"], true);
    assert_eq!(
        parse_tool_json(&wt_ch)["error"]["code"],
        "worktree_not_supported"
    );

    // Cross-project task CRUD succeeds without joining target channel
    let t_list = call(
        &mut rpc,
        5,
        "task_list",
        "sess-direct",
        json!({"channel_id": "ch_other"}),
    );
    assert_eq!(t_list["result"]["isError"], false);

    let t_create = call(
        &mut rpc,
        6,
        "task_create",
        "sess-direct",
        json!({"channel_id": "ch_other", "title": "Created Cross"}),
    );
    assert_eq!(t_create["result"]["isError"], false);
    assert_eq!(
        parse_tool_json(&t_create)["data"]["createdByMemberId"],
        "u_human"
    );

    let t_get = call(
        &mut rpc,
        7,
        "task_get",
        "sess-direct",
        json!({"channel_id": "ch_other", "task_id": "t2"}),
    );
    assert_eq!(t_get["result"]["isError"], false);

    let t_upd = call(
        &mut rpc,
        8,
        "task_update",
        "sess-direct",
        json!({"channel_id": "ch_other", "task_id": "t2", "status": "done"}),
    );
    assert_eq!(t_upd["result"]["isError"], false);
    assert_eq!(parse_tool_json(&t_upd)["data"]["status"], "done");

    let t_del = call(
        &mut rpc,
        9,
        "task_delete",
        "sess-direct",
        json!({"channel_id": "ch_other", "task_id": "t2"}),
    );
    assert_eq!(t_del["result"]["isError"], false);

    // Archived target channel and unknown session pass through exact error codes
    let t_arch = call(
        &mut rpc,
        10,
        "task_create",
        "sess-direct",
        json!({"channel_id": "ch_arch", "title": "Nope"}),
    );
    assert_eq!(t_arch["result"]["isError"], true);
    assert_eq!(
        parse_tool_json(&t_arch)["error"]["code"],
        "channel_archived"
    );

    let t_unk = call(
        &mut rpc,
        11,
        "task_list",
        "sess-unknown",
        json!({"channel_id": "ch_other"}),
    );
    assert_eq!(t_unk["result"]["isError"], true);
    assert_eq!(
        parse_tool_json(&t_unk)["error"]["code"],
        "session_not_found"
    );

    drop(stdin);
    let _ = child.wait();
    assert!(seen_sessions
        .lock()
        .unwrap()
        .iter()
        .any(|(m, p, s)| m == "POST"
            && p == "/api/channel/ch_other/task"
            && s.as_deref() == Some("sess-direct")));
}
