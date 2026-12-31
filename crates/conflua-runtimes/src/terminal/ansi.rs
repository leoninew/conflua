use std::collections::BTreeMap;
use std::sync::OnceLock;

use regex::Regex;
use serde_json::{json, Map, Value};

use super::types::{
    ConfluaMcpFieldValue, ConfluaMcpSummary, TerminalActivityEvent, TerminalFileChange,
    TerminalPlanEntry, TerminalPlanStatus, TerminalStepKind, TerminalStepStream,
    TerminalTurnStatus,
};

pub const RESET: &[u8] = b"\x1b[0m";
pub const DIM: &[u8] = b"\x1b[90m";
pub const THOUGHT: &[u8] = b"\x1b[90;3m";
pub const CYAN: &[u8] = b"\x1b[36m";
pub const YELLOW: &[u8] = b"\x1b[1;33m";
pub const MAGENTA: &[u8] = b"\x1b[35m";
pub const GREEN: &[u8] = b"\x1b[32m";
pub const RED: &[u8] = b"\x1b[31m";
pub const NEWLINE: &[u8] = b"\r\n";
pub const TRUNCATED_TEXT: &str = "… (truncated)";

pub const MAX_EVENT_PROMPT_BYTES: usize = 16 * 1024;
pub const MAX_STEP_INPUT_BYTES: usize = 8 * 1024;
pub const MAX_STEP_OUTPUT_BYTES: usize = 16 * 1024;
pub const MAX_STEP_DIFF_BYTES: usize = 16 * 1024;
pub const MAX_COMPLETED_TEXT_BYTES: usize = 64 * 1024;
pub const MAX_STEP_FILES: usize = 128;
pub const MAX_PLAN_ENTRIES: usize = 128;
const MAX_TITLE_BYTES: usize = 1024;
const MAX_ID_BYTES: usize = 256;
const MAX_JSON_DEPTH: usize = 16;

fn truncated_bytes() -> Vec<u8> {
    let mut out = Vec::with_capacity(DIM.len() + TRUNCATED_TEXT.len() + RESET.len());
    out.extend_from_slice(DIM);
    out.extend_from_slice(TRUNCATED_TEXT.as_bytes());
    out.extend_from_slice(RESET);
    out
}

fn control_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07\x1b]*(?:\x07|\x1b\\|$)|[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\u{009f}]",
        )
        .expect("valid ANSI control regex")
    })
}

pub fn normalize_crlf(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev_cr = false;
    for ch in text.chars() {
        if ch == '\n' && !prev_cr {
            out.push('\r');
        }
        out.push(ch);
        prev_cr = ch == '\r';
    }
    out
}

pub fn sanitize_text(text: &str) -> String {
    control_regex()
        .replace_all(text, "")
        .replace("\r\n", "\n")
        .replace('\r', "")
}

pub fn bound_utf8_text(text: &str, max_bytes: usize) -> (String, bool) {
    let cleaned = sanitize_text(text);
    if max_bytes == 0 {
        return (String::new(), !cleaned.is_empty());
    }
    if cleaned.len() <= max_bytes {
        return (cleaned, false);
    }
    let mut end = max_bytes;
    while end > 0 && !cleaned.is_char_boundary(end) {
        end -= 1;
    }
    (cleaned[..end].to_string(), true)
}

fn sanitize_json_value(value: &Value, depth: usize) -> Value {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => value.clone(),
        Value::String(s) => Value::String(sanitize_text(s)),
        Value::Array(items) => {
            if depth >= MAX_JSON_DEPTH {
                return Value::String(sanitize_text(&value.to_string()));
            }
            Value::Array(
                items
                    .iter()
                    .map(|item| sanitize_json_value(item, depth + 1))
                    .collect(),
            )
        }
        Value::Object(map) => {
            if depth >= MAX_JSON_DEPTH {
                return Value::String(sanitize_text(&value.to_string()));
            }
            let mut out = Map::with_capacity(map.len());
            for (k, v) in map {
                out.insert(sanitize_text(k), sanitize_json_value(v, depth + 1));
            }
            Value::Object(out)
        }
    }
}

