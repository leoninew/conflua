use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::codex::rpc::{CodexCloseHandler, CodexNotificationHandler};
use crate::terminal::{
    bound_utf8_text, summarize_conflua_mcp, TerminalActivityEvent, TerminalFileAction,
    TerminalFileChange, TerminalHub, TerminalPlanEntry, TerminalPlanStatus, TerminalStepKind,
    TerminalStepStatus, TerminalStepStream, TerminalTurnStatus, MAX_PLAN_ENTRIES, MAX_SESSIONS,
    MAX_STEP_FILES,
};

pub const MAX_ITEM_OUTPUT_BYTES: usize = 16 * 1024;
pub const CODEX_DISCONNECTED_ERROR: &str = "Codex 共享 daemon 已断开";

const OUTPUT_DELTAS: &[&str] = &[
    "item/commandExecution/outputDelta",
    "item/fileChange/outputDelta",
];
const THOUGHT_DELTAS: &[&str] = &[
    "item/reasoning/summaryTextDelta",
    "item/reasoning/textDelta",
];
const TEXT_DELTAS: &[&str] = &["item/agentMessage/delta", "item/plan/delta"];

fn text_value(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        _ => String::new(),
    }
}

fn non_empty_text(value: Option<&Value>) -> Option<String> {
    let text = text_value(value);
    (!text.is_empty()).then_some(text)
}

fn command_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}

fn error_text(error: Option<&Value>) -> Option<String> {
    let val = error?;
    let candidate = match val {
        Value::Object(map) => map.get("message").or_else(|| map.get("detail")),
        other => Some(other),
    };
    non_empty_text(candidate)
}

fn extract_prompt(blocks: Option<&Value>) -> (Option<String>, bool) {
    match blocks {
        Some(Value::String(s)) => ((!s.is_empty()).then(|| s.clone()), false),
        Some(Value::Array(items)) => {
            let mut texts = Vec::new();
            let mut has_images = false;
            for block in items {
                let Some(obj) = block.as_object() else {
                    continue;
                };
                let block_type = text_value(obj.get("type")).to_ascii_lowercase();
                if matches!(block_type.as_str(), "text" | "input_text") {
                    if let Some(t) = non_empty_text(obj.get("text")) {
                        texts.push(t);
                    }
                } else if block_type.contains("image")
                    || obj.get("image_url").is_some_and(|v| !v.is_null())
                    || obj.get("imageUrl").is_some_and(|v| !v.is_null())
                {
                    has_images = true;
                }
            }
            let prompt = (!texts.is_empty()).then(|| texts.join("\n"));
            (prompt, has_images)
        }
        _ => (None, false),
    }
}

fn normalize_file_action(raw: Option<&Value>) -> TerminalFileAction {
    let effective = match raw {
        Some(Value::Object(map)) => map.get("type"),
        other => other,
    };
    match text_value(effective).trim().to_ascii_lowercase().as_str() {
        "add" | "added" | "create" | "created" | "new" => TerminalFileAction::Add,
        "update" | "updated" | "modify" | "modified" | "edit" | "edited" => {
            TerminalFileAction::Update
        }
        "delete" | "deleted" | "remove" | "removed" => TerminalFileAction::Delete,
        "rename" | "renamed" | "move" | "moved" => TerminalFileAction::Rename,
        _ => TerminalFileAction::Other,
    }
}

fn extract_files(changes: Option<&Value>) -> Vec<TerminalFileChange> {
    let Some(list) = changes.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for change in list.iter().take(MAX_STEP_FILES) {
        let Some(obj) = change.as_object() else {
            continue;
        };
        let path = text_value(obj.get("path"));
        if path.is_empty() {
            continue;
        }
        let action = normalize_file_action(obj.get("kind"));
        let diff = non_empty_text(obj.get("diff"));
        files.push(TerminalFileChange { path, action, diff });
    }
    files
}

fn normalize_plan_status(raw: Option<&Value>) -> TerminalPlanStatus {
    match text_value(raw).trim().to_ascii_lowercase().as_str() {
        "completed" | "done" => TerminalPlanStatus::Completed,
        "in_progress" | "inprogress" | "running" | "active" => TerminalPlanStatus::InProgress,
        _ => TerminalPlanStatus::Pending,
    }
}

fn extract_plan_entries(entries: Option<&Value>) -> Vec<TerminalPlanEntry> {
    let Some(list) = entries.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for entry in list.iter().take(MAX_PLAN_ENTRIES) {
        let Some(obj) = entry.as_object() else {
            continue;
        };
        let text = non_empty_text(obj.get("step"))
            .or_else(|| non_empty_text(obj.get("text")))
            .or_else(|| non_empty_text(obj.get("content")));
        if let Some(text) = text {
            result.push(TerminalPlanEntry {
                text,
                status: normalize_plan_status(obj.get("status")),
            });
        }
    }
    result
}

fn extract_reasoning_text(item: &serde_json::Map<String, Value>) -> Option<String> {
    for key in ["summary", "content"] {
        match item.get(key) {
            Some(Value::String(s)) if !s.is_empty() => return Some(s.clone()),
            Some(Value::Array(entries)) => {
                let mut parts = Vec::new();
                for entry in entries.iter().take(32) {
                    match entry {
                        Value::String(s) if !s.is_empty() => parts.push(s.clone()),
                        Value::Object(obj) => {
                            if let Some(t) = non_empty_text(obj.get("text")) {
                                parts.push(t);
                            }
                        }
                        _ => {}
                    }
                }
                if !parts.is_empty() {
                    return Some(parts.join("\n"));
                }
            }
            _ => {}
        }
    }
    None
}

fn extract_tool_output(result: Option<&Value>) -> Option<String> {
    let val = result?;
    match val {
        Value::Null => None,
        Value::String(s) => (!s.is_empty()).then(|| s.clone()),
        Value::Object(map) => {
            if let Some(blocks) = map.get("content").and_then(Value::as_array) {
                let texts: Vec<String> = blocks
                    .iter()
                    .filter_map(|block| {
                        let obj = block.as_object()?;
                        if obj.get("type").and_then(Value::as_str) == Some("text") {
                            non_empty_text(obj.get("text"))
                        } else {
                            None
                        }
                    })
                    .collect();
                if !texts.is_empty() {
                    return Some(texts.join("\n"));
                }
            }
            if let Some(structured) = map
                .get("structuredContent")
                .or_else(|| map.get("structured_content"))
                .filter(|v| !v.is_null())
            {
                return serde_json::to_string(structured).ok();
            }
            serde_json::to_string(val).ok()
        }
        Value::Array(_) => serde_json::to_string(val).ok(),
        other => Some(other.to_string()),
    }
}

fn normalize_turn_status(raw: &str) -> TerminalTurnStatus {
    match raw.trim().to_ascii_lowercase().as_str() {
        "failed" | "error" => TerminalTurnStatus::Failed,
        "cancelled" | "canceled" | "interrupted" | "aborted" => TerminalTurnStatus::Cancelled,
        _ => TerminalTurnStatus::Completed,
    }
}

