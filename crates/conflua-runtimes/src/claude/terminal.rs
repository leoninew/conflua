use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;

use serde_json::Value;

use crate::terminal::{
    build_unified_diff, summarize_conflua_mcp, ConfluaMcpSummary, TerminalActivityEvent,
    TerminalFileAction, TerminalFileChange, TerminalHub, TerminalStepKind, TerminalStepStatus,
    TerminalTurnStatus, MAX_SESSIONS,
};

const MAX_DIFF_BYTES: usize = 16 * 1024;
const FILE_CHANGE_TOOLS: &[&str] = &["Edit", "MultiEdit", "Write", "NotebookEdit"];
const WEB_SEARCH_TOOLS: &[&str] = &["WebSearch", "WebFetch"];
const CANCEL_REASONS: &[&str] = &["aborted_streaming", "interrupted", "cancelled", "canceled"];
const TITLE_HINT_KEYS: &[&str] = &[
    "file_path",
    "notebook_path",
    "pattern",
    "path",
    "description",
    "query",
    "url",
];

fn str_field(map: Option<&serde_json::Map<String, Value>>, key: &str) -> String {
    map.and_then(|m| m.get(key))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string()
}

fn truncate_hint(text: &str, max_chars: usize) -> String {
    let first = text.lines().next().unwrap_or("").trim();
    if first.chars().count() > max_chars {
        let mut out: String = first.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    } else {
        first.to_string()
    }
}

fn extract_prompt(blocks: Option<&Value>) -> (Option<String>, bool) {
    match blocks {
        Some(Value::String(s)) => ((!s.is_empty()).then(|| s.clone()), false),
        Some(Value::Array(items)) => {
            let mut texts = Vec::new();
            let mut has_images = false;
            for item in items {
                let Some(obj) = item.as_object() else {
                    continue;
                };
                let ty = obj
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_lowercase();
                if matches!(ty.as_str(), "text" | "input_text") {
                    if let Some(t) = obj.get("text").and_then(Value::as_str) {
                        if !t.is_empty() {
                            texts.push(t.to_string());
                        }
                    }
                } else if ty.contains("image") {
                    has_images = true;
                }
            }
            let prompt = if texts.is_empty() {
                None
            } else {
                Some(texts.join("\n"))
            };
            (prompt, has_images)
        }
        _ => (None, false),
    }
}

fn classify_claude_tool(
    name: &str,
    tool_input: Option<&Value>,
) -> (
    TerminalStepKind,
    String,
    Option<String>,
    Option<String>,
    Option<ConfluaMcpSummary>,
) {
    let input_obj = tool_input.and_then(Value::as_object);
    if name == "Bash" {
        let cmd = {
            let c = str_field(input_obj, "command");
            if !c.is_empty() {
                c
            } else {
                str_field(input_obj, "description")
            }
        };
        let title = if cmd.is_empty() {
            "Bash".to_string()
        } else {
            cmd
        };
        return (TerminalStepKind::Command, title, None, None, None);
    }
    if FILE_CHANGE_TOOLS.contains(&name) {
        let p = {
            let fp = str_field(input_obj, "file_path");
            if !fp.is_empty() {
                fp
            } else {
                str_field(input_obj, "notebook_path")
            }
        };
        let title = if p.is_empty() {
            name.to_string()
        } else {
            format!("{name} {p}")
        };
        return (TerminalStepKind::FileChange, title, None, None, None);
    }
    if WEB_SEARCH_TOOLS.contains(&name) {
        let hint = {
            let q = str_field(input_obj, "query");
            if !q.is_empty() {
                q
            } else {
                str_field(input_obj, "url")
            }
        };
        let title = if hint.is_empty() {
            name.to_string()
        } else {
            truncate_hint(&hint, 120)
        };
        return (TerminalStepKind::WebSearch, title, None, None, None);
    }
    if let Some(rest) = name.strip_prefix("mcp__") {
        let mut parts = rest.splitn(2, "__");
        let server = parts
            .next()
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let tool = parts
            .next()
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let title = match (server.as_deref(), tool.as_deref()) {
            (Some(s), Some(t)) => format!("{s}.{t}"),
            _ => name.to_string(),
        };
        let summary = summarize_conflua_mcp(
            Some(name),
            server.as_deref(),
            Some(&title),
            tool_input,
            None,
            None,
        );
        return (TerminalStepKind::Mcp, title, server, tool, summary);
    }

    let mut hint = String::new();
    for key in TITLE_HINT_KEYS {
        let cand = str_field(input_obj, key);
        if !cand.is_empty() {
            hint = truncate_hint(&cand, 120);
            break;
        }
    }
    let title = if hint.is_empty() {
        name.to_string()
    } else {
        format!("{name} {hint}")
    };
    (
        TerminalStepKind::Tool,
        title,
        None,
        Some(name.to_string()),
        None,
    )
}