pub fn bound_json_value(value: &Value, max_bytes: usize) -> Value {
    let sanitized = sanitize_json_value(value, 0);
    let serialized = serde_json::to_string(&sanitized).unwrap_or_default();
    if serialized.len() <= max_bytes {
        return sanitized;
    }
    let mut budget = max_bytes.saturating_sub(48);
    loop {
        let (preview, _) = bound_utf8_text(&serialized, budget);
        let wrapper = json!({
            "_truncated": true,
            "preview": preview,
        });
        let wrapped_len = serde_json::to_string(&wrapper)
            .map(|s| s.len())
            .unwrap_or(0);
        if wrapped_len <= max_bytes || budget == 0 {
            return wrapper;
        }
        let step = wrapped_len.saturating_sub(max_bytes).max(32);
        budget = budget.saturating_sub(step);
    }
}

fn sanitize_summary(summary: Option<ConfluaMcpSummary>) -> Option<ConfluaMcpSummary> {
    let s = summary?;
    let mut fields = BTreeMap::new();
    for (k, v) in s.fields {
        let (clean_key, _) = bound_utf8_text(&k, 128);
        if clean_key.is_empty() {
            continue;
        }
        let clean_val = match v {
            ConfluaMcpFieldValue::String(text) => {
                ConfluaMcpFieldValue::String(bound_utf8_text(&text, 512).0)
            }
            other => other,
        };
        fields.insert(clean_key, clean_val);
    }
    Some(ConfluaMcpSummary {
        tool: bound_utf8_text(&s.tool, 128).0,
        category: s.category,
        action_key: bound_utf8_text(&s.action_key, 128).0,
        fields,
    })
}

fn sanitize_files(
    files: Option<Vec<TerminalFileChange>>,
) -> (Option<Vec<TerminalFileChange>>, bool) {
    let Some(list) = files else {
        return (None, false);
    };
    let mut truncated = list.len() > MAX_STEP_FILES;
    let mut remaining_diff = MAX_STEP_DIFF_BYTES;
    let mut out = Vec::with_capacity(list.len().min(MAX_STEP_FILES));
    for entry in list.into_iter().take(MAX_STEP_FILES) {
        let (path, _) = bound_utf8_text(&entry.path, MAX_TITLE_BYTES);
        if path.is_empty() {
            continue;
        }
        let diff = match entry.diff {
            None => None,
            Some(raw) if remaining_diff > 0 => {
                let (clipped, was_clipped) = bound_utf8_text(&raw, remaining_diff);
                remaining_diff = remaining_diff.saturating_sub(clipped.len());
                if was_clipped {
                    truncated = true;
                }
                Some(clipped)
            }
            Some(_) => {
                truncated = true;
                None
            }
        };
        out.push(TerminalFileChange {
            path,
            action: entry.action,
            diff,
        });
    }
    (Some(out), truncated)
}