fn extract_thread_id(params: &Value) -> Option<String> {
    let obj = params.as_object()?;
    obj.get("threadId")
        .or_else(|| obj.get("thread").and_then(|t| t.get("id")))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

#[derive(Debug, Clone)]
struct McpContext {
    server: Option<String>,
    tool: Option<String>,
    arguments: Option<Value>,
}

fn step_started_from_item(
    turn_id: &str,
    item_id: &str,
    item: &serde_json::Map<String, Value>,
) -> (Option<TerminalActivityEvent>, Option<McpContext>) {
    let Some(kind) = item.get("type").and_then(Value::as_str) else {
        return (None, None);
    };
    match kind {
        "commandExecution" => {
            let cmd = command_text(item.get("command"));
            let cwd = text_value(item.get("cwd"));
            let mut input_obj = serde_json::Map::new();
            if !cmd.is_empty() {
                input_obj.insert("command".into(), Value::String(cmd.clone()));
            }
            if !cwd.is_empty() {
                input_obj.insert("cwd".into(), Value::String(cwd));
            }
            let input = (!input_obj.is_empty()).then_some(Value::Object(input_obj));
            (
                Some(TerminalActivityEvent::StepStarted {
                    seq: 0,
                    ts: String::new(),
                    turn_id: turn_id.to_string(),
                    item_id: item_id.to_string(),
                    kind: TerminalStepKind::Command,
                    title: if cmd.is_empty() {
                        "command".to_string()
                    } else {
                        cmd
                    },
                    server: None,
                    tool: None,
                    input,
                    conflua_summary: None,
                }),
                None,
            )
        }
        "fileChange" => {
            let files = extract_files(item.get("changes"));
            let title = if files.len() == 1 {
                files[0].path.clone()
            } else {
                "file change".to_string()
            };
            (
                Some(TerminalActivityEvent::StepStarted {
                    seq: 0,
                    ts: String::new(),
                    turn_id: turn_id.to_string(),
                    item_id: item_id.to_string(),
                    kind: TerminalStepKind::FileChange,
                    title,
                    server: None,
                    tool: None,
                    input: None,
                    conflua_summary: None,
                }),
                None,
            )
        }
        "mcpToolCall" => {
            let server = non_empty_text(item.get("server"));
            let tool = non_empty_text(item.get("tool"));
            let arguments = item.get("arguments").filter(|v| !v.is_null()).cloned();
            let title = match (server.as_deref(), tool.as_deref()) {
                (Some(s), Some(t)) => format!("{s}.{t}"),
                (_, Some(t)) => t.to_string(),
                (Some(s), None) => s.to_string(),
                (None, None) => "mcp".to_string(),
            };
            let summary = summarize_conflua_mcp(
                tool.as_deref(),
                server.as_deref(),
                Some(&title),
                arguments.as_ref(),
                None,
                None,
            );
            (
                Some(TerminalActivityEvent::StepStarted {
                    seq: 0,
                    ts: String::new(),
                    turn_id: turn_id.to_string(),
                    item_id: item_id.to_string(),
                    kind: TerminalStepKind::Mcp,
                    title,
                    server: server.clone(),
                    tool: tool.clone(),
                    input: arguments.clone(),
                    conflua_summary: summary,
                }),
                Some(McpContext {
                    server,
                    tool,
                    arguments,
                }),
            )
        }
        "dynamicToolCall" | "collabAgentToolCall" => {
            let tool = non_empty_text(item.get("tool")).unwrap_or_else(|| kind.to_string());
            let input = item.get("arguments").filter(|v| !v.is_null()).cloned();
            (
                Some(TerminalActivityEvent::StepStarted {
                    seq: 0,
                    ts: String::new(),
                    turn_id: turn_id.to_string(),
                    item_id: item_id.to_string(),
                    kind: TerminalStepKind::Tool,
                    title: tool.clone(),
                    server: None,
                    tool: Some(tool),
                    input,
                    conflua_summary: None,
                }),
                None,
            )
        }
        "webSearch" => {
            let query = text_value(item.get("query"));
            let input = (!query.is_empty()).then(|| json!({ "query": query }));
            (
                Some(TerminalActivityEvent::StepStarted {
                    seq: 0,
                    ts: String::new(),
                    turn_id: turn_id.to_string(),
                    item_id: item_id.to_string(),
                    kind: TerminalStepKind::WebSearch,
                    title: if query.is_empty() {
                        "web search".to_string()
                    } else {
                        query
                    },
                    server: None,
                    tool: None,
                    input,
                    conflua_summary: None,
                }),
                None,
            )
        }
        _ => (None, None),
    }
}

fn step_finished_from_item(
    turn_id: &str,
    item_id: &str,
    item: &serde_json::Map<String, Value>,
    streamed_output: bool,
    mcp_context: Option<&McpContext>,
) -> Option<TerminalActivityEvent> {
    let kind = item.get("type").and_then(Value::as_str)?;
    match kind {
        "commandExecution" => {
            let exit_code = item.get("exitCode").and_then(Value::as_i64);
            let duration_ms = item.get("durationMs").and_then(Value::as_i64);
            let raw_status = text_value(item.get("status")).to_ascii_lowercase();
            let error = error_text(item.get("error"));
            let failed = exit_code.is_some_and(|c| c != 0)
                || matches!(
                    raw_status.as_str(),
                    "failed" | "error" | "declined" | "cancelled"
                )
                || error.is_some();
            let aggregated = text_value(item.get("aggregatedOutput"));
            let output = (!aggregated.is_empty() && !streamed_output).then_some(aggregated);
            let cmd = command_text(item.get("command"));
            Some(TerminalActivityEvent::StepFinished {
                seq: 0,
                ts: String::new(),
                turn_id: turn_id.to_string(),
                item_id: item_id.to_string(),
                kind: TerminalStepKind::Command,
                status: if failed {
                    TerminalStepStatus::Failed
                } else {
                    TerminalStepStatus::Completed
                },
                title: (!cmd.is_empty()).then_some(cmd),
                exit_code,
                duration_ms,
                output,
                truncated: None,
                error,
                files: None,
                conflua_summary: None,
            })
        }
        "fileChange" => {
            let files = extract_files(item.get("changes"));
            let raw_status = text_value(item.get("status")).to_ascii_lowercase();
            let error = error_text(item.get("error"));
            let failed =
                matches!(raw_status.as_str(), "failed" | "error" | "declined") || error.is_some();
            Some(TerminalActivityEvent::StepFinished {
                seq: 0,
                ts: String::new(),
                turn_id: turn_id.to_string(),
                item_id: item_id.to_string(),
                kind: TerminalStepKind::FileChange,
                status: if failed {
                    TerminalStepStatus::Failed
                } else {
                    TerminalStepStatus::Completed
                },
                title: None,
                exit_code: None,
                duration_ms: None,
                output: None,
                truncated: None,
                error,
                files: (!files.is_empty()).then_some(files),
                conflua_summary: None,
            })
        }
        "mcpToolCall" => {
            let server = non_empty_text(item.get("server"))
                .or_else(|| mcp_context.and_then(|ctx| ctx.server.clone()));
            let tool = non_empty_text(item.get("tool"))
                .or_else(|| mcp_context.and_then(|ctx| ctx.tool.clone()));
            let arguments = item
                .get("arguments")
                .filter(|v| !v.is_null())
                .cloned()
                .or_else(|| mcp_context.and_then(|ctx| ctx.arguments.clone()));
            let result = item.get("result");
            let error = error_text(item.get("error"));
            let failed =
                text_value(item.get("status")).eq_ignore_ascii_case("failed") || error.is_some();
            let duration_ms = item.get("durationMs").and_then(Value::as_i64);
            let title = match (server.as_deref(), tool.as_deref()) {
                (Some(s), Some(t)) => Some(format!("{s}.{t}")),
                (_, Some(t)) => Some(t.to_string()),
                (Some(s), None) => Some(s.to_string()),
                (None, None) => None,
            };
            let error_val = error.as_ref().map(|e| Value::String(e.clone()));
            let summary = summarize_conflua_mcp(
                tool.as_deref(),
                server.as_deref(),
                title.as_deref(),
                arguments.as_ref(),
                result,
                error_val.as_ref().or_else(|| item.get("error")),
            );
            Some(TerminalActivityEvent::StepFinished {
                seq: 0,
                ts: String::new(),
                turn_id: turn_id.to_string(),
                item_id: item_id.to_string(),
                kind: TerminalStepKind::Mcp,
                status: if failed {
                    TerminalStepStatus::Failed
                } else {
                    TerminalStepStatus::Completed
                },
                title,
                exit_code: None,
                duration_ms,
                output: extract_tool_output(result),
                truncated: None,
                error,
                files: None,
                conflua_summary: summary,
            })
        }
        "dynamicToolCall" | "collabAgentToolCall" => {
            let error = error_text(item.get("error"));
            let failed =
                text_value(item.get("status")).eq_ignore_ascii_case("failed") || error.is_some();
            let duration_ms = item.get("durationMs").and_then(Value::as_i64);
            let title = non_empty_text(item.get("tool")).unwrap_or_else(|| kind.to_string());
            let raw_output = item.get("result").or_else(|| item.get("output"));
            Some(TerminalActivityEvent::StepFinished {
                seq: 0,
                ts: String::new(),
                turn_id: turn_id.to_string(),
                item_id: item_id.to_string(),
                kind: TerminalStepKind::Tool,
                status: if failed {
                    TerminalStepStatus::Failed
                } else {
                    TerminalStepStatus::Completed
                },
                title: Some(title),
                exit_code: None,
                duration_ms,
                output: extract_tool_output(raw_output),
                truncated: None,
                error,
                files: None,
                conflua_summary: None,
            })
        }
        "webSearch" => {
            let error = error_text(item.get("error"));
            let failed =
                text_value(item.get("status")).eq_ignore_ascii_case("failed") || error.is_some();
            let raw_output = item.get("result").or_else(|| item.get("output"));
            Some(TerminalActivityEvent::StepFinished {
                seq: 0,
                ts: String::new(),
                turn_id: turn_id.to_string(),
                item_id: item_id.to_string(),
                kind: TerminalStepKind::WebSearch,
                status: if failed {
                    TerminalStepStatus::Failed
                } else {
                    TerminalStepStatus::Completed
                },
                title: non_empty_text(item.get("query")),
                exit_code: None,
                duration_ms: None,
                output: extract_tool_output(raw_output),
                truncated: None,
                error,
                files: None,
                conflua_summary: None,
            })
        }
        _ => None,
    }
}

/// Stateful per-session normalizer translating Codex app-server notifications and
/// `thread/turns/list` history turns into structured `TerminalActivityEvent`s.
#[derive(Debug, Default)]
pub struct CodexEventNormalizer {
    turn_id: Option<String>,
    turn_counter: u64,
    item_counter: u64,
    streamed_output: HashMap<String, usize>,
    streamed_text: HashSet<String>,
    open_reasoning: Vec<String>,
    open_assistant: Vec<String>,
    mcp_contexts: HashMap<String, McpContext>,
}

impl CodexEventNormalizer {
    pub fn new() -> Self {
        Self::default()
    }

    fn ensure_turn_id(&mut self, explicit: Option<&str>) -> String {
        if let Some(tid) = explicit.filter(|s| !s.is_empty()) {
            self.turn_id = Some(tid.to_string());
            return tid.to_string();
        }
        if let Some(ref existing) = self.turn_id {
            return existing.clone();
        }
        self.turn_counter += 1;
        let generated = format!("codex-turn-{}", self.turn_counter);
        self.turn_id = Some(generated.clone());
        generated
    }

    fn next_item_id(&mut self, explicit: Option<&str>, prefix: &str) -> String {
        if let Some(id) = explicit.filter(|s| !s.is_empty()) {
            return id.to_string();
        }
        self.item_counter += 1;
        let tid = self.ensure_turn_id(None);
        format!("{tid}-{prefix}-{}", self.item_counter)
    }

    fn reset_for_turn(&mut self, turn_id: Option<String>) {
        self.turn_id = turn_id;
        self.streamed_output.clear();
        self.streamed_text.clear();
        self.open_reasoning.clear();
        self.open_assistant.clear();
        self.mcp_contexts.clear();
    }

    fn close_open_blocks(&mut self) -> Vec<TerminalActivityEvent> {
        let mut events = Vec::new();
        if let Some(ref tid) = self.turn_id {
            for item_id in self.open_reasoning.drain(..) {
                events.push(TerminalActivityEvent::ReasoningCompleted {
                    seq: 0,
                    ts: String::new(),
                    turn_id: tid.clone(),
                    item_id,
                    text: None,
                });
            }
            for item_id in self.open_assistant.drain(..) {
                events.push(TerminalActivityEvent::AssistantCompleted {
                    seq: 0,
                    ts: String::new(),
                    turn_id: tid.clone(),
                    item_id,
                    text: None,
                });
            }
        } else {
            self.open_reasoning.clear();
            self.open_assistant.clear();
        }
        events
    }

    /// Close all open reasoning/assistant streams and finish the active turn as `Failed`.
    /// Returns an empty `Vec` when no turn is active so callers never fabricate orphan turns.
    pub fn finish_active_turn_with_error(&mut self, error: &str) -> Vec<TerminalActivityEvent> {
        let Some(turn_id) = self.turn_id.clone() else {
            return Vec::new();
        };
        let mut events = self.close_open_blocks();
        events.push(TerminalActivityEvent::TurnFinished {
            seq: 0,
            ts: String::new(),
            turn_id,
            status: TerminalTurnStatus::Failed,
            error: Some(error.to_string()),
            duration_ms: None,
        });
        self.reset_for_turn(None);
        events
    }

    /// Normalize a single Codex app-server notification into zero or more terminal activity events.
    pub fn normalize_notification(
        &mut self,
        method: &str,
        params: &Value,
    ) -> Vec<TerminalActivityEvent> {
        let Some(params_obj) = params.as_object() else {
            return Vec::new();
        };

        if method == "turn/started" {
            let mut events = self.close_open_blocks();
            let explicit_id = params_obj
                .get("turn")
                .and_then(Value::as_object)
                .and_then(|t| non_empty_text(t.get("id")))
                .or_else(|| non_empty_text(params_obj.get("turnId")));
            let turn_id = match explicit_id {
                Some(id) => id,
                None => {
                    self.turn_counter += 1;
                    format!("codex-turn-{}", self.turn_counter)
                }
            };
            self.reset_for_turn(Some(turn_id.clone()));
            events.push(TerminalActivityEvent::TurnStarted {
                seq: 0,
                ts: String::new(),
                turn_id,
                prompt: None,
                has_images: None,
            });
            return events;
        }

        if method == "turn/completed" {
            let mut events = self.close_open_blocks();
            let turn_obj = params_obj.get("turn").and_then(Value::as_object);
            let explicit_id = turn_obj
                .and_then(|t| non_empty_text(t.get("id")))
                .or_else(|| non_empty_text(params_obj.get("turnId")));
            let turn_id = self.ensure_turn_id(explicit_id.as_deref());
            let raw_status = turn_obj
                .map(|t| text_value(t.get("status")))
                .unwrap_or_default();
            if raw_status != "inProgress" {
                let status = normalize_turn_status(&raw_status);
                let error = turn_obj.and_then(|t| error_text(t.get("error")));
                let duration_ms = turn_obj
                    .and_then(|t| t.get("durationMs"))
                    .and_then(Value::as_i64);
                events.push(TerminalActivityEvent::TurnFinished {
                    seq: 0,
                    ts: String::new(),
                    turn_id,
                    status,
                    error,
                    duration_ms,
                });
                self.reset_for_turn(None);
            }
            return events;
        }

        let explicit_turn_id = non_empty_text(params_obj.get("turnId"));
        if OUTPUT_DELTAS.contains(&method) {
            let delta = text_value(params_obj.get("delta"));
            if delta.is_empty() {
                return Vec::new();
            }
            let turn_id = self.ensure_turn_id(explicit_turn_id.as_deref());
            let explicit_item = non_empty_text(params_obj.get("itemId"));
            let item_id = self.next_item_id(explicit_item.as_deref(), "step");
            let used = self.streamed_output.get(&item_id).copied().unwrap_or(0);
            if used > MAX_ITEM_OUTPUT_BYTES {
                return Vec::new();
            }
            let (clipped, truncated) =
                bound_utf8_text(&delta, MAX_ITEM_OUTPUT_BYTES.saturating_sub(used));
            let next_used = if truncated {
                MAX_ITEM_OUTPUT_BYTES + 1
            } else {
                used + clipped.len()
            };
            self.streamed_output.insert(item_id.clone(), next_used);
            if clipped.is_empty() && !truncated {
                return Vec::new();
            }
            return vec![TerminalActivityEvent::StepOutputDelta {
                seq: 0,
                ts: String::new(),
                turn_id,
                item_id,
                stream: TerminalStepStream::Output,
                delta: clipped,
                truncated: truncated.then_some(true),
            }];
        }

        if THOUGHT_DELTAS.contains(&method) {
            let delta = text_value(params_obj.get("delta"));
            if delta.is_empty() {
                return Vec::new();
            }
            let turn_id = self.ensure_turn_id(explicit_turn_id.as_deref());
            let explicit_item = non_empty_text(params_obj.get("itemId"));
            let item_id = self.next_item_id(explicit_item.as_deref(), "reason");
            self.streamed_text.insert(item_id.clone());
            if !self.open_reasoning.contains(&item_id) {
                self.open_reasoning.push(item_id.clone());
            }
            return vec![TerminalActivityEvent::ReasoningDelta {
                seq: 0,
                ts: String::new(),
                turn_id,
                item_id,
                delta,
            }];
        }

        if TEXT_DELTAS.contains(&method) {
            let delta = text_value(params_obj.get("delta"));
            if delta.is_empty() {
                return Vec::new();
            }
            let turn_id = self.ensure_turn_id(explicit_turn_id.as_deref());
            let explicit_item = non_empty_text(params_obj.get("itemId"));
            let item_id = self.next_item_id(explicit_item.as_deref(), "msg");
            self.streamed_text.insert(item_id.clone());
            if !self.open_assistant.contains(&item_id) {
                self.open_assistant.push(item_id.clone());
            }
            return vec![TerminalActivityEvent::AssistantDelta {
                seq: 0,
                ts: String::new(),
                turn_id,
                item_id,
                delta,
            }];
        }

        if method == "item/started" {
            let Some(item) = params_obj.get("item").and_then(Value::as_object) else {
                return Vec::new();
            };
            let turn_id = self.ensure_turn_id(explicit_turn_id.as_deref());
            let Some(kind) = item.get("type").and_then(Value::as_str) else {
                return Vec::new();
            };
            if kind == "userMessage" {
                let (prompt, has_images) = extract_prompt(item.get("content"));
                if prompt.is_some() || has_images {
                    return vec![TerminalActivityEvent::TurnStarted {
                        seq: 0,
                        ts: String::new(),
                        turn_id,
                        prompt,
                        has_images: has_images.then_some(true),
                    }];
                }
                return Vec::new();
            }
            let explicit_item = non_empty_text(item.get("id"));
            let item_id = self.next_item_id(explicit_item.as_deref(), "item");
            if kind == "reasoning" {
                if !self.open_reasoning.contains(&item_id) {
                    self.open_reasoning.push(item_id);
                }
                return Vec::new();
            }
            if matches!(kind, "agentMessage" | "plan") {
                if !self.open_assistant.contains(&item_id) {
                    self.open_assistant.push(item_id);
                }
                return Vec::new();
            }
            let (started, mcp_ctx) = step_started_from_item(&turn_id, &item_id, item);
            if let Some(ctx) = mcp_ctx {
                self.mcp_contexts.insert(item_id, ctx);
            }
            return started.into_iter().collect();
        }

        if method == "item/completed" {
            let Some(item) = params_obj.get("item").and_then(Value::as_object) else {
                return Vec::new();
            };
            let turn_id = self.ensure_turn_id(explicit_turn_id.as_deref());
            let explicit_item = non_empty_text(item.get("id"));
            let item_id = self.next_item_id(explicit_item.as_deref(), "item");
            let Some(kind) = item.get("type").and_then(Value::as_str) else {
                return Vec::new();
            };
            let streamed_output = self.streamed_output.remove(&item_id).is_some();
            let was_streamed_text = self.streamed_text.remove(&item_id);
            if kind == "reasoning" {
                self.open_reasoning.retain(|id| id != &item_id);
                let text = if was_streamed_text {
                    None
                } else {
                    extract_reasoning_text(item)
                };
                if was_streamed_text || text.is_some() {
                    return vec![TerminalActivityEvent::ReasoningCompleted {
                        seq: 0,
                        ts: String::new(),
                        turn_id,
                        item_id,
                        text,
                    }];
                }
                return Vec::new();
            }
            if matches!(kind, "agentMessage" | "plan") {
                self.open_assistant.retain(|id| id != &item_id);
                let text = if was_streamed_text {
                    None
                } else {
                    non_empty_text(item.get("text"))
                };
                if was_streamed_text || text.is_some() {
                    return vec![TerminalActivityEvent::AssistantCompleted {
                        seq: 0,
                        ts: String::new(),
                        turn_id,
                        item_id,
                        text,
                    }];
                }
                return Vec::new();
            }
            let mcp_ctx = self.mcp_contexts.remove(&item_id);
            return step_finished_from_item(
                &turn_id,
                &item_id,
                item,
                streamed_output,
                mcp_ctx.as_ref(),
            )
            .into_iter()
            .collect();
        }

        if method == "turn/plan/updated" {
            let entries = extract_plan_entries(params_obj.get("plan"));
            if entries.is_empty() {
                return Vec::new();
            }
            let turn_id = self.ensure_turn_id(explicit_turn_id.as_deref());
            return vec![TerminalActivityEvent::PlanUpdated {
                seq: 0,
                ts: String::new(),
                turn_id,
                entries,
            }];
        }

        if method == "item/mcpToolCall/progress" {
            let message = text_value(params_obj.get("message"));
            if message.is_empty() {
                return Vec::new();
            }
            let turn_id = self.ensure_turn_id(explicit_turn_id.as_deref());
            let explicit_item = non_empty_text(params_obj.get("itemId"));
            let item_id = self.next_item_id(explicit_item.as_deref(), "mcp");
            return vec![TerminalActivityEvent::StepOutputDelta {
                seq: 0,
                ts: String::new(),
                turn_id,
                item_id,
                stream: TerminalStepStream::Progress,
                delta: message,
                truncated: None,
            }];
        }

        if method == "error" {
            let turn_id = self.ensure_turn_id(explicit_turn_id.as_deref());
            let message = error_text(params_obj.get("error")).unwrap_or_else(|| "error".into());
            let will_retry = params_obj.get("willRetry").and_then(Value::as_bool);
            return vec![TerminalActivityEvent::Error {
                seq: 0,
                ts: String::new(),
                message,
                turn_id: Some(turn_id),
                will_retry,
            }];
        }

        Vec::new()
    }

    /// Normalize historical turns returned by `thread/turns/list` (in forward chronological order)
    /// into backfill `TerminalActivityEvent`s, updating internal active-turn state if the final
    /// turn is still `inProgress` so subsequent live notifications attach cleanly to that `turn_id`.
    pub fn normalize_turns(&mut self, turns: &[Value]) -> Vec<TerminalActivityEvent> {
        let mut events = Vec::new();
        self.reset_for_turn(None);

        for (idx, raw_turn) in turns.iter().enumerate() {
            let Some(turn) = raw_turn.as_object() else {
                continue;
            };
            let turn_id = non_empty_text(turn.get("id"))
                .unwrap_or_else(|| format!("codex-history-{}", idx + 1));
            let raw_status = text_value(turn.get("status"));
            let turn_in_progress = raw_status == "inProgress";

            self.reset_for_turn(Some(turn_id.clone()));

            let item_list: Vec<&serde_json::Map<String, Value>> = turn
                .get("items")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().filter_map(Value::as_object).collect())
                .unwrap_or_default();

            let mut prompt: Option<String> = None;
            let mut has_images = false;
            for item in &item_list {
                if item.get("type").and_then(Value::as_str) == Some("userMessage") {
                    let (p, img) = extract_prompt(item.get("content"));
                    prompt = p;
                    has_images = img;
                    break;
                }
            }
            events.push(TerminalActivityEvent::TurnStarted {
                seq: 0,
                ts: String::new(),
                turn_id: turn_id.clone(),
                prompt,
                has_images: has_images.then_some(true),
            });

            for (item_idx, item) in item_list.iter().enumerate() {
                let Some(kind) = item.get("type").and_then(Value::as_str) else {
                    continue;
                };
                if kind == "userMessage" {
                    continue;
                }
                let item_id = non_empty_text(item.get("id"))
                    .unwrap_or_else(|| format!("{turn_id}-item-{}", item_idx + 1));
                let item_in_progress =
                    turn_in_progress && text_value(item.get("status")) == "inProgress";

                if kind == "reasoning" {
                    let text = extract_reasoning_text(item);
                    if item_in_progress {
                        if let Some(delta) = text {
                            self.streamed_text.insert(item_id.clone());
                            if !self.open_reasoning.contains(&item_id) {
                                self.open_reasoning.push(item_id.clone());
                            }
                            events.push(TerminalActivityEvent::ReasoningDelta {
                                seq: 0,
                                ts: String::new(),
                                turn_id: turn_id.clone(),
                                item_id,
                                delta,
                            });
                        } else if !self.open_reasoning.contains(&item_id) {
                            self.open_reasoning.push(item_id);
                        }
                    } else if let Some(text) = text {
                        events.push(TerminalActivityEvent::ReasoningCompleted {
                            seq: 0,
                            ts: String::new(),
                            turn_id: turn_id.clone(),
                            item_id,
                            text: Some(text),
                        });
                    }
                    continue;
                }

                if matches!(kind, "agentMessage" | "plan") {
                    let text = non_empty_text(item.get("text"));
                    if item_in_progress {
                        if let Some(delta) = text {
                            self.streamed_text.insert(item_id.clone());
                            if !self.open_assistant.contains(&item_id) {
                                self.open_assistant.push(item_id.clone());
                            }
                            events.push(TerminalActivityEvent::AssistantDelta {
                                seq: 0,
                                ts: String::new(),
                                turn_id: turn_id.clone(),
                                item_id,
                                delta,
                            });
                        } else if !self.open_assistant.contains(&item_id) {
                            self.open_assistant.push(item_id);
                        }
                    } else if let Some(text) = text {
                        events.push(TerminalActivityEvent::AssistantCompleted {
                            seq: 0,
                            ts: String::new(),
                            turn_id: turn_id.clone(),
                            item_id,
                            text: Some(text),
                        });
                    }
                    continue;
                }

                let (started, mcp_ctx) = step_started_from_item(&turn_id, &item_id, item);
                if let Some(ev) = started {
                    events.push(ev);
                }
                if item_in_progress {
                    if let Some(ctx) = mcp_ctx {
                        self.mcp_contexts.insert(item_id, ctx);
                    }
                    continue;
                }
                if let Some(finished) =
                    step_finished_from_item(&turn_id, &item_id, item, false, mcp_ctx.as_ref())
                {
                    events.push(finished);
                }
            }

            if !raw_status.is_empty() && !turn_in_progress {
                let duration_ms = turn.get("durationMs").and_then(Value::as_i64);
                events.push(TerminalActivityEvent::TurnFinished {
                    seq: 0,
                    ts: String::new(),
                    turn_id,
                    status: normalize_turn_status(&raw_status),
                    error: error_text(turn.get("error")),
                    duration_ms,
                });
                self.reset_for_turn(None);
            }
        }

        events
    }
}

