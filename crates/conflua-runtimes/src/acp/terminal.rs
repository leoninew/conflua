use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};

use regex::Regex;
use serde_json::Value;

use crate::acp::adapter::AcpTerminalEventHandler;
use crate::terminal::{
    bound_utf8_text, summarize_conflua_mcp, ConfluaMcpSummary, TerminalActivityEvent,
    TerminalFileAction, TerminalFileChange, TerminalHub, TerminalPlanEntry, TerminalPlanStatus,
    TerminalStepKind, TerminalStepStatus, TerminalStepStream, TerminalTurnStatus, MAX_PLAN_ENTRIES,
    MAX_SESSIONS, MAX_STEP_DIFF_BYTES, MAX_STEP_FILES, MAX_STEP_OUTPUT_BYTES,
};

const MAX_TOOL_OUTPUT_BYTES: usize = MAX_STEP_OUTPUT_BYTES;
const MAX_DIFF_BYTES: usize = MAX_STEP_DIFF_BYTES;
const MAX_LCS_CELLS: usize = 200_000;
const DIFF_CONTEXT_LINES: usize = 2;

fn mcp_title_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)^(?:mcp__([A-Za-z0-9_-]+)__([A-Za-z0-9_.-]+)|mcp\s+tool\s+([A-Za-z0-9_.-]+)|([A-Za-z0-9_-]+)[.:]([A-Za-z][A-Za-z0-9_]*))$",
        )
        .expect("valid ACP MCP title regex")
    })
}

fn text_value(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .unwrap_or_default()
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
                let block_type = text_value(obj.get("type")).to_ascii_lowercase();
                if matches!(block_type.as_str(), "text" | "input_text") {
                    let text = text_value(obj.get("text"));
                    if !text.is_empty() {
                        texts.push(text);
                    }
                } else if block_type.contains("image") {
                    has_images = true;
                }
            }
            let prompt = (!texts.is_empty()).then(|| texts.join("\n"));
            (prompt, has_images)
        }
        _ => (None, false),
    }
}

fn normalize_plan_status(raw: Option<&Value>) -> TerminalPlanStatus {
    match text_value(raw).trim().to_ascii_lowercase().as_str() {
        "completed" | "done" => TerminalPlanStatus::Completed,
        "in_progress" | "inprogress" | "running" | "active" => TerminalPlanStatus::InProgress,
        _ => TerminalPlanStatus::Pending,
    }
}

fn is_cancelled_token(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "cancelled" | "canceled" | "interrupted" | "aborted"
    )
}

fn is_failed_token(raw: &str) -> bool {
    matches!(raw.trim().to_ascii_lowercase().as_str(), "failed" | "error")
}

fn normalize_turn_status(
    raw_status: Option<&Value>,
    raw_stop_reason: Option<&Value>,
    cancelled_flag: Option<bool>,
    has_error: bool,
) -> TerminalTurnStatus {
    let status = text_value(raw_status);
    let stop_reason = text_value(raw_stop_reason);
    if is_cancelled_token(&status)
        || cancelled_flag == Some(true)
        || is_cancelled_token(&stop_reason)
    {
        return TerminalTurnStatus::Cancelled;
    }
    if is_failed_token(&status)
        || is_failed_token(&stop_reason)
        || (status.trim().is_empty() && has_error)
    {
        return TerminalTurnStatus::Failed;
    }
    TerminalTurnStatus::Completed
}

#[derive(Clone, Copy)]
enum DiffOp<'a> {
    Equal(&'a str),
    Delete(&'a str),
    Insert(&'a str),
}

fn compute_diff_ops<'a>(old_lines: &[&'a str], new_lines: &[&'a str]) -> Vec<DiffOp<'a>> {
    let mut prefix = 0usize;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix + prefix < old_lines.len()
        && suffix + prefix < new_lines.len()
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let mid_old = &old_lines[prefix..old_lines.len() - suffix];
    let mid_new = &new_lines[prefix..new_lines.len() - suffix];

    let mut ops = Vec::with_capacity(old_lines.len() + new_lines.len());
    for &line in &old_lines[..prefix] {
        ops.push(DiffOp::Equal(line));
    }

    if mid_old.len().saturating_mul(mid_new.len()) <= MAX_LCS_CELLS {
        let m = mid_old.len();
        let n = mid_new.len();
        let width = n + 1;
        let mut dp = vec![0u32; (m + 1) * width];
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                dp[i * width + j] = if mid_old[i] == mid_new[j] {
                    dp[(i + 1) * width + (j + 1)] + 1
                } else {
                    dp[(i + 1) * width + j].max(dp[i * width + (j + 1)])
                };
            }
        }
        let (mut i, mut j) = (0usize, 0usize);
        while i < m && j < n {
            if mid_old[i] == mid_new[j] {
                ops.push(DiffOp::Equal(mid_old[i]));
                i += 1;
                j += 1;
            } else if dp[(i + 1) * width + j] >= dp[i * width + (j + 1)] {
                ops.push(DiffOp::Delete(mid_old[i]));
                i += 1;
            } else {
                ops.push(DiffOp::Insert(mid_new[j]));
                j += 1;
            }
        }
        while i < m {
            ops.push(DiffOp::Delete(mid_old[i]));
            i += 1;
        }
        while j < n {
            ops.push(DiffOp::Insert(mid_new[j]));
            j += 1;
        }
    } else {
        for &line in mid_old {
            ops.push(DiffOp::Delete(line));
        }
        for &line in mid_new {
            ops.push(DiffOp::Insert(line));
        }
    }

    for &line in &old_lines[old_lines.len() - suffix..] {
        ops.push(DiffOp::Equal(line));
    }
    ops
}