pub fn sanitize_event(event: TerminalActivityEvent) -> TerminalActivityEvent {
    match event {
        TerminalActivityEvent::TurnStarted {
            seq,
            ts,
            turn_id,
            prompt,
            has_images,
        } => TerminalActivityEvent::TurnStarted {
            seq,
            ts,
            turn_id: bound_utf8_text(&turn_id, MAX_ID_BYTES).0,
            prompt: prompt.map(|p| bound_utf8_text(&p, MAX_EVENT_PROMPT_BYTES).0),
            has_images,
        },
        TerminalActivityEvent::TurnFinished {
            seq,
            ts,
            turn_id,
            status,
            error,
            duration_ms,
        } => TerminalActivityEvent::TurnFinished {
            seq,
            ts,
            turn_id: bound_utf8_text(&turn_id, MAX_ID_BYTES).0,
            status,
            error: error.map(|e| bound_utf8_text(&e, MAX_STEP_OUTPUT_BYTES).0),
            duration_ms,
        },
        TerminalActivityEvent::ReasoningDelta {
            seq,
            ts,
            turn_id,
            item_id,
            delta,
        } => TerminalActivityEvent::ReasoningDelta {
            seq,
            ts,
            turn_id: bound_utf8_text(&turn_id, MAX_ID_BYTES).0,
            item_id: bound_utf8_text(&item_id, MAX_ID_BYTES).0,
            delta: bound_utf8_text(&delta, MAX_STEP_OUTPUT_BYTES).0,
        },
        TerminalActivityEvent::ReasoningCompleted {
            seq,
            ts,
            turn_id,
            item_id,
            text,
        } => TerminalActivityEvent::ReasoningCompleted {
            seq,
            ts,
            turn_id: bound_utf8_text(&turn_id, MAX_ID_BYTES).0,
            item_id: bound_utf8_text(&item_id, MAX_ID_BYTES).0,
            text: text.map(|t| bound_utf8_text(&t, MAX_COMPLETED_TEXT_BYTES).0),
        },
        TerminalActivityEvent::StepStarted {
            seq,
            ts,
            turn_id,
            item_id,
            kind,
            title,
            server,
            tool,
            input,
            conflua_summary,
        } => TerminalActivityEvent::StepStarted {
            seq,
            ts,
            turn_id: bound_utf8_text(&turn_id, MAX_ID_BYTES).0,
            item_id: bound_utf8_text(&item_id, MAX_ID_BYTES).0,
            kind,
            title: bound_utf8_text(&title, MAX_TITLE_BYTES).0,
            server: server.map(|s| bound_utf8_text(&s, MAX_ID_BYTES).0),
            tool: tool.map(|t| bound_utf8_text(&t, MAX_ID_BYTES).0),
            input: input.map(|v| bound_json_value(&v, MAX_STEP_INPUT_BYTES)),
            conflua_summary: sanitize_summary(conflua_summary),
        },
        TerminalActivityEvent::StepOutputDelta {
            seq,
            ts,
            turn_id,
            item_id,
            stream,
            delta,
            truncated,
        } => {
            let (clean_delta, clipped) = bound_utf8_text(&delta, MAX_STEP_OUTPUT_BYTES);
            TerminalActivityEvent::StepOutputDelta {
                seq,
                ts,
                turn_id: bound_utf8_text(&turn_id, MAX_ID_BYTES).0,
                item_id: bound_utf8_text(&item_id, MAX_ID_BYTES).0,
                stream,
                delta: clean_delta,
                truncated: if clipped { Some(true) } else { truncated },
            }
        }
        TerminalActivityEvent::StepFinished {
            seq,
            ts,
            turn_id,
            item_id,
            kind,
            status,
            title,
            exit_code,
            duration_ms,
            output,
            truncated,
            error,
            files,
            conflua_summary,
        } => {
            let (clean_output, output_clipped) = match output {
                Some(raw) => {
                    let (o, c) = bound_utf8_text(&raw, MAX_STEP_OUTPUT_BYTES);
                    (Some(o), c)
                }
                None => (None, false),
            };
            let (clean_files, files_clipped) = sanitize_files(files);
            TerminalActivityEvent::StepFinished {
                seq,
                ts,
                turn_id: bound_utf8_text(&turn_id, MAX_ID_BYTES).0,
                item_id: bound_utf8_text(&item_id, MAX_ID_BYTES).0,
                kind,
                status,
                title: title.map(|t| bound_utf8_text(&t, MAX_TITLE_BYTES).0),
                exit_code,
                duration_ms,
                output: clean_output,
                truncated: if output_clipped || files_clipped {
                    Some(true)
                } else {
                    truncated
                },
                error: error.map(|e| bound_utf8_text(&e, MAX_STEP_OUTPUT_BYTES).0),
                files: clean_files,
                conflua_summary: sanitize_summary(conflua_summary),
            }
        }
        TerminalActivityEvent::PlanUpdated {
            seq,
            ts,
            turn_id,
            entries,
        } => TerminalActivityEvent::PlanUpdated {
            seq,
            ts,
            turn_id: bound_utf8_text(&turn_id, MAX_ID_BYTES).0,
            entries: entries
                .into_iter()
                .take(MAX_PLAN_ENTRIES)
                .filter(|e| !e.text.is_empty())
                .map(|e| TerminalPlanEntry {
                    text: bound_utf8_text(&e.text, MAX_TITLE_BYTES).0,
                    status: e.status,
                })
                .collect(),
        },
        TerminalActivityEvent::AssistantDelta {
            seq,
            ts,
            turn_id,
            item_id,
            delta,
        } => TerminalActivityEvent::AssistantDelta {
            seq,
            ts,
            turn_id: bound_utf8_text(&turn_id, MAX_ID_BYTES).0,
            item_id: bound_utf8_text(&item_id, MAX_ID_BYTES).0,
            delta: bound_utf8_text(&delta, MAX_STEP_OUTPUT_BYTES).0,
        },
        TerminalActivityEvent::AssistantCompleted {
            seq,
            ts,
            turn_id,
            item_id,
            text,
        } => TerminalActivityEvent::AssistantCompleted {
            seq,
            ts,
            turn_id: bound_utf8_text(&turn_id, MAX_ID_BYTES).0,
            item_id: bound_utf8_text(&item_id, MAX_ID_BYTES).0,
            text: text.map(|t| bound_utf8_text(&t, MAX_COMPLETED_TEXT_BYTES).0),
        },
        TerminalActivityEvent::Error {
            seq,
            ts,
            message,
            turn_id,
            will_retry,
        } => TerminalActivityEvent::Error {
            seq,
            ts,
            message: bound_utf8_text(&message, MAX_STEP_OUTPUT_BYTES).0,
            turn_id: turn_id.map(|t| bound_utf8_text(&t, MAX_ID_BYTES).0),
            will_retry,
        },
    }
}

