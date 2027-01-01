//! Native Claude Code stream-json adapter, session transcript store, and terminal normalizer.

pub mod driver;
pub mod errors;
pub mod protocol;
pub mod session;
pub mod sessions_store;
pub mod terminal;

pub use driver::ClaudeRuntimeAdapter;
pub use errors::ClaudeError;
pub use protocol::{resolve_claude_command, ClaudeStreamClient, Frame};
pub use session::{
    build_claude_cli_args, build_claude_cli_args_with_mode, permission_mode_flag,
    ClaudeInterruptResult, ClaudeMcpServerOption, ClaudeMcpToolOption, ClaudeModelCatalog,
    ClaudeModelOption, ClaudeRuntimeConfig, ManagedClaudeSession, CONFLUA_SYSTEM_PROMPT_APPEND,
    PLUGIN_MCP,
};
pub use sessions_store::{ClaudeSessionInfo, ClaudeSessionStore};
pub use terminal::ClaudeEventNormalizer;

#[cfg(test)]
mod tests {
    use std::fs;

    use serde_json::json;
    use tempfile::tempdir;

    use super::*;
    use crate::terminal::{
        ConfluaMcpCategory, TerminalActivityEvent, TerminalHub, TerminalTurnStatus,
    };

    #[test]
    fn sessions_store_reads_transcript_strips_internal_tags_and_ignores_bad_lines() {
        let dir = tempdir().unwrap();
        let project = dir.path().join("projects").join("demo");
        fs::create_dir_all(&project).unwrap();
        let sid = crate::agent_setup::types::new_uuid_v4().to_string();
        let transcript = project.join(format!("{sid}.jsonl"));
        let lines = [
            "not json {{{",
            &json!({
                "type": "custom-title",
                "sessionId": sid,
                "customTitle": "Stage 4 Session"
            })
            .to_string(),
            &json!({
                "type": "user",
                "sessionId": sid,
                "cwd": dir.path().to_string_lossy(),
                "message": {
                    "content": "<system-reminder>hidden</system-reminder>Implement Claude adapter"
                }
            })
            .to_string(),
            &json!({
                "type": "assistant",
                "sessionId": sid,
                "cwd": dir.path().to_string_lossy(),
                "message": { "model": "claude-sonnet-4-5" }
            })
            .to_string(),
        ];
        fs::write(&transcript, lines.join("\n") + "\n").unwrap();

        let store = ClaudeSessionStore::new(dir.path().join("projects"));
        assert!(store.path_for(&sid).is_some());
        let listed = store.list_sessions(Some(&dir.path().to_string_lossy()));
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, sid);
        assert_eq!(listed[0].name, "Stage 4 Session");
        assert_eq!(listed[0].model.as_deref(), Some("claude-sonnet-4-5"));
    }

    #[test]
    fn event_normalizer_handles_stream_tools_mcp_summary_and_result() {
        let hub = TerminalHub::default();
        let normalizer = ClaudeEventNormalizer::new(hub.clone());

        normalizer.handle_event(
            "s1",
            "prompt_submitted",
            &json!({ "prompt": [{ "type": "text", "text": "check status" }] }),
        );
        normalizer.handle_event(
            "s1",
            "stream_event",
            &json!({ "event": { "type": "content_block_start", "index": 0, "content_block": { "type": "thinking" } } }),
        );
        normalizer.handle_event(
            "s1",
            "stream_event",
            &json!({ "event": { "type": "content_block_delta", "index": 0, "delta": { "type": "thinking_delta", "thinking": "hmm" } } }),
        );
        normalizer.handle_event(
            "s1",
            "assistant",
            &json!({
                "message": {
                    "content": [
                        {
                            "type": "tool_use",
                            "id": "tu_1",
                            "name": "mcp__conflua__task_create",
                            "input": { "title": "ship it" }
                        },
                        {
                            "type": "text",
                            "text": "Created task"
                        }
                    ]
                }
            }),
        );
        normalizer.handle_event(
            "s1",
            "user",
            &json!({
                "message": {
                    "content": [
                        {
                            "type": "tool_result",
                            "tool_use_id": "tu_1",
                            "content": "{\"requestId\":\"req_abc\",\"data\":{\"seq\":7,\"title\":\"ship it\",\"status\":\"todo\"}}"
                        }
                    ]
                }
            }),
        );
        normalizer.handle_event(
            "s1",
            "result",
            &json!({ "terminal_reason": "end_turn", "duration_ms": 42 }),
        );

        let sub = hub.subscribe_events("s1").unwrap();
        assert!(sub
            .initial_events
            .iter()
            .any(|e| matches!(e, TerminalActivityEvent::TurnStarted { .. })));
        assert!(sub
            .initial_events
            .iter()
            .any(|e| matches!(e, TerminalActivityEvent::ReasoningCompleted { .. })));
        assert!(sub.initial_events.iter().any(|e| match e {
            TerminalActivityEvent::StepFinished {
                conflua_summary: Some(summary),
                ..
            } => summary.category == ConfluaMcpCategory::Task && summary.tool == "task_create",
            _ => false,
        }));
        assert!(sub.initial_events.iter().any(|e| matches!(
            e,
            TerminalActivityEvent::TurnFinished {
                status: TerminalTurnStatus::Completed,
                duration_ms: Some(42),
                ..
            }
        )));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn stub_claude_cli_roundtrip_tolerates_malformed_lines_and_unknown_fields() {
        use std::os::unix::fs::PermissionsExt;
        use std::sync::Arc;
        use std::time::Duration;

        let dir = tempdir().unwrap();
        let stub = dir.path().join("fake-claude");
        let script = r#"#!/usr/bin/env python3
import json, sys
for raw in sys.stdin:
    msg = json.loads(raw)
    if msg.get("type") == "control_request":
        rid = msg["request_id"]
        sub = msg["request"]["subtype"]
        if sub == "initialize":
            print("not-json-garbage-line", flush=True)
            print(json.dumps({
                "type": "control_response",
                "extraUnknownField": 123,
                "response": {
                    "subtype": "success",
                    "request_id": rid,
                    "response": {
                        "account": {"tokenSource": "oauth"},
                        "models": [{"value": "claude-sonnet-4-5", "displayName": "Sonnet"}],
                        "unknownFutureKey": True
                    }
                }
            }), flush=True)
        elif sub == "mcp_status":
            print(json.dumps({
                "type": "control_response",
                "response": {"subtype": "success", "request_id": rid, "response": {"mcpServers": []}}
            }), flush=True)
        elif sub == "interrupt":
            print(json.dumps({
                "type": "control_response",
                "response": {"subtype": "success", "request_id": rid, "response": {}}
            }), flush=True)
            print(json.dumps({"type": "result", "terminal_reason": "aborted_streaming"}), flush=True)
    elif msg.get("type") == "user":
        print(json.dumps({"type": "assistant", "message": {"content": [{"type": "text", "text": "hello from stub"}]}}), flush=True)
        print(json.dumps({"type": "result", "terminal_reason": "end_turn", "duration_ms": 5}), flush=True)
"#;
        fs::write(&stub, script).unwrap();
        fs::set_permissions(&stub, fs::Permissions::from_mode(0o755)).unwrap();

        let hub = TerminalHub::default();
        let normalizer = Arc::new(ClaudeEventNormalizer::new(hub.clone()));
        let norm_cb = Arc::clone(&normalizer);
        let config = ClaudeRuntimeConfig {
            command: vec![stub.to_string_lossy().to_string()],
            timeout: Duration::from_secs(5),
            ..Default::default()
        };
        let sid = crate::agent_setup::types::new_uuid_v4().to_string();
        let session = ManagedClaudeSession::start(
            sid.clone(),
            dir.path().to_string_lossy().to_string(),
            &config,
            "http://127.0.0.1:9081",
            false,
            "未命名会话".to_string(),
            None,
            None,
            None,
            None,
            Arc::new(|_| {}),
            Arc::new(move |s, ev, data| norm_cb.handle_event(s, ev, data)),
        )
        .await
        .expect("stub session must initialize cleanly");
        assert_eq!(session.models.len(), 1);

        let (_turn_id, done_rx) = session
            .submit(vec![json!({ "type": "text", "text": "ping" })])
            .await
            .expect("submit succeeds");
        let aborted = tokio::time::timeout(Duration::from_secs(5), done_rx)
            .await
            .unwrap()
            .unwrap();
        assert!(!aborted);

        let sub = hub.subscribe_events(&sid).unwrap();
        assert!(sub.initial_events.iter().any(|e| match e {
            TerminalActivityEvent::AssistantCompleted { text: Some(t), .. } => {
                t == "hello from stub"
            }
            _ => false,
        }));
        session.close();
    }
}