fn build_unified_diff(
    path: &str,
    old_text: Option<&str>,
    new_text: Option<&str>,
    budget: usize,
) -> (Option<String>, usize) {
    if budget == 0 || (old_text.is_none() && new_text.is_none()) {
        return (None, 0);
    }
    let old_lines: Vec<&str> = old_text.unwrap_or("").lines().collect();
    let new_lines: Vec<&str> = new_text.unwrap_or("").lines().collect();
    if old_lines == new_lines {
        return (None, 0);
    }

    let ops = compute_diff_ops(&old_lines, &new_lines);
    let mut change_indices = Vec::new();
    for (idx, op) in ops.iter().enumerate() {
        if !matches!(op, DiffOp::Equal(_)) {
            change_indices.push(idx);
        }
    }
    if change_indices.is_empty() {
        return (None, 0);
    }

    // Group changes within 2 * DIFF_CONTEXT_LINES into unified hunks.
    let mut hunks: Vec<(usize, usize)> = Vec::new();
    for idx in change_indices {
        let start = idx.saturating_sub(DIFF_CONTEXT_LINES);
        let end = (idx + DIFF_CONTEXT_LINES + 1).min(ops.len());
        if let Some(last) = hunks.last_mut() {
            if start <= last.1 {
                last.1 = end;
                continue;
            }
        }
        hunks.push((start, end));
    }

    // Precompute 1-based line numbers before each op.
    let mut old_pos = Vec::with_capacity(ops.len() + 1);
    let mut new_pos = Vec::with_capacity(ops.len() + 1);
    let (mut o_line, mut n_line) = (1usize, 1usize);
    for op in &ops {
        old_pos.push(o_line);
        new_pos.push(n_line);
        match op {
            DiffOp::Equal(_) => {
                o_line += 1;
                n_line += 1;
            }
            DiffOp::Delete(_) => o_line += 1,
            DiffOp::Insert(_) => n_line += 1,
        }
    }
    old_pos.push(o_line);
    new_pos.push(n_line);

    let mut diff_lines = vec![format!("--- a/{path}"), format!("+++ b/{path}")];
    for (h_start, h_end) in hunks {
        let old_count = old_pos[h_end] - old_pos[h_start];
        let new_count = new_pos[h_end] - new_pos[h_start];
        let old_start = if old_count == 0 {
            old_pos[h_start].saturating_sub(1)
        } else {
            old_pos[h_start]
        };
        let new_start = if new_count == 0 {
            new_pos[h_start].saturating_sub(1)
        } else {
            new_pos[h_start]
        };
        diff_lines.push(format!(
            "@@ -{old_start},{old_count} +{new_start},{new_count} @@"
        ));
        for op in &ops[h_start..h_end] {
            match op {
                DiffOp::Equal(line) => diff_lines.push(format!(" {line}")),
                DiffOp::Delete(line) => diff_lines.push(format!("-{line}")),
                DiffOp::Insert(line) => diff_lines.push(format!("+{line}")),
            }
        }
    }

    let raw_diff = diff_lines.join("\n");
    let (bounded, _) = bound_utf8_text(&raw_diff, budget);
    let used = bounded.len();
    ((!bounded.is_empty()).then_some(bounded), used)
}

fn infer_diff_action(old_text: Option<&str>, new_text: Option<&str>) -> TerminalFileAction {
    let has_old = old_text.is_some_and(|s| !s.is_empty());
    let has_new = new_text.is_some_and(|s| !s.is_empty());
    if !has_old && has_new {
        TerminalFileAction::Add
    } else if has_old && !has_new {
        TerminalFileAction::Delete
    } else {
        TerminalFileAction::Update
    }
}

fn parse_mcp_identity(title: &str) -> (Option<String>, Option<String>) {
    let stripped = title.trim();
    if stripped.is_empty() {
        return (None, None);
    }
    let Some(caps) = mcp_title_re().captures(stripped) else {
        return (None, None);
    };
    if let (Some(server), Some(tool)) = (caps.get(1), caps.get(2)) {
        return (
            Some(server.as_str().to_string()),
            Some(tool.as_str().to_string()),
        );
    }
    if let Some(tool) = caps.get(3) {
        return (None, Some(tool.as_str().to_string()));
    }
    if let (Some(server), Some(tool)) = (caps.get(4), caps.get(5)) {
        let s = server.as_str();
        let t = tool.as_str();
        if s.eq_ignore_ascii_case("conflua") || t.contains('_') {
            return (Some(s.to_string()), Some(t.to_string()));
        }
    }
    (None, None)
}

fn classify_acp_tool(
    raw_kind: &str,
    title: &str,
    arguments: Option<&Value>,
    output: Option<&Value>,
    error: Option<&Value>,
) -> (
    TerminalStepKind,
    Option<String>,
    Option<String>,
    Option<ConfluaMcpSummary>,
) {
    let (server, parsed_tool) = parse_mcp_identity(title);
    if let Some(summary) = summarize_conflua_mcp(
        parsed_tool.as_deref(),
        server.as_deref(),
        Some(title),
        arguments,
        output,
        error,
    ) {
        let tool = summary.tool.clone();
        return (
            TerminalStepKind::Mcp,
            Some("conflua".to_string()),
            Some(tool),
            Some(summary),
        );
    }

    let lowered_kind = raw_kind.trim().to_ascii_lowercase();
    let lowered_title = title.trim().to_ascii_lowercase();
    if lowered_title.starts_with("mcp__") || lowered_title.starts_with("mcp tool ") {
        return (TerminalStepKind::Mcp, server, parsed_tool, None);
    }
    if matches!(
        lowered_kind.as_str(),
        "execute" | "command" | "shell" | "bash" | "terminal"
    ) {
        return (TerminalStepKind::Command, None, None, None);
    }
    if matches!(
        lowered_kind.as_str(),
        "edit" | "write" | "delete" | "move" | "file_change"
    ) {
        return (TerminalStepKind::FileChange, None, None, None);
    }
    if matches!(lowered_kind.as_str(), "fetch" | "web_search")
        || (lowered_kind == "search"
            && ["web", "url", "http", "search_web"]
                .iter()
                .any(|token| lowered_title.contains(token)))
    {
        return (TerminalStepKind::WebSearch, None, None, None);
    }
    (TerminalStepKind::Tool, server, parsed_tool, None)
}

fn stringify_raw_output(raw_output: Option<&Value>) -> String {
    match raw_output {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(v @ (Value::Object(_) | Value::Array(_))) => {
            serde_json::to_string(v).unwrap_or_default()
        }
        Some(other) => other.to_string(),
    }
}