fn bounded_ansi_text(text: &str, max_bytes: usize) -> (Vec<u8>, bool) {
    let prefix: String = text.chars().take(max_bytes).collect();
    let stripped = control_regex().replace_all(&prefix, "");
    let normalized = normalize_crlf(&stripped);
    let was_char_truncated = prefix.len() < text.len();
    if normalized.len() > max_bytes {
        let mut end = max_bytes;
        while end > 0 && !normalized.is_char_boundary(end) {
            end -= 1;
        }
        return (normalized.as_bytes()[..end].to_vec(), true);
    }
    (normalized.into_bytes(), was_char_truncated)
}

pub fn render_styled(text: &str, style: &[u8], max_bytes: usize) -> Vec<u8> {
    let (data, truncated) = bounded_ansi_text(text, max_bytes);
    let mut out = Vec::with_capacity(data.len() + style.len() + RESET.len() + 32);
    if !style.is_empty() && !data.is_empty() {
        out.extend_from_slice(style);
        out.extend_from_slice(&data);
        out.extend_from_slice(RESET);
    } else {
        out.extend_from_slice(&data);
    }
    if truncated {
        out.extend_from_slice(&truncated_bytes());
    }
    out
}

pub fn render_line(text: &str, style: &[u8]) -> Vec<u8> {
    let mut out = render_styled(text, style, 16 * 1024);
    out.extend_from_slice(NEWLINE);
    out
}

fn separator() -> Vec<u8> {
    render_line(&"─".repeat(48), DIM)
}

fn prompt_summary_line(text: &str) -> Vec<u8> {
    let first_line = text.lines().next().unwrap_or("").trim_end_matches('\r');
    let summary_chars: String = first_line.chars().take(240).collect();
    let cleaned = normalize_crlf(&control_regex().replace_all(&summary_chars, ""));
    let truncated = first_line.chars().count() > 240;
    let mut out = Vec::new();
    out.extend_from_slice(CYAN);
    out.extend_from_slice("› ".as_bytes());
    out.extend_from_slice(cleaned.as_bytes());
    if truncated {
        out.extend_from_slice(&truncated_bytes());
    }
    out.extend_from_slice(RESET);
    out.extend_from_slice(NEWLINE);
    out
}

fn is_delta_event(event: &TerminalActivityEvent) -> bool {
    matches!(
        event,
        TerminalActivityEvent::ReasoningDelta { .. }
            | TerminalActivityEvent::AssistantDelta { .. }
            | TerminalActivityEvent::StepOutputDelta {
                stream: TerminalStepStream::Output,
                ..
            }
    )
}