struct BridgeState {
    max_sessions: usize,
    normalizers: HashMap<String, CodexEventNormalizer>,
    order: VecDeque<String>,
}

impl BridgeState {
    fn touch(&mut self, session_id: &str) {
        if let Some(pos) = self.order.iter().position(|id| id == session_id) {
            self.order.remove(pos);
        }
        self.order.push_back(session_id.to_string());
    }

    fn get_or_create(&mut self, session_id: &str) -> &mut CodexEventNormalizer {
        if !self.normalizers.contains_key(session_id) {
            self.normalizers
                .insert(session_id.to_string(), CodexEventNormalizer::new());
        }
        self.touch(session_id);
        while self.order.len() > self.max_sessions {
            if let Some(oldest) = self.order.pop_front() {
                self.normalizers.remove(&oldest);
            }
        }
        self.normalizers.get_mut(session_id).expect("inserted")
    }

    fn install_if_absent(&mut self, session_id: &str, normalizer: CodexEventNormalizer) {
        if !self.normalizers.contains_key(session_id) {
            self.normalizers.insert(session_id.to_string(), normalizer);
            self.touch(session_id);
            while self.order.len() > self.max_sessions {
                if let Some(oldest) = self.order.pop_front() {
                    self.normalizers.remove(&oldest);
                }
            }
        }
    }