fn extract_tool_result_text(content: Option<&Value>) -> Option<String> {
    match content? {
        Value::String(s) => (!s.is_empty()).then(|| s.clone()),
        Value::Array(items) => {
            let mut parts = Vec::new();
            for block in items {
                match block {
                    Value::String(s) if !s.is_empty() => parts.push(s.clone()),
                    Value::Object(obj) => {
                        if obj.get("type").and_then(Value::as_str) == Some("text") {
                            if let Some(t) = obj.get("text").and_then(Value::as_str) {
                                if !t.is_empty() {
                                    parts.push(t.to_string());
                                }
                            }
                        } else {
                            parts.push(block.to_string());
                        }
                    }
                    _ => {}
                }
            }
            (!parts.is_empty()).then(|| parts.join("\n"))
        }
        Value::Object(_) => Some(content.unwrap().to_string()),
        other => Some(other.to_string()),
    }
}

fn build_diff_preview(path: &str, old_text: &str, new_text: &str, budget: usize) -> Option<String> {
    build_unified_diff(path, Some(old_text), Some(new_text), budget).0
}

fn build_files_from_tool(name: &str, tool_input: Option<&Value>) -> Vec<TerminalFileChange> {
    if !FILE_CHANGE_TOOLS.contains(&name) {
        return Vec::new();
    }
    let Some(obj) = tool_input.and_then(Value::as_object) else {
        return Vec::new();
    };
    let path = {
        let fp = str_field(Some(obj), "file_path");
        if !fp.is_empty() {
            fp
        } else {
            str_field(Some(obj), "notebook_path")
        }
    };
    if path.is_empty() {
        return Vec::new();
    }
    match name {
        "Edit" => {
            let old_s = obj.get("old_string").and_then(Value::as_str).unwrap_or("");
            let new_s = obj.get("new_string").and_then(Value::as_str).unwrap_or("");
            let action = if old_s.is_empty() && !new_s.is_empty() {
                TerminalFileAction::Add
            } else {
                TerminalFileAction::Update
            };
            vec![TerminalFileChange {
                path: path.clone(),
                action,
                diff: build_diff_preview(&path, old_s, new_s, MAX_DIFF_BYTES),
            }]
        }
        "Write" => {
            let content = obj.get("content").and_then(Value::as_str).unwrap_or("");
            vec![TerminalFileChange {
                path: path.clone(),
                action: TerminalFileAction::Add,
                diff: (!content.is_empty())
                    .then(|| build_diff_preview(&path, "", content, MAX_DIFF_BYTES))
                    .flatten(),
            }]
        }
        "MultiEdit" => {
            let mut diffs = Vec::new();
            let mut remaining = MAX_DIFF_BYTES;
            if let Some(edits) = obj.get("edits").and_then(Value::as_array) {
                for edit in edits.iter().take(32) {
                    if remaining == 0 {
                        break;
                    }
                    let Some(e_obj) = edit.as_object() else {
                        continue;
                    };
                    let old_s = e_obj
                        .get("old_string")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let new_s = e_obj
                        .get("new_string")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if let Some(part) = build_diff_preview(&path, old_s, new_s, remaining) {
                        remaining = remaining.saturating_sub(part.len());
                        diffs.push(part);
                    }
                }
            }
            vec![TerminalFileChange {
                path,
                action: TerminalFileAction::Update,
                diff: (!diffs.is_empty()).then(|| diffs.join("\n")),
            }]
        }
        _ => vec![TerminalFileChange {
            path,
            action: TerminalFileAction::Update,
            diff: None,
        }],
    }
}

struct ActiveTool {
    name: String,
    kind: TerminalStepKind,
    title: String,
    server: Option<String>,
    input: Option<Value>,
}

#[derive(Default)]
struct SessionState {
    turn_id: Option<String>,
    turn_counter: u64,
    item_counter: u64,
    blocks_by_index: HashMap<i64, (&'static str, String)>,
    open_reasoning: Vec<String>,
    open_assistant: Vec<String>,
    streamed_text_in_turn: bool,
    emitted_tool_ids: HashSet<String>,
    active_tool_order: Vec<String>,
    active_tools: HashMap<String, ActiveTool>,
}

impl SessionState {
    fn ensure_turn_id(&mut self) -> String {
        if let Some(ref tid) = self.turn_id {
            return tid.clone();
        }
        self.turn_counter += 1;
        let tid = format!("claude-turn-{}", self.turn_counter);
        self.turn_id = Some(tid.clone());
        tid
    }

    fn next_item_id(&mut self, prefix: &str) -> String {
        self.item_counter += 1;
        let tid = self.ensure_turn_id();
        format!("{tid}-{prefix}-{}", self.item_counter)
    }

    fn close_reasoning(&mut self) -> Vec<TerminalActivityEvent> {
        if self.open_reasoning.is_empty() {
            return Vec::new();
        }
        let turn_id = self.ensure_turn_id();
        self.open_reasoning
            .drain(..)
            .map(|item_id| TerminalActivityEvent::ReasoningCompleted {
                seq: 0,
                ts: String::new(),
                turn_id: turn_id.clone(),
                item_id,
                text: None,
            })
            .collect()
    }