pub fn render_event_to_ansi(event: &TerminalActivityEvent) -> Vec<u8> {
    let trunc = truncated_bytes();
    match event {
        TerminalActivityEvent::TurnStarted { prompt, .. } => {
            let mut out = separator();
            if let Some(text) = prompt.as_deref().filter(|t| !t.is_empty()) {
                out.extend_from_slice(&prompt_summary_line(text));
            }
            out
        }
        TerminalActivityEvent::TurnFinished {
            status,
            error,
            duration_ms,
            ..
        } => {
            let (mut label, style) = match status {
                TerminalTurnStatus::Failed => {
                    (format!("✗ {}", error.as_deref().unwrap_or("failed")), RED)
                }
                TerminalTurnStatus::Completed => ("completed".to_string(), DIM),
                TerminalTurnStatus::Cancelled => ("cancelled".to_string(), DIM),
            };
            if let Some(ms) = duration_ms {
                label.push_str(&format!(" ({ms} ms)"));
            }
            render_line(&label, style)
        }
        TerminalActivityEvent::ReasoningDelta { delta, .. } => {
            if delta.is_empty() {
                Vec::new()
            } else {
                render_styled(delta, THOUGHT, 16 * 1024)
            }
        }
        TerminalActivityEvent::ReasoningCompleted { text, .. } => {
            if let Some(t) = text.as_deref().filter(|s| !s.is_empty()) {
                render_line(t, THOUGHT)
            } else {
                Vec::new()
            }
        }
        TerminalActivityEvent::StepStarted {
            kind,
            title,
            server,
            tool,
            ..
        } => {
            let text = match kind {
                TerminalStepKind::Command => format!("$ {title}"),
                TerminalStepKind::FileChange => format!("✎ {title}"),
                TerminalStepKind::Mcp => match (server.as_deref(), tool.as_deref()) {
                    (Some(s), Some(t)) => format!("● mcp {s}.{t}"),
                    _ => format!("● mcp {title}"),
                },
                TerminalStepKind::WebSearch => {
                    format!("● web search {title}").trim_end().to_string()
                }
                TerminalStepKind::Tool => format!("● {title}"),
            };
            let style = if *kind == TerminalStepKind::FileChange {
                MAGENTA
            } else {
                YELLOW
            };
            render_line(&text, style)
        }
        TerminalActivityEvent::StepOutputDelta {
            stream,
            delta,
            truncated,
            ..
        } => {
            if *stream == TerminalStepStream::Progress {
                return if delta.is_empty() {
                    Vec::new()
                } else {
                    render_line(delta, DIM)
                };
            }
            let mut out = if delta.is_empty() {
                Vec::new()
            } else {
                render_styled(delta, &[], 16 * 1024)
            };
            if *truncated == Some(true) && !out.ends_with(&trunc) {
                out.extend_from_slice(&trunc);
            }
            out
        }
        TerminalActivityEvent::StepFinished {
            status,
            exit_code,
            duration_ms,
            output,
            truncated,
            error,
            files,
            ..
        } => {
            let mut out = Vec::new();
            if let Some(text) = output.as_deref().filter(|s| !s.is_empty()) {
                let mut rendered = render_line(text, &[]);
                if *truncated == Some(true) {
                    let mut suffix = trunc.clone();
                    suffix.extend_from_slice(NEWLINE);
                    if !rendered.ends_with(&suffix) {
                        rendered.extend_from_slice(&suffix);
                    }
                }
                out.extend_from_slice(&rendered);
            }
            if let Some(list) = files {
                for entry in list.iter().take(MAX_STEP_FILES) {
                    let action = serde_json::to_value(entry.action)
                        .ok()
                        .and_then(|v| v.as_str().map(ToOwned::to_owned))
                        .unwrap_or_else(|| "other".to_string());
                    out.extend_from_slice(&render_line(
                        &format!("  {action} {}", entry.path),
                        MAGENTA,
                    ));
                }
            }
            let (mut label, style) = if let Some(code) = exit_code {
                if *code != 0 {
                    (format!("✗ exit {code}"), RED)
                } else {
                    ("✓".to_string(), GREEN)
                }
            } else if *status == super::types::TerminalStepStatus::Failed {
                (format!("✗ {}", error.as_deref().unwrap_or("failed")), RED)
            } else {
                ("✓".to_string(), GREEN)
            };
            if let Some(ms) = duration_ms {
                label.push_str(&format!(" ({ms} ms)"));
            }
            out.extend_from_slice(&render_line(&label, style));
            out
        }
        TerminalActivityEvent::PlanUpdated { entries, .. } => {
            if entries.is_empty() {
                return Vec::new();
            }
            let mut out = render_line("Plan:", YELLOW);
            for entry in entries.iter().take(MAX_PLAN_ENTRIES) {
                if entry.text.is_empty() {
                    continue;
                }
                let mark = match entry.status {
                    TerminalPlanStatus::Completed => "✓",
                    TerminalPlanStatus::InProgress => "▶",
                    TerminalPlanStatus::Pending => "·",
                };
                out.extend_from_slice(&render_line(&format!("  {mark} {}", entry.text), &[]));
            }
            out
        }
        TerminalActivityEvent::AssistantDelta { delta, .. } => {
            if delta.is_empty() {
                Vec::new()
            } else {
                render_styled(delta, &[], 16 * 1024)
            }
        }
        TerminalActivityEvent::AssistantCompleted { text, .. } => {
            if let Some(t) = text.as_deref().filter(|s| !s.is_empty()) {
                render_line(t, &[])
            } else {
                Vec::new()
            }
        }
        TerminalActivityEvent::Error {
            message,
            will_retry,
            ..
        } => {
            let suffix = if *will_retry == Some(true) {
                " (retrying)"
            } else {
                ""
            };
            let msg = if message.is_empty() {
                "error"
            } else {
                message.as_str()
            };
            render_line(&format!("✗ {msg}{suffix}"), RED)
        }
    }
}