fn extract_update_output_and_files(
    update: &serde_json::Map<String, Value>,
) -> (Option<String>, Vec<TerminalFileChange>, Option<Value>) {
    let raw_output = update.get("rawOutput");
    let mut text_parts = Vec::new();
    let mut files = Vec::new();
    let mut remaining_diff = MAX_DIFF_BYTES;

    let raw_text = stringify_raw_output(raw_output);
    if !raw_text.is_empty() {
        text_parts.push(raw_text.clone());
    }

    if let Some(content) = update.get("content").and_then(Value::as_array) {
        for block in content {
            let Some(obj) = block.as_object() else {
                continue;
            };
            let block_type = obj.get("type").and_then(Value::as_str).unwrap_or("");
            if block_type == "diff" {
                let path = text_value(obj.get("path"));
                if !path.is_empty() && files.len() < MAX_STEP_FILES {
                    let old_text = obj.get("oldText").and_then(Value::as_str);
                    let new_text = obj.get("newText").and_then(Value::as_str);
                    let (diff, used) =
                        build_unified_diff(&path, old_text, new_text, remaining_diff);
                    remaining_diff = remaining_diff.saturating_sub(used);
                    files.push(TerminalFileChange {
                        path,
                        action: infer_diff_action(old_text, new_text),
                        diff,
                    });
                }
                continue;
            }
            if !raw_text.is_empty() {
                continue;
            }
            if let Some(payload) = obj.get("content").and_then(Value::as_object) {
                if payload.get("type").and_then(Value::as_str) == Some("text") {
                    let piece = text_value(payload.get("text"));
                    if !piece.is_empty() {
                        text_parts.push(piece);
                    }
                    continue;
                }
            }
            if block_type == "text" {
                let piece = text_value(obj.get("text"));
                if !piece.is_empty() {
                    text_parts.push(piece);
                }
            }
        }
    }

    let output_text = (!text_parts.is_empty()).then(|| text_parts.join("\n"));
    let summary_source = match raw_output {
        Some(v) if !v.is_null() => Some(v.clone()),
        _ => output_text.as_ref().map(|s| Value::String(s.clone())),
    };
    (output_text, files, summary_source)
}

fn derive_tool_title(update: &serde_json::Map<String, Value>, raw_input: Option<&Value>) -> String {
    let explicit = text_value(update.get("title"));
    if !explicit.is_empty() {
        return explicit;
    }
    if let Some(obj) = raw_input.and_then(Value::as_object) {
        for key in ["command", "path", "file_path", "filePath"] {
            if let Some(hint) = obj
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return hint.to_string();
            }
        }
    }
    "tool".to_string()
}

struct ActiveToolCall {
    item_id: String,
    kind: TerminalStepKind,
    title: String,
    raw_kind: String,
    server: Option<String>,
    tool: Option<String>,
    input: Option<Value>,
}

#[derive(Default)]
struct SessionState {
    turn_id: Option<String>,
    turn_counter: u64,
    item_counter: u64,
    open_reasoning_id: Option<String>,
    open_assistant_id: Option<String>,
    active_tools: HashMap<String, ActiveToolCall>,
    active_tool_order: Vec<String>,
}

impl SessionState {
    fn ensure_turn_id(&mut self) -> String {
        if let Some(ref tid) = self.turn_id {
            return tid.clone();
        }
        self.turn_counter += 1;
        let tid = format!("acp-turn-{}", self.turn_counter);
        self.turn_id = Some(tid.clone());
        tid
    }

    fn next_item_id(&mut self, prefix: &str) -> String {
        self.item_counter += 1;
        let tid = self.ensure_turn_id();
        format!("{tid}-{prefix}-{}", self.item_counter)
    }

    fn close_reasoning(&mut self) -> Vec<TerminalActivityEvent> {
        let Some(item_id) = self.open_reasoning_id.take() else {
            return Vec::new();
        };
        vec![TerminalActivityEvent::ReasoningCompleted {
            seq: 0,
            ts: String::new(),
            turn_id: self.ensure_turn_id(),
            item_id,
            text: None,
        }]
    }

    fn close_assistant(&mut self) -> Vec<TerminalActivityEvent> {
        let Some(item_id) = self.open_assistant_id.take() else {
            return Vec::new();
        };
        vec![TerminalActivityEvent::AssistantCompleted {
            seq: 0,
            ts: String::new(),
            turn_id: self.ensure_turn_id(),
            item_id,
            text: None,
        }]
    }

    fn close_open_streams(&mut self) -> Vec<TerminalActivityEvent> {
        let mut events = self.close_reasoning();
        events.extend(self.close_assistant());
        events
    }

    fn insert_active_tool(&mut self, id: String, tool: ActiveToolCall) {
        if !self.active_tools.contains_key(&id) {
            self.active_tool_order.push(id.clone());
        }
        self.active_tools.insert(id, tool);
    }

    fn remove_active_tool(&mut self, id: &str) -> Option<ActiveToolCall> {
        if let Some(pos) = self.active_tool_order.iter().position(|k| k == id) {
            self.active_tool_order.remove(pos);
        }
        self.active_tools.remove(id)
    }

    fn close_active_tools(
        &mut self,
        status: TerminalStepStatus,
        error: Option<String>,
    ) -> Vec<TerminalActivityEvent> {
        if self.active_tools.is_empty() {
            self.active_tool_order.clear();
            return Vec::new();
        }
        let turn_id = self.ensure_turn_id();
        let order = std::mem::take(&mut self.active_tool_order);
        let mut events = Vec::with_capacity(order.len());
        let failed = status == TerminalStepStatus::Failed;
        let error_val = if failed {
            error.as_ref().map(|e| Value::String(e.clone()))
        } else {
            None
        };
        for id in order {
            let Some(active) = self.active_tools.remove(&id) else {
                continue;
            };
            let (step_kind, _server, _tool, summary) = classify_acp_tool(
                &active.raw_kind,
                &active.title,
                active.input.as_ref(),
                None,
                error_val.as_ref(),
            );
            let final_kind = if summary.is_some() {
                step_kind
            } else {
                active.kind
            };
            events.push(TerminalActivityEvent::StepFinished {
                seq: 0,
                ts: String::new(),
                turn_id: turn_id.clone(),
                item_id: active.item_id,
                kind: final_kind,
                status,
                title: None,
                exit_code: None,
                duration_ms: None,
                output: None,
                truncated: None,
                error: if failed { error.clone() } else { None },
                files: None,
                conflua_summary: summary,
            });
        }
        self.active_tools.clear();
        events
    }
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

/// Normalizes ACP (`Antigravity` / `Grok Build`) lifecycle and `session/update` payloads into
/// unified `TerminalActivityEvent` items appended to `TerminalHub`.
pub struct AcpEventNormalizer {
    hub: TerminalHub,
    inner: Mutex<NormalizerInner>,
}

impl AcpEventNormalizer {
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