    fn close_assistant(&mut self) -> Vec<TerminalActivityEvent> {
        if self.open_assistant.is_empty() {
            return Vec::new();
        }
        let turn_id = self.ensure_turn_id();
        self.open_assistant
            .drain(..)
            .map(|item_id| TerminalActivityEvent::AssistantCompleted {
                seq: 0,
                ts: String::new(),
                turn_id: turn_id.clone(),
                item_id,
                text: None,
            })
            .collect()
    }

    fn close_open_streams(&mut self) -> Vec<TerminalActivityEvent> {
        let mut out = self.close_reasoning();
        out.extend(self.close_assistant());
        out
    }

    fn close_active_tools(
        &mut self,
        status: TerminalStepStatus,
        error: Option<&str>,
    ) -> Vec<TerminalActivityEvent> {
        if self.active_tool_order.is_empty() {
            self.active_tools.clear();
            return Vec::new();
        }
        let turn_id = self.ensure_turn_id();
        let ids = std::mem::take(&mut self.active_tool_order);
        let mut out = Vec::with_capacity(ids.len());
        for item_id in ids {
            let Some(active) = self.active_tools.remove(&item_id) else {
                continue;
            };
            out.push(TerminalActivityEvent::StepFinished {
                seq: 0,
                ts: String::new(),
                turn_id: turn_id.clone(),
                item_id,
                kind: active.kind,
                status,
                title: None,
                exit_code: None,
                duration_ms: None,
                output: None,
                truncated: None,
                error: (status == TerminalStepStatus::Failed)
                    .then(|| error.unwrap_or("tool error").to_string()),
                files: None,
                conflua_summary: None,
            });
        }
        self.active_tools.clear();
        out
    }

    fn clear_turn(&mut self) {
        self.blocks_by_index.clear();
        self.open_reasoning.clear();
        self.open_assistant.clear();
        self.streamed_text_in_turn = false;
        self.emitted_tool_ids.clear();
        self.active_tool_order.clear();
        self.active_tools.clear();
    }
}

fn extract_result_error(data: &Value, reason: &str) -> String {
    if let Some(msg) = data
        .get("error")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return msg.to_string();
    }
    if let Some(msg) = data
        .get("result")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return msg.to_string();
    }
    if let Some(msg) = data
        .get("errors")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .find(|s| !s.is_empty())
        })
    {
        return msg.to_string();
    }
    let trimmed_reason = reason.trim();
    if !trimmed_reason.is_empty() {
        return trimmed_reason.to_string();
    }
    "error".to_string()
}

struct NormalizerInner {
    max_sessions: usize,
    sessions: HashMap<String, SessionState>,
    order: VecDeque<String>,
}

impl NormalizerInner {
    fn get_state(&mut self, session_id: &str) -> &mut SessionState {
        if !self.sessions.contains_key(session_id) {
            self.sessions
                .insert(session_id.to_string(), SessionState::default());
        }
        if let Some(pos) = self.order.iter().position(|id| id == session_id) {
            self.order.remove(pos);
        }
        self.order.push_back(session_id.to_string());
        while self.order.len() > self.max_sessions {
            if let Some(oldest) = self.order.pop_front() {
                self.sessions.remove(&oldest);
            }
        }
        self.sessions.get_mut(session_id).expect("inserted")
    }
}

/// Translates Claude Code stream-json frames into normalized `TerminalActivityEvent`s.
pub struct ClaudeEventNormalizer {
    hub: TerminalHub,
    inner: Mutex<NormalizerInner>,
}

impl ClaudeEventNormalizer {
    pub fn new(hub: TerminalHub) -> Self {
        Self::with_max_sessions(hub, MAX_SESSIONS)
    }

    pub fn with_max_sessions(hub: TerminalHub, max_sessions: usize) -> Self {
        Self {
            hub,
            inner: Mutex::new(NormalizerInner {
                max_sessions: max_sessions.max(1),
                sessions: HashMap::new(),
                order: VecDeque::new(),
            }),
        }
    }

    /// Build the canonical Claude stream-json error `"result"` frame used for synthetic
    /// submission failures and unexpected subprocess disconnects.
    pub fn build_error_result_frame(error: &str, duration_ms: Option<i64>) -> Value {
        let mut map = serde_json::Map::new();
        map.insert("type".to_string(), Value::String("result".to_string()));
        map.insert("is_error".to_string(), Value::Bool(true));
        map.insert(
            "subtype".to_string(),
            Value::String("error_during_execution".to_string()),
        );
        map.insert("result".to_string(), Value::String(error.to_string()));
        if let Some(ms) = duration_ms {
            map.insert("duration_ms".to_string(), Value::from(ms));
        }
        Value::Object(map)
    }