/// Stateful helper that inserts newlines cleanly between streaming deltas and block events.
#[derive(Debug, Default, Clone)]
pub struct AnsiEventStreamRenderer {
    open_delta_key: Option<(&'static str, String)>,
    line_open: bool,
}

impl AnsiEventStreamRenderer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn render_event(&mut self, event: &TerminalActivityEvent) -> Vec<u8> {
        let rendered = render_event_to_ansi(event);
        if is_delta_event(event) {
            if rendered.is_empty() {
                return Vec::new();
            }
            let item_id = match event {
                TerminalActivityEvent::ReasoningDelta { item_id, .. }
                | TerminalActivityEvent::AssistantDelta { item_id, .. }
                | TerminalActivityEvent::StepOutputDelta { item_id, .. } => item_id.as_str(),
                _ => "",
            };
            let delta_key = (event.event_type(), item_id.to_string());
            let mut out = Vec::with_capacity(rendered.len() + NEWLINE.len());
            if self.line_open
                && self
                    .open_delta_key
                    .as_ref()
                    .is_some_and(|existing| existing != &delta_key)
            {
                out.extend_from_slice(NEWLINE);
            }
            let check_slice = rendered.strip_suffix(RESET).unwrap_or(&rendered);
            self.line_open = !check_slice.ends_with(NEWLINE);
            self.open_delta_key = Some(delta_key);
            out.extend_from_slice(&rendered);
            return out;
        }

        if matches!(
            event,
            TerminalActivityEvent::ReasoningCompleted { .. }
                | TerminalActivityEvent::AssistantCompleted { .. }
        ) && rendered.is_empty()
        {
            if self.line_open {
                self.line_open = false;
                self.open_delta_key = None;
                return NEWLINE.to_vec();
            }
            return Vec::new();
        }

        let mut out = Vec::with_capacity(rendered.len() + NEWLINE.len());
        if !rendered.is_empty() && self.line_open {
            out.extend_from_slice(NEWLINE);
        }
        if !rendered.is_empty() {
            self.line_open = false;
            self.open_delta_key = None;
        }
        out.extend_from_slice(&rendered);
        out
    }
}

pub fn render_events_to_ansi<'a>(
    events: impl IntoIterator<Item = &'a TerminalActivityEvent>,
) -> Vec<u8> {
    let mut renderer = AnsiEventStreamRenderer::new();
    let mut out = Vec::new();
    for event in events {
        out.extend_from_slice(&renderer.render_event(event));
    }
    out
}

const MAX_MYERS_D: usize = 128;
const DIFF_CONTEXT_LINES: usize = 2;

#[derive(Clone, Copy)]
enum DiffOp<'a> {
    Equal(&'a str),
    Delete(&'a str),
    Insert(&'a str),
}

fn intern_lines<'a>(old_lines: &[&'a str], new_lines: &[&'a str]) -> (Vec<u32>, Vec<u32>) {
    let mut table: std::collections::HashMap<&'a str, u32> =
        std::collections::HashMap::with_capacity(old_lines.len().max(new_lines.len()));
    let mut next_id: u32 = 0;
    let mut intern = |line: &'a str| -> u32 {
        if let Some(&id) = table.get(line) {
            id
        } else {
            let id = next_id;
            next_id = next_id.saturating_add(1);
            table.insert(line, id);
            id
        }
    };
    let old_ids = old_lines.iter().map(|&l| intern(l)).collect();
    let new_ids = new_lines.iter().map(|&l| intern(l)).collect();
    (old_ids, new_ids)
}