    /// Build a ready-to-wire `AcpTerminalEventHandler` forwarding into `self.handle_event`.
    pub fn as_handler(self: &Arc<Self>) -> AcpTerminalEventHandler {
        let normalizer = Arc::clone(self);
        Arc::new(move |session_id: &str, payload: &Value| {
            normalizer.handle_event(session_id, payload);
        })
    }

    /// Normalize a unified ACP terminal event payload and append the resulting events to `TerminalHub`.
    pub fn handle_event(&self, session_id: &str, payload: &Value) {
        let events = self.normalize_event(session_id, payload);
        if !events.is_empty() {
            self.hub.append_events(session_id, events);
        }
    }

    /// Stateful normalization of a unified ACP terminal event payload containing
    /// `kind: "prompt_submitted" | "session_update" | "prompt_finished"`.
    pub fn normalize_event(&self, session_id: &str, payload: &Value) -> Vec<TerminalActivityEvent> {
        let kind = payload
            .get("kind")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let Ok(mut inner) = self.inner.lock() else {
            return Vec::new();
        };
        let state = inner.get_state(session_id);
        match kind {
            "prompt_submitted" => Self::normalize_prompt_submitted(state, payload),
            "session_update" => {
                if let Some(payload_sid) = payload
                    .get("sessionId")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    if payload_sid != session_id {
                        return Vec::new();
                    }
                }
                let update_obj = payload
                    .get("update")
                    .and_then(Value::as_object)
                    .or_else(|| {
                        payload
                            .get("sessionUpdate")
                            .is_some()
                            .then(|| payload.as_object())
                            .flatten()
                    });
                let Some(update) = update_obj else {
                    return Vec::new();
                };
                Self::normalize_session_update(state, update)
            }
            "prompt_finished" => Self::normalize_prompt_finished(state, payload),
            _ => Vec::new(),
        }
    }

