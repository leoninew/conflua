//! In-memory ring-buffered terminal activity stream, ANSI normalization, and Conflua MCP summaries.

pub mod ansi;
pub mod conflua_mcp;
pub mod direct_bridge;
pub mod hub;
pub mod types;

pub use ansi::{
    bound_json_value, bound_utf8_text, build_unified_diff, normalize_crlf, render_event_to_ansi,
    render_events_to_ansi, sanitize_event, sanitize_text, AnsiEventStreamRenderer,
    MAX_COMPLETED_TEXT_BYTES, MAX_EVENT_PROMPT_BYTES, MAX_PLAN_ENTRIES, MAX_STEP_DIFF_BYTES,
    MAX_STEP_FILES, MAX_STEP_INPUT_BYTES, MAX_STEP_OUTPUT_BYTES,
};
pub use conflua_mcp::{summarize_conflua_mcp, KNOWN_CONFLUA_MCP_TOOLS};
pub use direct_bridge::{
    ApplyOutcome, DirectActiveTurnSnapshot, DirectStepKind, DirectStepStatus, DirectStepSummary,
    DirectStreamBridge, DirectStreamEvent, DirectStreamEventCallback, DirectTurnAggregator,
    DirectTurnCompletion, DirectTurnCompletionCallback, DirectTurnStart, DirectTurnStatus,
};
pub use hub::{
    MemberActivityProgress, SessionTerminalHub, SubscriptionReservation,
    TerminalCapacityExceededError, TerminalEventSubscription, TerminalHub, TerminalSubscribeError,
    TerminalSubscription, DEFAULT_MAX_SUBSCRIPTIONS, MAX_SESSIONS, MAX_SESSION_BYTES,
    SUBSCRIBER_QUEUE_SIZE,
};
pub use types::{
    ConfluaMcpCategory, ConfluaMcpFieldValue, ConfluaMcpSummary, TerminalActivityEvent,
    TerminalFileAction, TerminalFileChange, TerminalPlanEntry, TerminalPlanStatus,
    TerminalStepKind, TerminalStepStatus, TerminalStepStream, TerminalTurnStatus,
};

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn ansi_normalization_strips_controls_and_inserts_delta_newlines() {
        let cleaned = sanitize_text("\x1b[31mhello\x1b[0m\r\nworld\x07!");
        assert_eq!(cleaned, "hello\nworld!");
        assert_eq!(normalize_crlf("a\nb\r\nc"), "a\r\nb\r\nc");

        let (bounded, truncated) = bound_utf8_text("你好世界", 7);
        assert!(truncated);
        assert_eq!(bounded, "你好");

        let mut renderer = AnsiEventStreamRenderer::new();
        let d1 = renderer.render_event(&TerminalActivityEvent::AssistantDelta {
            seq: 1,
            ts: String::new(),
            turn_id: "t1".into(),
            item_id: "m1".into(),
            delta: "hi".into(),
        });
        assert_eq!(d1, b"hi");
        let done = renderer.render_event(&TerminalActivityEvent::TurnFinished {
            seq: 2,
            ts: String::new(),
            turn_id: "t1".into(),
            status: TerminalTurnStatus::Completed,
            error: None,
            duration_ms: Some(12),
        });
        assert!(done.starts_with(b"\r\n"));
        assert!(String::from_utf8_lossy(&done).contains("completed (12 ms)"));
    }

    #[test]
    fn conflua_mcp_summary_handles_prefixed_envelope_and_malformed_inputs() {
        let summary = summarize_conflua_mcp(
            Some("mcp__conflua__message_publish"),
            None,
            None,
            Some(&json!({"content": "hello room", "mentioned_member_ids": ["m1", "m2"]})),
            Some(&json!({
                "content": [{
                    "type": "text",
                    "text": "{\"requestId\":\"req_123\",\"data\":{\"seq\":42,\"recipientIds\":[\"m1\",\"m2\"]}}"
                }]
            })),
            None,
        )
        .expect("must detect conflua tool");
        assert_eq!(summary.tool, "message_publish");
        assert_eq!(summary.category, ConfluaMcpCategory::Message);
        assert_eq!(summary.action_key, "message_publish");
        assert_eq!(
            summary.fields.get("seq"),
            Some(&ConfluaMcpFieldValue::Int(42))
        );
        assert_eq!(
            summary.fields.get("recipientCount"),
            Some(&ConfluaMcpFieldValue::Int(2))
        );

        assert!(summarize_conflua_mcp(
            Some("bash"),
            Some("other"),
            Some("run tests"),
            None,
            Some(&json!("not json {")),
            None
        )
        .is_none());
    }

    #[test]
    fn unified_myers_diff_handles_large_file_sparse_edits_and_huge_fallback() {
        // Sparse 2-hunk edit on a 2,000-line file: Myers finds minimal diff cleanly without 2D DP.
        let mut old_lines: Vec<String> = (1..=2000).map(|i| format!("line-{i}")).collect();
        let mut new_lines = old_lines.clone();
        new_lines[100] = "line-101-edited".to_string();
        new_lines[1850] = "line-1851-edited".to_string();
        let old_text = old_lines.join("\n");
        let new_text = new_lines.join("\n");

        let (diff_opt, used) =
            build_unified_diff("big.rs", Some(&old_text), Some(&new_text), 16 * 1024);
        let diff = diff_opt.expect("must produce unified diff");
        assert_eq!(used, diff.len());
        assert!(diff.contains("--- a/big.rs\n+++ b/big.rs"));
        assert!(diff.contains("-line-101\n+line-101-edited"));
        assert!(diff.contains("-line-1851\n+line-1851-edited"));
        // Only the two local hunks are emitted, not all 2,000 lines.
        assert!(
            diff.len() < 1024,
            "expected compact sparse diff, got {} bytes",
            diff.len()
        );

        // Huge edit (> MAX_MYERS_D = 128 changed lines) degrades cleanly without panicking.
        old_lines.truncate(200);
        let totally_new: Vec<String> = (1..=200).map(|i| format!("brand-new-{i}")).collect();
        let (fallback_opt, _) = build_unified_diff(
            "rewrite.rs",
            Some(&old_lines.join("\n")),
            Some(&totally_new.join("\n")),
            4096,
        );
        let fallback = fallback_opt.expect("fallback diff must succeed");
        assert!(fallback.len() <= 4096);
        assert!(fallback.contains("--- a/rewrite.rs"));
    }

    #[tokio::test]
    async fn terminal_hub_ring_buffer_trims_evicts_and_broadcasts_without_leaks() {
        let hub = TerminalHub::new(200, 2, 16);

        for i in 0..10 {
            let stamped = hub
                .append_event(
                    "s1",
                    TerminalActivityEvent::AssistantDelta {
                        seq: 0,
                        ts: String::new(),
                        turn_id: "t1".into(),
                        item_id: "m1".into(),
                        delta: format!("chunk-{i}-padding-xxxxxxxxxxxx"),
                    },
                )
                .unwrap();
            assert_eq!(stamped.seq(), i + 1);
        }
        assert!(hub.buffer_byte_count("s1") <= 200);

        let mut sub1 = hub.subscribe_events("s1").unwrap();
        let mut sub2 = hub.subscribe("s1").unwrap();
        assert_eq!(hub.subscriber_count("s1"), 2);
        assert!(!sub1.initial_events.is_empty());
        assert!(!sub2.initial_bytes.is_empty());

        hub.append_event(
            "s1",
            TerminalActivityEvent::AssistantCompleted {
                seq: 0,
                ts: String::new(),
                turn_id: "t1".into(),
                item_id: "m1".into(),
                text: Some("done!".into()),
            },
        );
        let ev = sub1.recv().await.expect("sub1 receives live event");
        assert_eq!(ev.event_type(), "assistant_completed");
        let bytes = sub2.recv().await.expect("sub2 receives ANSI bytes");
        assert!(String::from_utf8_lossy(&bytes).contains("done!"));

        // Capacity limit: fill second session with subscriber, third must fail cleanly.
        let _sub_s2 = hub.subscribe_events("s2").unwrap();
        assert_eq!(
            hub.subscribe_events("s3").err(),
            Some(TerminalCapacityExceededError)
        );

        // Dropping subscriptions releases subscriber counts cleanly.
        drop(sub1);
        drop(sub2);
        assert_eq!(hub.subscriber_count("s1"), 0);
        // Now s3 can evict unsubscribed s1.
        assert!(hub.subscribe_events("s3").is_ok());

        hub.close_all();
        assert!(!hub.has_buffer("s2"));
    }
}