/// Compute minimal line diff operations using line-interned Myers diff bounded to `MAX_MYERS_D`
/// (avoiding O(M*N) DP matrices on large files). Edits exceeding `MAX_MYERS_D` degrade cleanly
/// to O(M + N) delete-old / insert-new without allocating a 2D matrix.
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

    if mid_old.is_empty() {
        for &line in mid_new {
            ops.push(DiffOp::Insert(line));
        }
    } else if mid_new.is_empty() {
        for &line in mid_old {
            ops.push(DiffOp::Delete(line));
        }
    } else if let Some(mid_ops) = myers_diff_bounded(mid_old, mid_new, MAX_MYERS_D) {
        ops.extend(mid_ops);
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

fn myers_diff_bounded<'a>(
    mid_old: &[&'a str],
    mid_new: &[&'a str],
    max_edit_distance: usize,
) -> Option<Vec<DiffOp<'a>>> {
    let (a, b) = intern_lines(mid_old, mid_new);
    let n = a.len();
    let m = b.len();
    let max_d = (n + m).min(max_edit_distance);
    let offset = max_d as isize;
    let mut v = vec![0i32; 2 * max_d + 1];

    // Store compact diagonal slices for steps 0..found_d: step `s` saves diagonals `-(s)..=s`
    // (total across all steps bounded by `(max_d + 1)^2` i32s ≈ 66 KiB at max_d=128).
    let mut trace: Vec<i32> = Vec::new();
    let mut trace_starts: Vec<usize> = Vec::with_capacity(max_d + 1);
    let mut found_d: Option<usize> = None;

    for d in 0..=max_d {
        let d_isize = d as isize;
        let lo = (offset - d_isize) as usize;
        let hi = (offset + d_isize) as usize;
        trace_starts.push(trace.len());
        trace.extend_from_slice(&v[lo..=hi]);

        let mut k = -d_isize;
        while k <= d_isize {
            let idx = (offset + k) as usize;
            let mut x = if k == -d_isize || (k != d_isize && v[idx - 1] < v[idx + 1]) {
                v[idx + 1] as isize
            } else {
                v[idx - 1] as isize + 1
            };
            let mut y = x - k;
            while (x as usize) < n && (y as usize) < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[idx] = x as i32;
            if (x as usize) >= n && (y as usize) >= m {
                found_d = Some(d);
                break;
            }
            k += 2;
        }
        if found_d.is_some() {
            break;
        }
    }

    let d_final = found_d?;
    let mut rev_ops = Vec::with_capacity(n + m);
    let mut x = n as isize;
    let mut y = m as isize;

    for step in (1..=d_final).rev() {
        let step_isize = step as isize;
        // `trace[trace_starts[step]..]` holds `v` BEFORE step `step` (covering `-step..=step`).
        let base = trace_starts[step];
        let k = x - y;
        let prev_k = if k == -step_isize
            || (k != step_isize
                && trace[base + (k - 1 + step_isize) as usize]
                    < trace[base + (k + 1 + step_isize) as usize])
        {
            k + 1
        } else {
            k - 1
        };
        let prev_x = trace[base + (prev_k + step_isize) as usize] as isize;
        let prev_y = prev_x - prev_k;

        while x > prev_x && y > prev_y {
            rev_ops.push(DiffOp::Equal(mid_old[(x - 1) as usize]));
            x -= 1;
            y -= 1;
        }
        if x == prev_x {
            rev_ops.push(DiffOp::Insert(mid_new[(y - 1) as usize]));
            y -= 1;
        } else {
            rev_ops.push(DiffOp::Delete(mid_old[(x - 1) as usize]));
            x -= 1;
        }
    }

    while x > 0 && y > 0 {
        rev_ops.push(DiffOp::Equal(mid_old[(x - 1) as usize]));
        x -= 1;
        y -= 1;
    }
    rev_ops.reverse();
    Some(rev_ops)
}

/// Build a standard unified diff with `@@ -old_start,old_count +new_start,new_count @@` hunks
/// and 2 lines of context, bounded to `budget` UTF-8 bytes.
pub fn build_unified_diff(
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