    /// Return whether the given session currently has an unclosed `claude-turn-N` turn.
    pub fn has_active_turn(&self, session_id: &str) -> bool {
        self.inner
            .lock()
            .ok()
            .and_then(|inner| inner.sessions.get(session_id).map(|s| s.turn_id.is_some()))
            .unwrap_or(false)
    }

    /// Close all open reasoning/assistant/tool streams and finish the active `claude-turn-N`
    /// as `Failed` without publishing to the hub. Returns an empty `Vec` when no turn is active
    /// so callers never fabricate orphan turns.
    pub fn finish_active_turn_with_error(
        &self,
        session_id: &str,
        error: &str,
    ) -> Vec<TerminalActivityEvent> {
        let frame = Self::build_error_result_frame(error, None);
        self.normalize_event(session_id, "result", &frame)
    }

    /// Normalize a canonical error `"result"` for an active turn and append the resulting closing
    /// events to the attached `TerminalHub`. Returns `true` if an active turn was closed.
    pub fn handle_active_turn_error(
        &self,
        session_id: &str,
        error: &str,
        duration_ms: Option<i64>,
    ) -> bool {
        let frame = Self::build_error_result_frame(error, duration_ms);
        let events = self.normalize_event(session_id, "result", &frame);
        if events.is_empty() {
            return false;
        }
        self.hub.append_events(session_id, events);
        true
    }

    pub fn handle_event(&self, session_id: &str, event: &str, data: &Value) {
        let events = self.normalize_event(session_id, event, data);
        if !events.is_empty() {
            self.hub.append_events(session_id, events);
        }
    }