    fn normalize_prompt_submitted(
        state: &mut SessionState,
        payload: &Value,
    ) -> Vec<TerminalActivityEvent> {
        let mut events = state.close_open_streams();
        events.extend(
            state.close_active_tools(TerminalStepStatus::Failed, Some("interrupted".to_string())),
        );
        state.turn_counter += 1;
        let explicit_tid = payload
            .get("turnId")
            .or_else(|| payload.get("turn_id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let turn_id = explicit_tid.unwrap_or_else(|| format!("acp-turn-{}", state.turn_counter));
        state.turn_id = Some(turn_id.clone());
        let (prompt, has_images) = extract_prompt(payload.get("prompt"));
        events.push(TerminalActivityEvent::TurnStarted {
            seq: 0,
            ts: String::new(),
            turn_id,
            prompt,
            has_images: has_images.then_some(true),
        });
        events
    }

    fn normalize_prompt_finished(
        state: &mut SessionState,
        payload: &Value,
    ) -> Vec<TerminalActivityEvent> {
        let explicit_tid = payload
            .get("turnId")
            .or_else(|| payload.get("turn_id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let error = {
            let e = text_value(payload.get("error"));
            (!e.is_empty()).then_some(e)
        };
        let status = normalize_turn_status(
            payload.get("status"),
            payload
                .get("stopReason")
                .or_else(|| payload.get("stop_reason")),
            payload.get("cancelled").and_then(Value::as_bool),
            error.is_some(),
        );
        let duration_ms = payload
            .get("durationMs")
            .or_else(|| payload.get("duration_ms"))
            .and_then(Value::as_i64);

        // If an earlier overlapping prompt finishes after a newer prompt started, emit its
        // TurnFinished without tearing down the newer active turn's streams.
        if let (Some(active), Some(finished_tid)) = (state.turn_id.as_deref(), explicit_tid) {
            if active != finished_tid {
                return vec![TerminalActivityEvent::TurnFinished {
                    seq: 0,
                    ts: String::new(),
                    turn_id: finished_tid.to_string(),
                    status,
                    error,
                    duration_ms,
                }];
            }
        }

        if state.turn_id.is_none() {
            if let Some(tid) = explicit_tid {
                state.turn_id = Some(tid.to_string());
            }
        }
        let turn_id = state.ensure_turn_id();
        let mut events = state.close_open_streams();
        let (step_status, step_error) = match status {
            TerminalTurnStatus::Completed => (TerminalStepStatus::Completed, None),
            TerminalTurnStatus::Cancelled => (
                TerminalStepStatus::Failed,
                error.clone().or_else(|| Some("cancelled".to_string())),
            ),
            TerminalTurnStatus::Failed => (
                TerminalStepStatus::Failed,
                error.clone().or_else(|| Some("failed".to_string())),
            ),
        };
        events.extend(state.close_active_tools(step_status, step_error));
        events.push(TerminalActivityEvent::TurnFinished {
            seq: 0,
            ts: String::new(),
            turn_id,
            status,
            error,
            duration_ms,
        });
        state.turn_id = None;
        events
    }

    fn normalize_session_update(
        state: &mut SessionState,
        update: &serde_json::Map<String, Value>,
    ) -> Vec<TerminalActivityEvent> {
        let kind = text_value(update.get("sessionUpdate"));
        let turn_id = state.ensure_turn_id();

        match kind.as_str() {
            "agent_thought_chunk" => {
                let Some(content) = update.get("content").and_then(Value::as_object) else {
                    return Vec::new();
                };
                if content.get("type").and_then(Value::as_str) != Some("text") {
                    return Vec::new();
                }
                let delta = text_value(content.get("text"));
                if delta.is_empty() {
                    return Vec::new();
                }
                let mut events = state.close_assistant();
                let item_id = match state.open_reasoning_id {
                    Some(ref existing) => existing.clone(),
                    None => {
                        let id = state.next_item_id("reason");
                        state.open_reasoning_id = Some(id.clone());
                        id
                    }
                };
                events.push(TerminalActivityEvent::ReasoningDelta {
                    seq: 0,
                    ts: String::new(),
                    turn_id,
                    item_id,
                    delta,
                });
                events
            }
            "agent_message_chunk" => {
                let Some(content) = update.get("content").and_then(Value::as_object) else {
                    return Vec::new();
                };
                if content.get("type").and_then(Value::as_str) != Some("text") {
                    return Vec::new();
                }
                let delta = text_value(content.get("text"));
                if delta.is_empty() {
                    return Vec::new();
                }
                let mut events = state.close_reasoning();
                let item_id = match state.open_assistant_id {
                    Some(ref existing) => existing.clone(),
                    None => {
                        let id = state.next_item_id("msg");
                        state.open_assistant_id = Some(id.clone());
                        id
                    }
                };
                events.push(TerminalActivityEvent::AssistantDelta {
                    seq: 0,
                    ts: String::new(),
                    turn_id,
                    item_id,
                    delta,
                });
                events
            }
            "tool_call" => {
                let mut events = state.close_open_streams();
                let explicit_id = text_value(update.get("toolCallId"));
                let tool_call_id = if explicit_id.is_empty() {
                    state.next_item_id("tool")
                } else {
                    explicit_id
                };
                let raw_input = update.get("rawInput").filter(|v| !v.is_null()).cloned();
                let title = derive_tool_title(update, raw_input.as_ref());
                let raw_kind = text_value(update.get("kind"));
                let (step_kind, server, tool_name, summary) =
                    classify_acp_tool(&raw_kind, &title, raw_input.as_ref(), None, None);
                state.insert_active_tool(
                    tool_call_id.clone(),
                    ActiveToolCall {
                        item_id: tool_call_id.clone(),
                        kind: step_kind,
                        title: title.clone(),
                        raw_kind,
                        server: server.clone(),
                        tool: tool_name.clone(),
                        input: raw_input.clone(),
                    },
                );
                events.push(TerminalActivityEvent::StepStarted {
                    seq: 0,
                    ts: String::new(),
                    turn_id: turn_id.clone(),
                    item_id: tool_call_id,
                    kind: step_kind,
                    title,
                    server,
                    tool: tool_name,
                    input: raw_input,
                    conflua_summary: summary,
                });
                let status = text_value(update.get("status")).to_ascii_lowercase();
                if matches!(status.as_str(), "completed" | "failed" | "error") {
                    events.extend(Self::finish_tool_call(state, &turn_id, update, &status));
                }
                events
            }
            "tool_call_update" => {
                let mut events = state.close_open_streams();
                let status = text_value(update.get("status")).to_ascii_lowercase();
                if matches!(status.as_str(), "completed" | "failed" | "error") {
                    events.extend(Self::finish_tool_call(state, &turn_id, update, &status));
                    return events;
                }
                let explicit_id = text_value(update.get("toolCallId"));
                let tool_call_id = if explicit_id.is_empty() {
                    state.next_item_id("tool")
                } else {
                    explicit_id
                };
                if let Some(cached) = state.active_tools.get_mut(&tool_call_id) {
                    let new_title = text_value(update.get("title"));
                    if !new_title.is_empty() {
                        cached.title = new_title;
                    }
                    if let Some(raw_in) = update.get("rawInput").filter(|v| !v.is_null()) {
                        if cached.input.is_none() {
                            cached.input = Some(raw_in.clone());
                        }
                    }
                    let new_kind = text_value(update.get("kind"));
                    if !new_kind.is_empty() && cached.raw_kind.is_empty() {
                        cached.raw_kind = new_kind;
                    }
                }
                let (output_text, _files, _source) = extract_update_output_and_files(update);
                if let Some(text) = output_text {
                    let (clipped, truncated) = bound_utf8_text(&text, MAX_TOOL_OUTPUT_BYTES);
                    if !clipped.is_empty() || truncated {
                        events.push(TerminalActivityEvent::StepOutputDelta {
                            seq: 0,
                            ts: String::new(),
                            turn_id,
                            item_id: tool_call_id,
                            stream: TerminalStepStream::Output,
                            delta: clipped,
                            truncated: truncated.then_some(true),
                        });
                    }
                }
                events
            }
            "plan" => {
                let Some(raw_entries) = update.get("entries").and_then(Value::as_array) else {
                    return Vec::new();
                };
                let entries: Vec<TerminalPlanEntry> = raw_entries
                    .iter()
                    .take(MAX_PLAN_ENTRIES)
                    .filter_map(|entry| {
                        let obj = entry.as_object()?;
                        let text = {
                            let content = text_value(obj.get("content"));
                            if !content.is_empty() {
                                content
                            } else {
                                text_value(obj.get("text"))
                            }
                        };
                        (!text.is_empty()).then(|| TerminalPlanEntry {
                            text,
                            status: normalize_plan_status(obj.get("status")),
                        })
                    })
                    .collect();
                if entries.is_empty() {
                    return Vec::new();
                }
                let mut events = state.close_reasoning();
                events.push(TerminalActivityEvent::PlanUpdated {
                    seq: 0,
                    ts: String::new(),
                    turn_id,
                    entries,
                });
                events
            }
            _ => Vec::new(),
        }
    }

    fn finish_tool_call(
        state: &mut SessionState,
        turn_id: &str,
        update: &serde_json::Map<String, Value>,
        status: &str,
    ) -> Vec<TerminalActivityEvent> {
        let explicit_id = text_value(update.get("toolCallId"));
        let cached = if !explicit_id.is_empty() {
            state.remove_active_tool(&explicit_id)
        } else {
            None
        };
        let item_id = if !explicit_id.is_empty() {
            explicit_id
        } else if let Some(ref c) = cached {
            c.item_id.clone()
        } else {
            state.next_item_id("tool")
        };
        let title = {
            let explicit_title = text_value(update.get("title"));
            if !explicit_title.is_empty() {
                explicit_title
            } else if let Some(ref c) = cached {
                c.title.clone()
            } else {
                "tool".to_string()
            }
        };
        let raw_kind = {
            let explicit_kind = text_value(update.get("kind"));
            if !explicit_kind.is_empty() {
                explicit_kind
            } else if let Some(ref c) = cached {
                c.raw_kind.clone()
            } else {
                String::new()
            }
        };
        let arguments = update
            .get("rawInput")
            .filter(|v| !v.is_null())
            .or_else(|| cached.as_ref().and_then(|c| c.input.as_ref()));

        let (output_text, files, summary_source) = extract_update_output_and_files(update);
        let failed = matches!(status, "failed" | "error");
        let error_msg = {
            let explicit_err = text_value(update.get("error"));
            if !explicit_err.is_empty() {
                Some(explicit_err)
            } else if failed {
                output_text.clone().filter(|s| !s.is_empty())
            } else {
                None
            }
        };
        let error_val = if failed {
            error_msg.as_ref().map(|e| Value::String(e.clone()))
        } else {
            None
        };

        let (mut step_kind, mut server, mut tool_name, summary) = classify_acp_tool(
            &raw_kind,
            &title,
            arguments,
            summary_source.as_ref(),
            error_val.as_ref(),
        );
        if let Some(ref c) = cached {
            if summary.is_none() {
                step_kind = c.kind;
            }
            if c.server.is_some() && server.is_none() {
                server = c.server.clone();
            }
            if c.tool.is_some() && tool_name.is_none() {
                tool_name = c.tool.clone();
            }
        }
        let _ = (&server, &tool_name);
        if !files.is_empty() && step_kind == TerminalStepKind::Tool {
            step_kind = TerminalStepKind::FileChange;
        }

        let (clipped_output, truncated) = match output_text {
            Some(ref text) if !text.is_empty() => {
                let (clipped, was_clipped) = bound_utf8_text(text, MAX_TOOL_OUTPUT_BYTES);
                (Some(clipped), was_clipped.then_some(true))
            }
            _ => (None, None),
        };

        vec![TerminalActivityEvent::StepFinished {
            seq: 0,
            ts: String::new(),
            turn_id: turn_id.to_string(),
            item_id,
            kind: step_kind,
            status: if failed {
                TerminalStepStatus::Failed
            } else {
                TerminalStepStatus::Completed
            },
            title: cached.is_none().then_some(title),
            exit_code: update.get("exitCode").and_then(Value::as_i64),
            duration_ms: update.get("durationMs").and_then(Value::as_i64),
            output: clipped_output,
            truncated,
            error: if failed { error_msg } else { None },
            files: (!files.is_empty()).then_some(files),
            conflua_summary: summary,
        }]
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::terminal::ConfluaMcpFieldValue;

    fn turn_id_of(event: &TerminalActivityEvent) -> Option<&str> {
        match event {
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
    fn normalizes_full_acp_turn_tool_correlation_diff_conflua_mcp_plan_and_duration() {
        let hub = TerminalHub::default();
        let normalizer = AcpEventNormalizer::new(hub.clone());
        let sid = "agy-session";

        normalizer.handle_event(
            sid,
            &json!({
                "kind": "prompt_submitted",
                "turnId": "acp-turn-7",
                "prompt": [{"type": "text", "text": "run\nrest"}, {"type": "image"}],
            }),
        );
        // Mismatched sessionId update must be ignored cleanly.
        normalizer.handle_event(
            sid,
            &json!({
                "kind": "session_update",
                "sessionId": "other-session",
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": "WRONG_SESSION"},
                },
            }),
        );
        normalizer.handle_event(
            sid,
            &json!({
                "kind": "session_update",
                "sessionId": sid,
                "update": {
                    "sessionUpdate": "agent_thought_chunk",
                    "content": {"type": "text", "text": "check"},
                },
            }),
        );
        normalizer.handle_event(
            sid,
            &json!({
                "kind": "session_update",
                "sessionId": sid,
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": "ok"},
                },
            }),
        );
        normalizer.handle_event(
            sid,
            &json!({
                "kind": "session_update",
                "sessionId": sid,
                "update": {
                    "sessionUpdate": "tool_call",
                    "toolCallId": "tc-edit",
                    "kind": "edit",
                    "title": "Edit src/app.py",
                    "rawInput": {"path": "src/app.py"},
                },
            }),
        );
        normalizer.handle_event(
            sid,
            &json!({
                "kind": "session_update",
                "sessionId": sid,
                "update": {
                    "sessionUpdate": "tool_call_update",
                    "toolCallId": "tc-edit",
                    "status": "in_progress",
                    "rawOutput": "applying patch...",
                },
            }),
        );
        normalizer.handle_event(
            sid,
            &json!({
                "kind": "session_update",
                "sessionId": sid,
                "update": {
                    "sessionUpdate": "tool_call_update",
                    "toolCallId": "tc-edit",
                    "status": "completed",
                    "content": [{
                        "type": "diff",
                        "path": "src/app.py",
                        "oldText": "value = 1\n",
                        "newText": "value = 2\n",
                    }],
                },
            }),
        );
        normalizer.handle_event(
            sid,
            &json!({
                "kind": "session_update",
                "sessionId": sid,
                "update": {
                    "sessionUpdate": "tool_call",
                    "toolCallId": "tc-mcp",
                    "title": "MCP Tool message_publish",
                    "rawInput": {"content": "done with ACP", "mentioned_member_ids": ["p1"]},
                },
            }),
        );
        normalizer.handle_event(
            sid,
            &json!({
                "kind": "session_update",
                "sessionId": sid,
                "update": {
                    "sessionUpdate": "tool_call_update",
                    "toolCallId": "tc-mcp",
                    "status": "completed",
                    "rawOutput": json!({
                        "requestId": "req_acp",
                        "data": {"seq": 15, "recipientIds": ["p1"]},
                    }).to_string(),
                },
            }),
        );
        // Orphan tool_call_update without prior tool_call safely emits StepFinished.
        normalizer.handle_event(
            sid,
            &json!({
                "kind": "session_update",
                "sessionId": sid,
                "update": {
                    "sessionUpdate": "tool_call_update",
                    "toolCallId": "tc-orphan",
                    "title": "Run check",
                    "kind": "execute",
                    "status": "failed",
                    "rawOutput": "permission denied",
                },
            }),
        );
        normalizer.handle_event(
            sid,
            &json!({
                "kind": "session_update",
                "sessionId": sid,
                "update": {
                    "sessionUpdate": "plan",
                    "entries": [{"content": "Check", "status": "completed"}],
                },
            }),
        );
        normalizer.handle_event(
            sid,
            &json!({
                "kind": "session_update",
                "sessionId": sid,
                "update": {
                    "sessionUpdate": "agent_message_chunk",
                    "content": {"type": "text", "text": "all set"},
                },
            }),
        );
        // Different session's finish must not leak into `sid`.
        normalizer.handle_event(
            "other",
            &json!({
                "kind": "prompt_finished",
                "status": "cancelled",
            }),
        );
        normalizer.handle_event(
            sid,
            &json!({
                "kind": "prompt_finished",
                "turnId": "acp-turn-7",
                "status": "completed",
                "stopReason": "end_turn",
                "durationMs": 321,
            }),
        );

        let events = hub.subscribe_events(sid).unwrap().initial_events.clone();
        assert!(!events.is_empty());
        // Every single event in the turn must belong to the exact same turn_id.
        for ev in &events {
            assert_eq!(
                turn_id_of(ev),
                Some("acp-turn-7"),
                "unexpected turn_id on event {ev:?}"
            );
        }

        // TurnStarted carries prompt and has_images.
        assert!(matches!(
            &events[0],
            TerminalActivityEvent::TurnStarted {
                prompt: Some(p),
                has_images: Some(true),
                ..
            } if p == "run\nrest"
        ));

        // Thought chunk -> ReasoningCompleted -> AssistantDelta (never mixed) -> AssistantCompleted.
        let reason_item_id = match &events[1] {
            TerminalActivityEvent::ReasoningDelta { item_id, delta, .. } => {
                assert_eq!(delta, "check");
                item_id.clone()
            }
            other => panic!("expected ReasoningDelta, got {other:?}"),
        };
        assert!(matches!(
            &events[2],
            TerminalActivityEvent::ReasoningCompleted { item_id, .. } if item_id == &reason_item_id
        ));
        let first_msg_id = match &events[3] {
            TerminalActivityEvent::AssistantDelta { item_id, delta, .. } => {
                assert_eq!(delta, "ok");
                item_id.clone()
            }
            other => panic!("expected AssistantDelta, got {other:?}"),
        };
        assert!(matches!(
            &events[4],
            TerminalActivityEvent::AssistantCompleted { item_id, .. } if item_id == &first_msg_id
        ));

        // Edit tool correlation + output delta + unified diff.
        let edit_start = events
            .iter()
            .find(|e| matches!(e, TerminalActivityEvent::StepStarted { item_id, .. } if item_id == "tc-edit"))
            .expect("edit StepStarted");
        assert!(matches!(
            edit_start,
            TerminalActivityEvent::StepStarted {
                kind: TerminalStepKind::FileChange,
                ..
            }
        ));
        assert!(events.iter().any(|e| matches!(
            e,
            TerminalActivityEvent::StepOutputDelta { item_id, delta, .. }
                if item_id == "tc-edit" && delta == "applying patch..."
        )));
        let edit_done = events
            .iter()
            .find(|e| matches!(e, TerminalActivityEvent::StepFinished { item_id, .. } if item_id == "tc-edit"))
            .expect("edit StepFinished");
        match edit_done {
            TerminalActivityEvent::StepFinished {
                status,
                files: Some(files),
                ..
            } => {
                assert_eq!(*status, TerminalStepStatus::Completed);
                assert_eq!(files.len(), 1);
                assert_eq!(files[0].path, "src/app.py");
                assert_eq!(files[0].action, TerminalFileAction::Update);
                let diff = files[0].diff.as_deref().expect("diff present");
                assert!(diff.contains("--- a/src/app.py"));
                assert!(diff.contains("+++ b/src/app.py"));
                assert!(diff.contains("-value = 1"));
                assert!(diff.contains("+value = 2"));
            }
            other => panic!("unexpected edit StepFinished: {other:?}"),
        }

        // Conflua MCP summary on both StepStarted and StepFinished.
        let mcp_start = events
            .iter()
            .find(|e| matches!(e, TerminalActivityEvent::StepStarted { item_id, .. } if item_id == "tc-mcp"))
            .expect("mcp StepStarted");
        match mcp_start {
            TerminalActivityEvent::StepStarted {
                kind,
                server,
                tool,
                conflua_summary: Some(summary),
                ..
            } => {
                assert_eq!(*kind, TerminalStepKind::Mcp);
                assert_eq!(server.as_deref(), Some("conflua"));
                assert_eq!(tool.as_deref(), Some("message_publish"));
                assert_eq!(summary.action_key, "message_publish");
            }
            other => panic!("unexpected mcp StepStarted: {other:?}"),
        }
        let mcp_done = events
            .iter()
            .find(|e| matches!(e, TerminalActivityEvent::StepFinished { item_id, .. } if item_id == "tc-mcp"))
            .expect("mcp StepFinished");
        match mcp_done {
            TerminalActivityEvent::StepFinished {
                conflua_summary: Some(summary),
                ..
            } => {
                assert_eq!(
                    summary.fields.get("seq"),
                    Some(&ConfluaMcpFieldValue::Int(15))
                );
                assert_eq!(
                    summary.fields.get("recipientCount"),
                    Some(&ConfluaMcpFieldValue::Int(1))
                );
            }
            other => panic!("unexpected mcp StepFinished: {other:?}"),
        }

        // Orphan tool_call_update emits StepFinished with title + failed status + error.
        assert!(events.iter().any(|e| matches!(
            e,
            TerminalActivityEvent::StepFinished {
                item_id,
                kind: TerminalStepKind::Command,
                status: TerminalStepStatus::Failed,
                title: Some(title),
                error: Some(err),
                ..
            } if item_id == "tc-orphan" && title == "Run check" && err == "permission denied"
        )));

        // PlanUpdated.
        assert!(events.iter().any(|e| matches!(
            e,
            TerminalActivityEvent::PlanUpdated { entries, .. }
                if entries.len() == 1
                    && entries[0].text == "Check"
                    && entries[0].status == TerminalPlanStatus::Completed
        )));

        // Trailing assistant delta was closed before TurnFinished, and TurnFinished carries durationMs.
        assert!(matches!(
            &events[events.len() - 2],
            TerminalActivityEvent::AssistantCompleted { .. }
        ));
        assert!(matches!(
            events.last(),
            Some(TerminalActivityEvent::TurnFinished {
                status: TerminalTurnStatus::Completed,
                duration_ms: Some(321),
                error: None,
                ..
            })
        ));

        // Verify mismatched session content and other-session cancel never leaked into `sid`.
        let raw_bytes =
            String::from_utf8_lossy(&hub.subscribe(sid).unwrap().initial_bytes).to_string();
        assert!(!raw_bytes.contains("WRONG_SESSION"));
        assert!(!raw_bytes.contains("cancelled"));
    }

    #[test]
    fn prompt_finished_closes_unclosed_reasoning_assistant_and_active_tools_for_cancel_and_fail() {
        let hub = TerminalHub::default();
        let normalizer = AcpEventNormalizer::new(hub);
        let sid = "s-cancel";

        let mut all = Vec::new();
        all.extend(normalizer.normalize_event(
            sid,
            &json!({
                "kind": "prompt_submitted",
                "turnId": "acp-1",
                "prompt": [{"type": "text", "text": "do work"}],
            }),
        ));
        all.extend(normalizer.normalize_event(
            sid,
            &json!({
                "kind": "session_update",
                "sessionId": sid,
                "update": {
                    "sessionUpdate": "tool_call",
                    "toolCallId": "tc-hung",
                    "kind": "execute",
                    "title": "cargo test",
                },
            }),
        ));
        all.extend(normalizer.normalize_event(
            sid,
            &json!({
                "kind": "session_update",
                "sessionId": sid,
                "update": {
                    "sessionUpdate": "agent_thought_chunk",
                    "content": {"type": "text", "text": "waiting..."},
                },
            }),
        ));
        all.extend(normalizer.normalize_event(
            sid,
            &json!({
                "kind": "prompt_finished",
                "turnId": "acp-1",
                "stopReason": "cancelled",
                "durationMs": 88,
            }),
        ));

        for ev in &all {
            assert_eq!(turn_id_of(ev), Some("acp-1"));
        }
        let types: Vec<&str> = all.iter().map(TerminalActivityEvent::event_type).collect();
        assert_eq!(
            types,
            vec![
                "turn_started",
                "step_started",
                "reasoning_delta",
                "reasoning_completed",
                "step_finished",
                "turn_finished",
            ]
        );
        assert!(matches!(
            &all[4],
            TerminalActivityEvent::StepFinished {
                item_id,
                status: TerminalStepStatus::Failed,
                error: Some(err),
                ..
            } if item_id == "tc-hung" && err == "cancelled"
        ));
        assert!(matches!(
            &all[5],
            TerminalActivityEvent::TurnFinished {
                status: TerminalTurnStatus::Cancelled,
                duration_ms: Some(88),
                ..
            }
        ));

        // Second turn fails with error; state must start cleanly with no residue.
        let mut turn2 = Vec::new();
        turn2.extend(normalizer.normalize_event(
            sid,
            &json!({
                "kind": "prompt_submitted",
                "prompt": "retry",
            }),
        ));
        turn2.extend(normalizer.normalize_event(
            sid,
            &json!({
                "kind": "prompt_finished",
                "status": "error",
                "error": "ACP transport closed",
                "durationMs": 12,
            }),
        ));
        assert_eq!(turn2.len(), 2);
        let t2_id = turn_id_of(&turn2[0]).unwrap().to_string();
        assert_eq!(turn_id_of(&turn2[1]), Some(t2_id.as_str()));
        assert!(matches!(
            &turn2[1],
            TerminalActivityEvent::TurnFinished {
                status: TerminalTurnStatus::Failed,
                error: Some(err),
                duration_ms: Some(12),
                ..
            } if err == "ACP transport closed"
        ));
    }

    #[test]
    fn unified_diff_handles_add_delete_update_context_and_no_op() {
        assert_eq!(
            build_unified_diff("a.rs", Some("same\n"), Some("same\n"), 1024),
            (None, 0)
        );

        let (add_diff, _) = build_unified_diff("new.rs", None, Some("fn a() {}\n"), 1024);
        let add_text = add_diff.unwrap();
        assert!(add_text.contains("@@ -0,0 +1,1 @@"));
        assert!(add_text.contains("+fn a() {}"));

        let (del_diff, _) = build_unified_diff("old.rs", Some("dead\n"), None, 1024);
        let del_text = del_diff.unwrap();
        assert!(del_text.contains("@@ -1,1 +0,0 @@"));
        assert!(del_text.contains("-dead"));

        let old = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
        let new = "1\n2\n3\n4\nFIVE\n6\n7\n8\n9\n";
        let (ctx_diff, _) = build_unified_diff("num.txt", Some(old), Some(new), 1024);
        let ctx_text = ctx_diff.unwrap();
        assert!(ctx_text.contains("@@ -3,5 +3,5 @@"));
        assert!(ctx_text.contains(" 3\n 4\n-5\n+FIVE\n 6\n 7"));
        assert!(!ctx_text.contains(" 1\n"));
        assert!(!ctx_text.contains(" 9"));
    }
}