    fn remove(&mut self, session_id: &str) {
        self.normalizers.remove(session_id);
        if let Some(pos) = self.order.iter().position(|id| id == session_id) {
            self.order.remove(pos);
        }
    }
}

/// Bridges Codex app-server notifications and `thread/turns/list` backfill into `TerminalHub`,
/// maintaining per-session `CodexEventNormalizer` state with bounded LRU retention.
pub struct CodexTerminalBridge {
    hub: Arc<TerminalHub>,
    state: Mutex<BridgeState>,
}

impl CodexTerminalBridge {
    pub fn new(hub: Arc<TerminalHub>) -> Self {
        Self::with_max_sessions(hub, MAX_SESSIONS)
    }

    pub fn with_max_sessions(hub: Arc<TerminalHub>, max_sessions: usize) -> Self {
        Self {
            hub,
            state: Mutex::new(BridgeState {
                max_sessions: max_sessions.max(1),
                normalizers: HashMap::new(),
                order: VecDeque::new(),
            }),
        }
    }

    pub fn hub(&self) -> &Arc<TerminalHub> {
        &self.hub
    }

    pub fn has_buffer(&self, session_id: &str) -> bool {
        self.hub.has_buffer(session_id)
    }

    /// Build a `CodexNotificationHandler` forwarding all app-server notifications to this bridge.
    pub fn notification_handler(self: &Arc<Self>) -> CodexNotificationHandler {
        let bridge = Arc::clone(self);
        Arc::new(move |method: &str, params: &Value| {
            bridge.handle_notification(method, params);
        })
    }