    pub fn normalize_event(
        &self,
        session_id: &str,
        event: &str,
        data: &Value,
    ) -> Vec<TerminalActivityEvent> {
        let Ok(mut inner) = self.inner.lock() else {
            return Vec::new();
        };
        let state = inner.get_state(session_id);
        match event {
            "prompt_submitted" => {
                let mut events = state.close_open_streams();
                events.extend(
                    state.close_active_tools(TerminalStepStatus::Failed, Some("interrupted")),
                );
                state.clear_turn();
                state.turn_counter += 1;
                let tid = format!("claude-turn-{}", state.turn_counter);
                state.turn_id = Some(tid.clone());
                let (prompt, has_images) = extract_prompt(data.get("prompt"));
                events.push(TerminalActivityEvent::TurnStarted {
                    seq: 0,
                    ts: String::new(),
                    turn_id: tid,
                    prompt,
                    has_images: has_images.then_some(true),
                });
                events
            }
            "stream_event" => normalize_stream_event(state, data),
            "assistant" => normalize_assistant(state, data),
            "user" => normalize_user(state, data),
            "result" => {
                let Some(turn_id) = state.turn_id.clone() else {
                    state.clear_turn();
                    return Vec::new();
                };
                let mut events = state.close_open_streams();
                let is_error = data
                    .get("is_error")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let reason = data
                    .get("terminal_reason")
                    .or_else(|| data.get("subtype"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let duration_ms = data.get("duration_ms").and_then(Value::as_i64);
                let (status, error) = if is_error {
                    (
                        TerminalTurnStatus::Failed,
                        Some(extract_result_error(data, reason)),
                    )
                } else if CANCEL_REASONS.contains(&reason) {
                    (TerminalTurnStatus::Cancelled, None)
                } else {
                    (TerminalTurnStatus::Completed, None)
                };
                match status {
                    TerminalTurnStatus::Failed => {
                        events.extend(
                            state.close_active_tools(TerminalStepStatus::Failed, error.as_deref()),
                        );
                    }
                    TerminalTurnStatus::Cancelled => {
                        events.extend(
                            state.close_active_tools(TerminalStepStatus::Failed, Some("cancelled")),
                        );
                    }
                    TerminalTurnStatus::Completed => {}
                }
                events.push(TerminalActivityEvent::TurnFinished {
                    seq: 0,
                    ts: String::new(),
                    turn_id,
                    status,
                    error,
                    duration_ms,
                });
                state.clear_turn();
                state.turn_id = None;
                events
            }
            _ => Vec::new(),
        }
    }
}

fn resolve_stream_item_id(
    state: &mut SessionState,
    index: Option<i64>,
    expected_kind: &'static str,
    is_reasoning: bool,
    prefix: &str,
) -> String {
    if let Some(idx) = index {
        if let Some((kind, existing_id)) = state.blocks_by_index.get(&idx) {
            if *kind == expected_kind {
                let id = existing_id.clone();
                let list = if is_reasoning {
                    &mut state.open_reasoning
                } else {
                    &mut state.open_assistant
                };
                if !list.contains(&id) {
                    list.push(id.clone());
                }
                return id;
            }
        }
        let item_id = state.next_item_id(prefix);
        state
            .blocks_by_index
            .insert(idx, (expected_kind, item_id.clone()));
        if is_reasoning {
            state.open_reasoning.push(item_id.clone());
        } else {
            state.open_assistant.push(item_id.clone());
        }
        return item_id;
    }
    if is_reasoning {
        if let Some(last) = state.open_reasoning.last() {
            return last.clone();
        }
        let id = state.next_item_id(prefix);
        state.open_reasoning.push(id.clone());
        id
    } else {
        if let Some(last) = state.open_assistant.last() {
            return last.clone();
        }
        let id = state.next_item_id(prefix);
        state.open_assistant.push(id.clone());
        id
    }
}

fn normalize_stream_event(state: &mut SessionState, data: &Value) -> Vec<TerminalActivityEvent> {
    let Some(stream) = data.get("event").and_then(Value::as_object) else {
        return Vec::new();
    };
    let turn_id = state.ensure_turn_id();
    let stream_type = stream.get("type").and_then(Value::as_str).unwrap_or("");
    let index = stream.get("index").and_then(Value::as_i64);

    if stream_type == "content_block_start" {
        let Some(block) = stream.get("content_block").and_then(Value::as_object) else {
            return Vec::new();
        };
        let block_type = block.get("type").and_then(Value::as_str).unwrap_or("");
        if block_type == "thinking" {
            let item_id = state.next_item_id("reason");
            if let Some(idx) = index {
                state
                    .blocks_by_index
                    .insert(idx, ("thinking", item_id.clone()));
            }
            state.open_reasoning.push(item_id);
            return Vec::new();
        }
        if block_type == "text" {
            let events = state.close_reasoning();
            let item_id = state.next_item_id("msg");
            if let Some(idx) = index {
                state.blocks_by_index.insert(idx, ("text", item_id.clone()));
            }
            state.open_assistant.push(item_id);
            return events;
        }
        if block_type == "tool_use" {
            let events = state.close_reasoning();
            let tool_id = block
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| state.next_item_id("tool"));
            if let Some(idx) = index {
                state.blocks_by_index.insert(idx, ("tool_use", tool_id));
            }
            return events;
        }
        return Vec::new();
    }

    if stream_type == "content_block_stop" {
        if let Some(idx) = index {
            if let Some((kind, item_id)) = state.blocks_by_index.remove(&idx) {
                if kind == "thinking" {
                    if let Some(pos) = state.open_reasoning.iter().position(|id| id == &item_id) {
                        state.open_reasoning.remove(pos);
                        return vec![TerminalActivityEvent::ReasoningCompleted {
                            seq: 0,
                            ts: String::new(),
                            turn_id,
                            item_id,
                            text: None,
                        }];
                    }
                } else if kind == "text" {
                    if let Some(pos) = state.open_assistant.iter().position(|id| id == &item_id) {
                        state.open_assistant.remove(pos);
                        return vec![TerminalActivityEvent::AssistantCompleted {
                            seq: 0,
                            ts: String::new(),
                            turn_id,
                            item_id,
                            text: None,
                        }];
                    }
                }
            }
            return Vec::new();
        }
        return state.close_open_streams();
    }

    let Some(delta) = stream.get("delta").and_then(Value::as_object) else {
        return Vec::new();
    };
    let delta_type = delta.get("type").and_then(Value::as_str).unwrap_or("");
    if delta_type == "thinking_delta" {
        let Some(text) = delta
            .get("thinking")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            return Vec::new();
        };
        let item_id = resolve_stream_item_id(state, index, "thinking", true, "reason");
        return vec![TerminalActivityEvent::ReasoningDelta {
            seq: 0,
            ts: String::new(),
            turn_id,
            item_id,
            delta: text.to_string(),
        }];
    }
    if delta_type == "text_delta" {
        let Some(text) = delta
            .get("text")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            return Vec::new();
        };
        let mut events = state.close_reasoning();
        let item_id = resolve_stream_item_id(state, index, "text", false, "msg");
        state.streamed_text_in_turn = true;
        events.push(TerminalActivityEvent::AssistantDelta {
            seq: 0,
            ts: String::new(),
            turn_id,
            item_id,
            delta: text.to_string(),
        });
        return events;
    }
    Vec::new()
}