    /// Build a `CodexCloseHandler` closing all active Codex turns when the shared daemon disconnects.
    pub fn close_handler(self: &Arc<Self>) -> CodexCloseHandler {
        let bridge = Arc::clone(self);
        Arc::new(move || {
            bridge.handle_disconnect(CODEX_DISCONNECTED_ERROR);
        })
    }

    /// Close all currently active Codex turns as `Failed` in `TerminalHub` and clear tracked
    /// normalizer state (invoked on shared daemon stdio EOF / unexpected transport close).
    pub fn handle_disconnect(&self, error: &str) -> usize {
        let pending: Vec<(String, Vec<TerminalActivityEvent>)> = {
            let Ok(mut guard) = self.state.lock() else {
                return 0;
            };
            let mut out = Vec::new();
            for (session_id, mut normalizer) in guard.normalizers.drain() {
                let events = normalizer.finish_active_turn_with_error(error);
                if !events.is_empty() {
                    out.push((session_id, events));
                }
            }
            guard.order.clear();
            out
        };
        let count = pending.len();
        for (session_id, events) in pending {
            self.hub.append_events(&session_id, events);
        }
        count
    }

    /// Route a Codex app-server notification by `params.threadId` (or `params.thread.id`) into
    /// the session's `CodexEventNormalizer` and append any resulting events to `TerminalHub`.
    pub fn handle_notification(&self, method: &str, params: &Value) {
        let Some(thread_id) = extract_thread_id(params) else {
            return;
        };
        let events = {
            let Ok(mut guard) = self.state.lock() else {
                return;
            };
            guard
                .get_or_create(&thread_id)
                .normalize_notification(method, params)
        };
        if !events.is_empty() {
            self.hub.append_events(&thread_id, events);
        }
    }

    /// Normalize historical turns and idempotently seed `TerminalHub` if empty (preferring any
    /// live events that may have arrived concurrently).
    pub fn seed_backfill(&self, session_id: &str, turns: &[Value]) -> bool {
        if turns.is_empty() || self.hub.has_buffer(session_id) {
            return false;
        }
        let mut candidate = CodexEventNormalizer::new();
        let events = candidate.normalize_turns(turns);
        if events.is_empty() {
            return false;
        }
        let seeded = self.hub.seed_events_if_empty(session_id, events);
        if seeded {
            if let Ok(mut guard) = self.state.lock() {
                guard.install_if_absent(session_id, candidate);
            }
        }
        seeded
    }

    /// Clear per-session normalizer state (e.g. after closing a session).
    pub fn clear_session(&self, session_id: &str) {
        if let Ok(mut guard) = self.state.lock() {
            guard.remove(session_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::ConfluaMcpFieldValue;

    #[test]
    fn normalizes_full_codex_turn_items_conflua_mcp_and_avoids_duplicate_text() {
        let mut normalizer = CodexEventNormalizer::new();

        let started = normalizer.normalize_notification(
            "turn/started",
            &json!({ "threadId": "thread", "turn": { "id": "turn-1" } }),
        );
        assert_eq!(
            started,
            vec![TerminalActivityEvent::TurnStarted {
                seq: 0,
                ts: String::new(),
                turn_id: "turn-1".into(),
                prompt: None,
                has_images: None,
            }]
        );

        let user_msg = normalizer.normalize_notification(
            "item/started",
            &json!({
                "threadId": "thread",
                "item": {
                    "type": "userMessage",
                    "content": [
                        { "type": "text", "text": "hello" },
                        { "type": "input_image" }
                    ]
                }
            }),
        );
        assert_eq!(
            user_msg,
            vec![TerminalActivityEvent::TurnStarted {
                seq: 0,
                ts: String::new(),
                turn_id: "turn-1".into(),
                prompt: Some("hello".into()),
                has_images: Some(true),
            }]
        );

        assert!(normalizer
            .normalize_notification(
                "item/started",
                &json!({ "threadId": "thread", "item": { "type": "reasoning", "id": "r1" } }),
            )
            .is_empty());
        assert_eq!(
            normalizer.normalize_notification(
                "item/reasoning/summaryTextDelta",
                &json!({ "threadId": "thread", "itemId": "r1", "delta": "inspect" }),
            ),
            vec![TerminalActivityEvent::ReasoningDelta {
                seq: 0,
                ts: String::new(),
                turn_id: "turn-1".into(),
                item_id: "r1".into(),
                delta: "inspect".into(),
            }]
        );
        assert_eq!(
            normalizer.normalize_notification(
                "item/completed",
                &json!({ "threadId": "thread", "item": { "type": "reasoning", "id": "r1", "summary": ["inspect"] } }),
            ),
            vec![TerminalActivityEvent::ReasoningCompleted {
                seq: 0,
                ts: String::new(),
                turn_id: "turn-1".into(),
                item_id: "r1".into(),
                text: None,
            }]
        );

        let cmd_start = normalizer.normalize_notification(
            "item/started",
            &json!({
                "threadId": "thread",
                "item": { "type": "commandExecution", "id": "cmd", "command": "pytest -q", "cwd": "/repo" }
            }),
        );
        assert_eq!(
            cmd_start,
            vec![TerminalActivityEvent::StepStarted {
                seq: 0,
                ts: String::new(),
                turn_id: "turn-1".into(),
                item_id: "cmd".into(),
                kind: TerminalStepKind::Command,
                title: "pytest -q".into(),
                server: None,
                tool: None,
                input: Some(json!({ "command": "pytest -q", "cwd": "/repo" })),
                conflua_summary: None,
            }]
        );
        assert_eq!(
            normalizer.normalize_notification(
                "item/commandExecution/outputDelta",
                &json!({ "threadId": "thread", "itemId": "cmd", "delta": "1 failed\n" }),
            ),
            vec![TerminalActivityEvent::StepOutputDelta {
                seq: 0,
                ts: String::new(),
                turn_id: "turn-1".into(),
                item_id: "cmd".into(),
                stream: TerminalStepStream::Output,
                delta: "1 failed\n".into(),
                truncated: None,
            }]
        );
        let cmd_done = normalizer.normalize_notification(
            "item/completed",
            &json!({
                "threadId": "thread",
                "item": {
                    "type": "commandExecution",
                    "id": "cmd",
                    "command": "pytest -q",
                    "exitCode": 1,
                    "durationMs": 35,
                    "aggregatedOutput": "1 failed\n"
                }
            }),
        );
        assert_eq!(
            cmd_done,
            vec![TerminalActivityEvent::StepFinished {
                seq: 0,
                ts: String::new(),
                turn_id: "turn-1".into(),
                item_id: "cmd".into(),
                kind: TerminalStepKind::Command,
                status: TerminalStepStatus::Failed,
                title: Some("pytest -q".into()),
                exit_code: Some(1),
                duration_ms: Some(35),
                output: None,
                truncated: None,
                error: None,
                files: None,
                conflua_summary: None,
            }]
        );

        let fc_start = normalizer.normalize_notification(
            "item/started",
            &json!({ "threadId": "thread", "item": { "type": "fileChange", "id": "fc1" } }),
        );
        assert_eq!(
            fc_start,
            vec![TerminalActivityEvent::StepStarted {
                seq: 0,
                ts: String::new(),
                turn_id: "turn-1".into(),
                item_id: "fc1".into(),
                kind: TerminalStepKind::FileChange,
                title: "file change".into(),
                server: None,
                tool: None,
                input: None,
                conflua_summary: None,
            }]
        );
        let fc_done = normalizer.normalize_notification(
            "item/completed",
            &json!({
                "threadId": "thread",
                "item": {
                    "type": "fileChange",
                    "id": "fc1",
                    "status": "completed",
                    "changes": [{ "kind": { "type": "update" }, "path": "src.py", "diff": "+new\n-old" }]
                }
            }),
        );
        assert_eq!(fc_done.len(), 1);
        match &fc_done[0] {
            TerminalActivityEvent::StepFinished { files, .. } => {
                let files = files.as_ref().expect("files present");
                assert_eq!(files[0].path, "src.py");
                assert_eq!(files[0].action, TerminalFileAction::Update);
                assert_eq!(files[0].diff.as_deref(), Some("+new\n-old"));
            }
            other => panic!("expected StepFinished, got {other:?}"),
        }

        let mcp_start = normalizer.normalize_notification(
            "item/started",
            &json!({
                "threadId": "thread",
                "item": {
                    "type": "mcpToolCall",
                    "id": "mcp1",
                    "server": "conflua",
                    "tool": "message_publish",
                    "arguments": { "content": "shipped!", "mentioned_member_ids": ["u1"] }
                }
            }),
        );
        assert_eq!(mcp_start.len(), 1);
        match &mcp_start[0] {
            TerminalActivityEvent::StepStarted {
                conflua_summary, ..
            } => {
                let summary = conflua_summary.as_ref().expect("confluaSummary present");
                assert_eq!(summary.action_key, "message_publish");
                assert_eq!(
                    summary.fields.get("preview"),
                    Some(&ConfluaMcpFieldValue::String("shipped!".into()))
                );
            }
            other => panic!("expected StepStarted, got {other:?}"),
        }

        assert_eq!(
            normalizer.normalize_notification(
                "item/mcpToolCall/progress",
                &json!({ "threadId": "thread", "itemId": "mcp1", "message": "working" }),
            ),
            vec![TerminalActivityEvent::StepOutputDelta {
                seq: 0,
                ts: String::new(),
                turn_id: "turn-1".into(),
                item_id: "mcp1".into(),
                stream: TerminalStepStream::Progress,
                delta: "working".into(),
                truncated: None,
            }]
        );

        let mcp_done = normalizer.normalize_notification(
            "item/completed",
            &json!({
                "threadId": "thread",
                "item": {
                    "type": "mcpToolCall",
                    "id": "mcp1",
                    "status": "completed",
                    "result": {
                        "content": [{
                            "type": "text",
                            "text": "{\"requestId\":\"req_1\",\"data\":{\"seq\":9,\"recipientIds\":[\"u1\",\"u2\"]}}"
                        }]
                    }
                }
            }),
        );
        assert_eq!(mcp_done.len(), 1);
        match &mcp_done[0] {
            TerminalActivityEvent::StepFinished {
                conflua_summary, ..
            } => {
                let summary = conflua_summary.as_ref().expect("confluaSummary present");
                assert_eq!(
                    summary.fields.get("seq"),
                    Some(&ConfluaMcpFieldValue::Int(9))
                );
                assert_eq!(
                    summary.fields.get("recipientCount"),
                    Some(&ConfluaMcpFieldValue::Int(2))
                );
            }
            other => panic!("expected StepFinished, got {other:?}"),
        }

        let plan_ev = normalizer.normalize_notification(
            "turn/plan/updated",
            &json!({
                "threadId": "thread",
                "plan": [
                    { "status": "completed", "step": "Done" },
                    { "status": "in_progress", "step": "Next" }
                ]
            }),
        );
        assert_eq!(
            plan_ev,
            vec![TerminalActivityEvent::PlanUpdated {
                seq: 0,
                ts: String::new(),
                turn_id: "turn-1".into(),
                entries: vec![
                    TerminalPlanEntry {
                        text: "Done".into(),
                        status: TerminalPlanStatus::Completed,
                    },
                    TerminalPlanEntry {
                        text: "Next".into(),
                        status: TerminalPlanStatus::InProgress,
                    },
                ],
            }]
        );

        assert_eq!(
            normalizer.normalize_notification(
                "item/agentMessage/delta",
                &json!({ "threadId": "thread", "itemId": "answer", "delta": "yes" }),
            ),
            vec![TerminalActivityEvent::AssistantDelta {
                seq: 0,
                ts: String::new(),
                turn_id: "turn-1".into(),
                item_id: "answer".into(),
                delta: "yes".into(),
            }]
        );
        assert_eq!(
            normalizer.normalize_notification(
                "item/completed",
                &json!({ "threadId": "thread", "item": { "type": "agentMessage", "id": "answer", "text": "yes" } }),
            ),
            vec![TerminalActivityEvent::AssistantCompleted {
                seq: 0,
                ts: String::new(),
                turn_id: "turn-1".into(),
                item_id: "answer".into(),
                text: None,
            }]
        );
        assert_eq!(
            normalizer.normalize_notification(
                "item/completed",
                &json!({ "threadId": "thread", "item": { "type": "agentMessage", "id": "other", "text": "fallback" } }),
            ),
            vec![TerminalActivityEvent::AssistantCompleted {
                seq: 0,
                ts: String::new(),
                turn_id: "turn-1".into(),
                item_id: "other".into(),
                text: Some("fallback".into()),
            }]
        );

        assert_eq!(
            normalizer.normalize_notification(
                "error",
                &json!({ "threadId": "thread", "error": { "message": "retryable" }, "willRetry": true }),
            ),
            vec![TerminalActivityEvent::Error {
                seq: 0,
                ts: String::new(),
                message: "retryable".into(),
                turn_id: Some("turn-1".into()),
                will_retry: Some(true),
            }]
        );

        assert_eq!(
            normalizer.normalize_notification(
                "turn/completed",
                &json!({
                    "threadId": "thread",
                    "turn": { "id": "turn-1", "status": "failed", "error": { "message": "failed to build" } }
                }),
            ),
            vec![TerminalActivityEvent::TurnFinished {
                seq: 0,
                ts: String::new(),
                turn_id: "turn-1".into(),
                status: TerminalTurnStatus::Failed,
                error: Some("failed to build".into()),
                duration_ms: None,
            }]
        );
    }

    #[test]
    fn cumulative_output_limit_respects_utf8_boundaries_and_closes_open_blocks_on_turn_end() {
        let mut normalizer = CodexEventNormalizer::new();
        let first_delta = "a".repeat(MAX_ITEM_OUTPUT_BYTES - 3);
        let first = normalizer.normalize_notification(
            "item/fileChange/outputDelta",
            &json!({ "itemId": "file", "delta": first_delta }),
        );
        let second = normalizer.normalize_notification(
            "item/fileChange/outputDelta",
            &json!({ "itemId": "file", "delta": "界界" }),
        );
        assert_eq!(first.len(), 1);
        assert_eq!(second.len(), 1);
        match (&first[0], &second[0]) {
            (
                TerminalActivityEvent::StepOutputDelta {
                    delta: d1,
                    truncated: t1,
                    ..
                },
                TerminalActivityEvent::StepOutputDelta {
                    delta: d2,
                    truncated: t2,
                    ..
                },
            ) => {
                assert_eq!(*t1, None);
                assert_eq!(d2, "界");
                assert_eq!(*t2, Some(true));
                assert_eq!(d1.len() + d2.len(), MAX_ITEM_OUTPUT_BYTES);
            }
            other => panic!("unexpected events: {other:?}"),
        }
        assert!(normalizer
            .normalize_notification(
                "item/fileChange/outputDelta",
                &json!({ "itemId": "file", "delta": "discarded" }),
            )
            .is_empty());

        // Unclosed reasoning + assistant blocks must be closed automatically on turn/completed.
        normalizer.normalize_notification(
            "item/reasoning/textDelta",
            &json!({ "itemId": "r-open", "delta": "thinking" }),
        );
        normalizer.normalize_notification(
            "item/agentMessage/delta",
            &json!({ "itemId": "a-open", "delta": "partial" }),
        );
        let closing = normalizer.normalize_notification(
            "turn/completed",
            &json!({ "turn": { "status": "completed" } }),
        );
        assert_eq!(closing.len(), 3);
        assert!(matches!(
            &closing[0],
            TerminalActivityEvent::ReasoningCompleted { item_id, text: None, .. } if item_id == "r-open"
        ));
        assert!(matches!(
            &closing[1],
            TerminalActivityEvent::AssistantCompleted { item_id, text: None, .. } if item_id == "a-open"
        ));
        assert!(matches!(
            &closing[2],
            TerminalActivityEvent::TurnFinished {
                status: TerminalTurnStatus::Completed,
                ..
            }
        ));
    }

    #[test]
    fn normalize_turns_tracks_in_progress_turn_so_live_notifications_continue_seamlessly() {
        let mut normalizer = CodexEventNormalizer::new();
        let turns = vec![
            json!({
                "id": "turn-1",
                "status": "completed",
                "durationMs": 120,
                "items": [
                    { "type": "userMessage", "content": [{ "type": "text", "text": "older prompt" }] },
                    { "type": "commandExecution", "id": "c1", "command": "echo hi", "exitCode": 0, "durationMs": 12, "aggregatedOutput": "hi" },
                    { "type": "agentMessage", "id": "a1", "text": "older reply" }
                ]
            }),
            json!({
                "id": "turn-2",
                "status": "inProgress",
                "items": [
                    { "type": "userMessage", "content": [{ "type": "text", "text": "active prompt" }] },
                    { "type": "mcpToolCall", "id": "m2", "status": "inProgress", "server": "conflua", "tool": "task_update", "arguments": { "task_seq": 3 } }
                ]
            }),
        ];

        let seeded = normalizer.normalize_turns(&turns);
        assert!(seeded.iter().any(|e| matches!(
            e,
            TerminalActivityEvent::TurnFinished { turn_id, status: TerminalTurnStatus::Completed, .. } if turn_id == "turn-1"
        )));
        assert!(!seeded.iter().any(|e| matches!(
            e,
            TerminalActivityEvent::TurnFinished { turn_id, .. } if turn_id == "turn-2"
        )));

        // Subsequent live notification without explicit turnId attaches to turn-2 and reuses mcp context.
        let mcp_done = normalizer.normalize_notification(
            "item/completed",
            &json!({
                "item": {
                    "type": "mcpToolCall",
                    "id": "m2",
                    "status": "completed",
                    "result": {
                        "content": [{
                            "type": "text",
                            "text": "{\"requestId\":\"req_t\",\"data\":{\"seq\":3,\"status\":\"done\"}}"
                        }]
                    }
                }
            }),
        );
        assert_eq!(mcp_done.len(), 1);
        match &mcp_done[0] {
            TerminalActivityEvent::StepFinished {
                turn_id,
                conflua_summary,
                ..
            } => {
                assert_eq!(turn_id, "turn-2");
                let summary = conflua_summary
                    .as_ref()
                    .expect("merged mcp context summary");
                assert_eq!(summary.action_key, "task_update");
            }
            other => panic!("expected StepFinished for turn-2, got {other:?}"),
        }

        let turn_done = normalizer.normalize_notification(
            "turn/completed",
            &json!({ "turn": { "id": "turn-2", "status": "completed" } }),
        );
        assert_eq!(
            turn_done,
            vec![TerminalActivityEvent::TurnFinished {
                seq: 0,
                ts: String::new(),
                turn_id: "turn-2".into(),
                status: TerminalTurnStatus::Completed,
                error: None,
                duration_ms: None,
            }]
        );
    }

    #[test]
    fn bridge_routes_by_thread_id_prefers_live_over_backfill_and_clears_session() {
        let hub = Arc::new(TerminalHub::default());
        let bridge = CodexTerminalBridge::new(Arc::clone(&hub));

        // Notification using nested `params.thread.id` routes properly.
        bridge.handle_notification(
            "turn/started",
            &json!({ "thread": { "id": "s-live" }, "turn": { "id": "t-live" } }),
        );
        bridge.handle_notification(
            "item/agentMessage/delta",
            &json!({ "threadId": "s-live", "itemId": "m1", "delta": "live" }),
        );

        // Backfill on a session that already has live events must not overwrite them.
        assert!(!bridge.seed_backfill(
            "s-live",
            &[json!({
                "id": "t-old",
                "status": "completed",
                "items": [{ "type": "agentMessage", "id": "a0", "text": "stale" }]
            })],
        ));
        let sub = hub.subscribe_events("s-live").unwrap();
        assert_eq!(sub.initial_events.len(), 2);

        // Clearing session state resets per-session normalizer cleanly.
        bridge.clear_session("s-live");
        bridge.handle_notification(
            "turn/completed",
            &json!({ "threadId": "s-live", "turn": { "id": "t-live", "status": "completed" } }),
        );
        let sub2 = hub.subscribe_events("s-live").unwrap();
        assert!(matches!(
            sub2.initial_events.last(),
            Some(TerminalActivityEvent::TurnFinished { turn_id, .. }) if turn_id == "t-live"
        ));
    }

    #[tokio::test]
    async fn bridge_eof_disconnect_closes_active_turn_and_drives_direct_stream_bridge() {
        use std::time::Duration;
        use tokio::sync::oneshot;

        use crate::codex::rpc::CodexStdioClient;
        use crate::terminal::{DirectStreamBridge, DirectTurnStart, DirectTurnStatus};
        use crate::traits::RuntimeKind;

        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("codex_eof_crash.py");
        std::fs::write(
            &script,
            r#"import json, sys, time
sys.stdout.write(json.dumps({
    "jsonrpc": "2.0",
    "method": "turn/started",
    "params": {"threadId": "th-eof", "turn": {"id": "turn-eof"}}
}) + "\n")
sys.stdout.write(json.dumps({
    "jsonrpc": "2.0",
    "method": "item/agentMessage/delta",
    "params": {"threadId": "th-eof", "turnId": "turn-eof", "itemId": "m1", "delta": "部分内容"}
}) + "\n")
sys.stdout.flush()
time.sleep(0.05)
sys.exit(1)
"#,
        )
        .unwrap();

        let hub = Arc::new(TerminalHub::default());
        let bridge = Arc::new(CodexTerminalBridge::new(Arc::clone(&hub)));
        let direct_bridge = DirectStreamBridge::new();
        let (done_tx, done_rx) = oneshot::channel();
        let done_tx = Arc::new(Mutex::new(Some(done_tx)));
        direct_bridge
            .start_turn(
                &hub,
                DirectTurnStart {
                    channel_id: "ch-eof".into(),
                    session_id: "th-eof".into(),
                    runtime: RuntimeKind::Codex,
                    model: Some("gpt-5".into()),
                    turn_id: None,
                    direct_turn_id: None,
                    started_at: None,
                },
                0,
                Arc::new(|_| {}),
                Arc::new(move |completion| {
                    if let Some(tx) = done_tx.lock().unwrap().take() {
                        let _ = tx.send(completion);
                    }
                }),
            )
            .unwrap();

        let client = CodexStdioClient::spawn_with_close(
            &["python3".into(), script.display().to_string()],
            Duration::from_secs(3),
            None,
            Some(bridge.notification_handler()),
            Some(bridge.close_handler()),
        )
        .await
        .unwrap();

        let completion = tokio::time::timeout(Duration::from_secs(3), done_rx)
            .await
            .expect("EOF must terminate direct stream deterministically")
            .unwrap();
        assert_eq!(completion.status, DirectTurnStatus::Failed);
        assert_eq!(completion.turn_id, "turn-eof");
        assert_eq!(completion.content, "部分内容");
        assert_eq!(completion.error.as_deref(), Some(CODEX_DISCONNECTED_ERROR));
        assert!(direct_bridge.active_snapshot("ch-eof").is_none());

        // Subsequent disconnect call is a no-op because active normalizer state was cleared.
        assert_eq!(bridge.handle_disconnect("duplicate"), 0);
        client.close().await;
    }
}