fn normalize_assistant(state: &mut SessionState, data: &Value) -> Vec<TerminalActivityEvent> {
    let Some(content) = data
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let turn_id = state.ensure_turn_id();
    let mut events = state.close_reasoning();
    if state.streamed_text_in_turn {
        events.extend(state.close_assistant());
    }

    for block in content {
        let Some(obj) = block.as_object() else {
            continue;
        };
        match obj.get("type").and_then(Value::as_str) {
            Some("tool_use") => {
                let tool_id = obj
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| state.next_item_id("tool"));
                if !state.emitted_tool_ids.insert(tool_id.clone()) {
                    continue;
                }
                let name = obj
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("tool")
                    .to_string();
                let tool_input = obj.get("input");
                let (kind, title, server, tool_name, summary) =
                    classify_claude_tool(&name, tool_input);
                state.active_tool_order.push(tool_id.clone());
                state.active_tools.insert(
                    tool_id.clone(),
                    ActiveTool {
                        name,
                        kind,
                        title: title.clone(),
                        server: server.clone(),
                        input: tool_input.cloned(),
                    },
                );
                events.push(TerminalActivityEvent::StepStarted {
                    seq: 0,
                    ts: String::new(),
                    turn_id: turn_id.clone(),
                    item_id: tool_id,
                    kind,
                    title,
                    server,
                    tool: tool_name,
                    input: tool_input.cloned(),
                    conflua_summary: summary,
                });
            }
            Some("text") if !state.streamed_text_in_turn => {
                if let Some(text) = obj
                    .get("text")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    let item_id = state.next_item_id("msg");
                    events.push(TerminalActivityEvent::AssistantCompleted {
                        seq: 0,
                        ts: String::new(),
                        turn_id: turn_id.clone(),
                        item_id,
                        text: Some(text.to_string()),
                    });
                }
            }
            _ => {}
        }
    }
    state.streamed_text_in_turn = false;
    events
}

fn normalize_user(state: &mut SessionState, data: &Value) -> Vec<TerminalActivityEvent> {
    let Some(content) = data
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let turn_id = state.ensure_turn_id();
    let mut events = Vec::new();
    for block in content {
        let Some(obj) = block.as_object() else {
            continue;
        };
        if obj.get("type").and_then(Value::as_str) != Some("tool_result") {
            continue;
        }
        let tool_use_id = obj.get("tool_use_id").and_then(Value::as_str).unwrap_or("");
        let cached = if !tool_use_id.is_empty() {
            state.active_tool_order.retain(|id| id != tool_use_id);
            state.active_tools.remove(tool_use_id)
        } else {
            None
        };
        let item_id = if !tool_use_id.is_empty() {
            tool_use_id.to_string()
        } else {
            state.next_item_id("tool")
        };
        let is_error = obj
            .get("is_error")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let raw_content = obj.get("content");
        let output_text = extract_tool_result_text(raw_content);
        let mut kind = cached
            .as_ref()
            .map(|c| c.kind)
            .unwrap_or(TerminalStepKind::Tool);
        let files = cached
            .as_ref()
            .map(|c| build_files_from_tool(&c.name, c.input.as_ref()))
            .filter(|list| !list.is_empty());
        let err_val = if is_error {
            output_text.as_deref().map(|t| Value::String(t.to_string()))
        } else {
            None
        };
        let summary = summarize_conflua_mcp(
            cached.as_ref().map(|c| c.name.as_str()),
            cached.as_ref().and_then(|c| c.server.as_deref()),
            cached.as_ref().map(|c| c.title.as_str()),
            cached.as_ref().and_then(|c| c.input.as_ref()),
            raw_content,
            err_val.as_ref(),
        );
        if summary.is_some() {
            kind = TerminalStepKind::Mcp;
        }
        events.push(TerminalActivityEvent::StepFinished {
            seq: 0,
            ts: String::new(),
            turn_id: turn_id.clone(),
            item_id,
            kind,
            status: if is_error {
                TerminalStepStatus::Failed
            } else {
                TerminalStepStatus::Completed
            },
            title: cached.is_none().then(|| "tool".to_string()),
            exit_code: None,
            duration_ms: None,
            output: output_text.clone(),
            truncated: None,
            error: is_error.then(|| output_text.unwrap_or_else(|| "tool error".to_string())),
            files,
            conflua_summary: summary,
        });
    }
    events
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn event_turn_id(ev: &TerminalActivityEvent) -> Option<&str> {
        match ev {
            TerminalActivityEvent::TurnStarted { turn_id, .. }
            | TerminalActivityEvent::TurnFinished { turn_id, .. }
            | TerminalActivityEvent::ReasoningDelta { turn_id, .. }
            | TerminalActivityEvent::ReasoningCompleted { turn_id, .. }
            | TerminalActivityEvent::StepStarted { turn_id, .. }
            | TerminalActivityEvent::StepOutputDelta { turn_id, .. }
            | TerminalActivityEvent::StepFinished { turn_id, .. }
            | TerminalActivityEvent::PlanUpdated { turn_id, .. }
            | TerminalActivityEvent::AssistantDelta { turn_id, .. }
            | TerminalActivityEvent::AssistantCompleted { turn_id, .. } => Some(turn_id.as_str()),
            TerminalActivityEvent::Error { turn_id, .. } => turn_id.as_deref(),
        }
    }

    #[test]
    fn normal_flow_keeps_all_events_under_single_claude_turn_id() {
        let hub = TerminalHub::default();
        let normalizer = ClaudeEventNormalizer::new(hub.clone());
        let sid = "claude-normal";

        assert!(!normalizer.has_active_turn(sid));
        normalizer.handle_event(
            sid,
            "prompt_submitted",
            &json!({ "prompt": [{ "type": "text", "text": "run cargo test" }] }),
        );
        assert!(normalizer.has_active_turn(sid));

        normalizer.handle_event(
            sid,
            "stream_event",
            &json!({ "event": { "type": "content_block_start", "index": 0, "content_block": { "type": "thinking" } } }),
        );
        normalizer.handle_event(
            sid,
            "stream_event",
            &json!({ "event": { "type": "content_block_delta", "index": 0, "delta": { "type": "thinking_delta", "thinking": "checking crate" } } }),
        );
        normalizer.handle_event(
            sid,
            "stream_event",
            &json!({ "event": { "type": "content_block_stop", "index": 0 } }),
        );
        normalizer.handle_event(
            sid,
            "assistant",
            &json!({
                "message": {
                    "content": [
                        { "type": "tool_use", "id": "tu-1", "name": "Bash", "input": { "command": "cargo test" } }
                    ]
                }
            }),
        );
        normalizer.handle_event(
            sid,
            "user",
            &json!({
                "message": {
                    "content": [
                        { "type": "tool_result", "tool_use_id": "tu-1", "content": "ok", "is_error": false }
                    ]
                }
            }),
        );
        normalizer.handle_event(
            sid,
            "stream_event",
            &json!({ "event": { "type": "content_block_start", "index": 1, "content_block": { "type": "text" } } }),
        );
        normalizer.handle_event(
            sid,
            "stream_event",
            &json!({ "event": { "type": "content_block_delta", "index": 1, "delta": { "type": "text_delta", "text": "All passed." } } }),
        );
        normalizer.handle_event(
            sid,
            "stream_event",
            &json!({ "event": { "type": "content_block_stop", "index": 1 } }),
        );
        normalizer.handle_event(
            sid,
            "result",
            &json!({ "is_error": false, "subtype": "success", "duration_ms": 120 }),
        );
        assert!(!normalizer.has_active_turn(sid));

        let sub = hub.subscribe_events(sid).unwrap();
        let events = &sub.initial_events;
        assert!(!events.is_empty());
        assert!(events
            .iter()
            .all(|ev| event_turn_id(ev) == Some("claude-turn-1")));
        assert!(matches!(
            events.first(),
            Some(TerminalActivityEvent::TurnStarted { turn_id, .. }) if turn_id == "claude-turn-1"
        ));
        assert!(matches!(
            events.last(),
            Some(TerminalActivityEvent::TurnFinished {
                turn_id,
                status: TerminalTurnStatus::Completed,
                error: None,
                duration_ms: Some(120),
                ..
            }) if turn_id == "claude-turn-1"
        ));
    }

    #[test]
    fn error_result_closes_open_reasoning_assistant_and_tools_with_result_message() {
        let hub = TerminalHub::default();
        let normalizer = ClaudeEventNormalizer::new(hub.clone());
        let sid = "claude-error";

        normalizer.handle_event(
            sid,
            "prompt_submitted",
            &json!({ "prompt": [{ "type": "text", "text": "deploy" }] }),
        );
        normalizer.handle_event(
            sid,
            "stream_event",
            &json!({ "event": { "type": "content_block_start", "index": 0, "content_block": { "type": "thinking" } } }),
        );
        normalizer.handle_event(
            sid,
            "stream_event",
            &json!({ "event": { "type": "content_block_delta", "index": 0, "delta": { "type": "thinking_delta", "thinking": "planning..." } } }),
        );
        // Open tool_use without receiving tool_result
        normalizer.handle_event(
            sid,
            "assistant",
            &json!({
                "message": {
                    "content": [
                        { "type": "tool_use", "id": "tu-hang", "name": "Bash", "input": { "command": "sleep 60" } }
                    ]
                }
            }),
        );
        // Open thinking + text streams left unclosed before error result arrives
        normalizer.handle_event(
            sid,
            "stream_event",
            &json!({ "event": { "type": "content_block_start", "index": 1, "content_block": { "type": "thinking" } } }),
        );
        normalizer.handle_event(
            sid,
            "stream_event",
            &json!({ "event": { "type": "content_block_delta", "index": 1, "delta": { "type": "thinking_delta", "thinking": "waiting" } } }),
        );
        normalizer.handle_event(
            sid,
            "stream_event",
            &json!({ "event": { "type": "content_block_start", "index": 2, "content_block": { "type": "text" } } }),
        );
        normalizer.handle_event(
            sid,
            "stream_event",
            &json!({ "event": { "type": "content_block_delta", "index": 2, "delta": { "type": "text_delta", "text": "partial reply" } } }),
        );

        let err_frame = json!({
            "type": "result",
            "is_error": true,
            "subtype": "error_during_execution",
            "result": "Claude Code 会话已断开",
            "duration_ms": 345,
        });
        normalizer.handle_event(sid, "result", &err_frame);
        assert!(!normalizer.has_active_turn(sid));

        let sub = hub.subscribe_events(sid).unwrap();
        let events = &sub.initial_events;
        assert!(events
            .iter()
            .all(|ev| event_turn_id(ev) == Some("claude-turn-1")));

        // Every started reasoning/assistant/tool item has a matching completion event.
        assert!(events
            .iter()
            .any(|ev| matches!(ev, TerminalActivityEvent::AssistantCompleted { .. })));
        assert!(events.iter().any(|ev| matches!(
            ev,
            TerminalActivityEvent::StepFinished {
                item_id,
                kind: TerminalStepKind::Command,
                status: TerminalStepStatus::Failed,
                error: Some(msg),
                ..
            } if item_id == "tu-hang" && msg == "Claude Code 会话已断开"
        )));
        assert!(matches!(
            events.last(),
            Some(TerminalActivityEvent::TurnFinished {
                turn_id,
                status: TerminalTurnStatus::Failed,
                error: Some(msg),
                duration_ms: Some(345),
                ..
            }) if turn_id == "claude-turn-1" && msg == "Claude Code 会话已断开"
        ));
    }

    #[test]
    fn error_result_without_active_turn_is_ignored_and_finish_helper_is_idempotent() {
        let hub = TerminalHub::default();
        let normalizer = ClaudeEventNormalizer::new(hub.clone());
        let sid = "claude-idle";

        // No active turn yet: neither raw error result nor helper fabricates an orphan turn.
        assert!(normalizer
            .normalize_event(
                sid,
                "result",
                &ClaudeEventNormalizer::build_error_result_frame("stale error", None),
            )
            .is_empty());
        assert!(normalizer
            .finish_active_turn_with_error(sid, "stale error")
            .is_empty());
        assert!(!normalizer.handle_active_turn_error(sid, "stale error", None));
        assert!(!hub.has_buffer(sid));

        // First real turn still starts cleanly at claude-turn-1.
        normalizer.handle_event(
            sid,
            "prompt_submitted",
            &json!({ "prompt": [{ "type": "text", "text": "hello" }] }),
        );
        assert!(normalizer.has_active_turn(sid));
        assert!(normalizer.handle_active_turn_error(sid, "stream broken", Some(17)));
        assert!(!normalizer.has_active_turn(sid));

        // Second call is an idempotent no-op and produces no claude-turn-2.
        assert!(!normalizer.handle_active_turn_error(sid, "duplicate", None));
        assert!(normalizer
            .finish_active_turn_with_error(sid, "duplicate")
            .is_empty());

        let sub = hub.subscribe_events(sid).unwrap();
        let events = &sub.initial_events;
        assert_eq!(events.len(), 2);
        assert!(matches!(
            &events[0],
            TerminalActivityEvent::TurnStarted { turn_id, .. } if turn_id == "claude-turn-1"
        ));
        assert!(matches!(
            &events[1],
            TerminalActivityEvent::TurnFinished {
                turn_id,
                status: TerminalTurnStatus::Failed,
                error: Some(msg),
                duration_ms: Some(17),
                ..
            } if turn_id == "claude-turn-1" && msg == "stream broken"
        ));
    }

    #[test]
    fn edit_and_write_tools_emit_standard_unified_diff_hunks() {
        let hub = TerminalHub::default();
        let normalizer = ClaudeEventNormalizer::new(hub.clone());
        let sid = "claude-diff";

        normalizer.handle_event(sid, "prompt_submitted", &json!({ "prompt": "edit file" }));
        normalizer.handle_event(
            sid,
            "assistant",
            &json!({
                "message": {
                    "content": [
                        {
                            "type": "tool_use",
                            "id": "tu-edit",
                            "name": "Edit",
                            "input": {
                                "file_path": "src/lib.rs",
                                "old_string": "line1\nline2\nold_val\nline4\nline5",
                                "new_string": "line1\nline2\nnew_val\nline4\nline5"
                            }
                        }
                    ]
                }
            }),
        );
        normalizer.handle_event(
            sid,
            "user",
            &json!({
                "message": {
                    "content": [
                        { "type": "tool_result", "tool_use_id": "tu-edit", "content": "ok", "is_error": false }
                    ]
                }
            }),
        );

        let sub = hub.subscribe_events(sid).unwrap();
        let finished = sub.initial_events.iter().find_map(|ev| match ev {
            TerminalActivityEvent::StepFinished {
                item_id,
                files: Some(files),
                ..
            } if item_id == "tu-edit" => Some(files),
            _ => None,
        });
        let files = finished.expect("expected step_finished with files");
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "src/lib.rs");
        assert_eq!(files[0].action, TerminalFileAction::Update);
        let diff = files[0].diff.as_deref().expect("unified diff");
        assert!(diff.contains("--- a/src/lib.rs"));
        assert!(diff.contains("+++ b/src/lib.rs"));
        assert!(diff.contains("@@ -1,5 +1,5 @@"), "got diff:\n{diff}");
        assert!(diff.contains("-old_val"));
        assert!(diff.contains("+new_val"));
    }
}
