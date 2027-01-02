//! Native streaming aggregation state machine and `TerminalHub` bridge for 1-on-1 direct chats.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;

use super::ansi::bound_utf8_text;
use super::hub::{TerminalCapacityExceededError, TerminalEventSubscription, TerminalHub};
use super::types::{
    TerminalActivityEvent, TerminalPlanStatus, TerminalStepKind, TerminalStepStatus,
    TerminalTurnStatus,
};
use crate::traits::RuntimeKind;

pub use conflua_domain::models::{DirectStepKind, DirectStepStatus, DirectStepSummary};

const MAX_STEP_DETAIL_BYTES: usize = 4096;

fn utc_now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DirectTurnStatus {
    Streaming,
    Completed,
    Cancelled,
    Failed,
}

impl From<TerminalTurnStatus> for DirectTurnStatus {
    fn from(status: TerminalTurnStatus) -> Self {
        match status {
            TerminalTurnStatus::Completed => Self::Completed,
            TerminalTurnStatus::Cancelled => Self::Cancelled,
            TerminalTurnStatus::Failed => Self::Failed,
        }
    }
}

impl From<TerminalStepKind> for DirectStepKind {
    fn from(kind: TerminalStepKind) -> Self {
        match kind {
            TerminalStepKind::Command => Self::Command,
            TerminalStepKind::FileChange => Self::FileChange,
            TerminalStepKind::Mcp => Self::Mcp,
            TerminalStepKind::Tool => Self::Tool,
            TerminalStepKind::WebSearch => Self::WebSearch,
        }
    }
}

/// Read-only snapshot of an active (or just-finished) direct-chat turn, suitable for
/// reconnect/refresh replay and SSE state hydration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectActiveTurnSnapshot {
    pub channel_id: String,
    pub session_id: String,
    pub turn_id: String,
    pub runtime: RuntimeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub content: String,
    #[serde(default)]
    pub steps: Vec<DirectStepSummary>,
    pub status: DirectTurnStatus,
    pub started_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Deterministic terminal outcome emitted once when a direct-chat turn completes,
/// is cancelled, fails, or loses its runtime stream.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectTurnCompletion {
    pub channel_id: String,
    pub session_id: String,
    pub turn_id: String,
    pub runtime: RuntimeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub content: String,
    #[serde(default)]
    pub steps: Vec<DirectStepSummary>,
    pub status: DirectTurnStatus,
    pub started_at: String,
    pub finished_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Incremental direct-chat streaming event pushed to subscribers / SSE bridges.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DirectStreamEvent {
    #[serde(rename_all = "camelCase")]
    Started { snapshot: DirectActiveTurnSnapshot },
    #[serde(rename_all = "camelCase")]
    Delta {
        channel_id: String,
        session_id: String,
        turn_id: String,
        item_id: String,
        delta: String,
        content: String,
    },
    #[serde(rename_all = "camelCase")]
    Step {
        channel_id: String,
        session_id: String,
        turn_id: String,
        step: DirectStepSummary,
    },
    #[serde(rename_all = "camelCase")]
    Finished { completion: DirectTurnCompletion },
}

/// Initial metadata used to track a direct-chat turn.
#[derive(Debug, Clone)]
pub struct DirectTurnStart {
    pub channel_id: String,
    pub session_id: String,
    pub runtime: RuntimeKind,
    pub model: Option<String>,
    /// Optional explicit turn ID filter. Leave `None` when the runtime assigns its own turn ID
    /// (e.g. Claude's `claude-turn-N` or Codex's server-generated turn ID) and rely on `after_seq`.
    pub turn_id: Option<String>,
    /// Optional globally unique external turn ID (e.g. TSID) used for wire events,
    /// snapshots, `directMeta.turnId`, and persistence while keeping `turn_id` for runtime filtering.
    pub direct_turn_id: Option<String>,
    pub started_at: Option<String>,
}

pub type DirectStreamEventCallback = Arc<dyn Fn(DirectStreamEvent) + Send + Sync>;
pub type DirectTurnCompletionCallback = Arc<dyn Fn(DirectTurnCompletion) + Send + Sync>;

#[derive(Debug, Default)]
struct AssistantSegment {
    delta_text: String,
    completed_text: Option<String>,
}

impl AssistantSegment {
    fn effective_text(&self) -> &str {
        match self.completed_text.as_deref() {
            Some(done) if !done.is_empty() => done,
            _ => self.delta_text.as_str(),
        }
    }
}

/// Outcome returned when applying one `TerminalActivityEvent` to [`DirectTurnAggregator`].
#[derive(Debug, Default)]
pub struct ApplyOutcome {
    pub events: Vec<DirectStreamEvent>,
    pub completion: Option<DirectTurnCompletion>,
}

fn append_bounded(target: &mut Option<String>, chunk: &str) {
    if chunk.is_empty() {
        return;
    }
    let current = target.get_or_insert_with(String::new);
    if current.len() >= MAX_STEP_DETAIL_BYTES {
        return;
    }
    let remaining = MAX_STEP_DETAIL_BYTES.saturating_sub(current.len());
    let (clipped, _) = bound_utf8_text(chunk, remaining);
    current.push_str(&clipped);
}

fn set_bounded(text: &str) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    let (clipped, _) = bound_utf8_text(text, MAX_STEP_DETAIL_BYTES);
    (!clipped.is_empty()).then_some(clipped)
}

/// Pure, synchronous state machine that aggregates a single direct-chat turn's
/// `TerminalActivityEvent` stream across all four runtimes (Codex, Antigravity, Grok, Claude).
///
/// Multi-segment assistant text produced before/after tool calls is joined in `item_id`
/// discovery order with `"\n\n"` separators while preventing duplicate concatenation when
/// runtimes emit `AssistantDelta` followed by `AssistantCompleted` (with or without `text`),
/// only `AssistantCompleted`, or only `AssistantDelta`.
pub struct DirectTurnAggregator {
    channel_id: String,
    session_id: String,
    runtime: RuntimeKind,
    model: Option<String>,
    public_turn_id: Option<String>,
    bound_turn_id: Option<String>,
    started_at: String,
    emitted_started: bool,
    segment_order: Vec<String>,
    segments: HashMap<String, AssistantSegment>,
    cached_content: String,
    step_order: Vec<String>,
    steps: HashMap<String, DirectStepSummary>,
    status: DirectTurnStatus,
    error: Option<String>,
    finished: bool,
}

impl DirectTurnAggregator {
    pub fn new(start: DirectTurnStart) -> Self {
        let public_turn_id = start
            .direct_turn_id
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty());
        Self {
            channel_id: start.channel_id,
            session_id: start.session_id,
            runtime: start.runtime,
            model: start.model,
            public_turn_id,
            bound_turn_id: start.turn_id,
            started_at: start.started_at.unwrap_or_else(utc_now_iso),
            emitted_started: false,
            segment_order: Vec::new(),
            segments: HashMap::new(),
            cached_content: String::new(),
            step_order: Vec::new(),
            steps: HashMap::new(),
            status: DirectTurnStatus::Streaming,
            error: None,
            finished: false,
        }
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    pub fn channel_id(&self) -> &str {
        &self.channel_id
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn content(&self) -> &str {
        &self.cached_content
    }

    pub fn snapshot(&self) -> DirectActiveTurnSnapshot {
        DirectActiveTurnSnapshot {
            channel_id: self.channel_id.clone(),
            session_id: self.session_id.clone(),
            turn_id: self.effective_turn_id(),
            runtime: self.runtime,
            model: self.model.clone(),
            content: self.cached_content.clone(),
            steps: self.ordered_steps(),
            status: self.status,
            started_at: self.started_at.clone(),
            error: self.error.clone(),
        }
    }

    fn effective_turn_id(&self) -> String {
        self.public_turn_id
            .clone()
            .or_else(|| self.bound_turn_id.clone())
            .unwrap_or_default()
    }

    fn ordered_steps(&self) -> Vec<DirectStepSummary> {
        self.step_order
            .iter()
            .filter_map(|id| self.steps.get(id).cloned())
            .collect()
    }

    fn matches_or_binds_turn(
        &mut self,
        ev_turn_id: &str,
        out: &mut Vec<DirectStreamEvent>,
    ) -> bool {
        match self.bound_turn_id.as_deref() {
            Some(expected) if expected != ev_turn_id => return false,
            Some(_) => {}
            None => {
                self.bound_turn_id = Some(ev_turn_id.to_string());
            }
        }
        if !self.emitted_started {
            self.emitted_started = true;
            out.push(DirectStreamEvent::Started {
                snapshot: self.snapshot(),
            });
        }
        true
    }

    fn rebuild_content(&self, finalize: bool) -> String {
        let mut out = String::new();
        let mut count = 0usize;
        for id in &self.segment_order {
            let Some(seg) = self.segments.get(id) else {
                continue;
            };
            let raw = seg.effective_text();
            if raw.trim().is_empty() {
                continue;
            }
            if count == 0 {
                if finalize {
                    out.push_str(raw.trim());
                } else {
                    out.push_str(raw);
                }
            } else {
                let prev_trimmed = out.trim_end_matches(['\r', '\n']);
                let new_len = prev_trimmed.len();
                out.truncate(new_len);
                out.push_str("\n\n");
                let piece = if finalize {
                    raw.trim()
                } else {
                    raw.trim_start_matches(['\r', '\n'])
                };
                out.push_str(piece);
            }
            count += 1;
        }
        if finalize {
            out.trim().to_string()
        } else {
            out
        }
    }

    fn ensure_segment_slot(&mut self, item_id: &str) -> &mut AssistantSegment {
        if !self.segments.contains_key(item_id) {
            self.segment_order.push(item_id.to_string());
            self.segments
                .insert(item_id.to_string(), AssistantSegment::default());
        }
        self.segments.get_mut(item_id).expect("inserted")
    }

    fn emit_content_update(&mut self, item_id: &str, out: &mut Vec<DirectStreamEvent>) {
        let next = self.rebuild_content(false);
        if next == self.cached_content {
            return;
        }
        let delta = if let Some(suffix) = next.strip_prefix(&self.cached_content) {
            suffix.to_string()
        } else {
            next.clone()
        };
        self.cached_content = next.clone();
        if !delta.is_empty() {
            out.push(DirectStreamEvent::Delta {
                channel_id: self.channel_id.clone(),
                session_id: self.session_id.clone(),
                turn_id: self.effective_turn_id(),
                item_id: item_id.to_string(),
                delta,
                content: next,
            });
        }
    }

    fn upsert_step(
        &mut self,
        item_id: &str,
        init: impl FnOnce() -> DirectStepSummary,
        update: impl FnOnce(&mut DirectStepSummary),
    ) -> DirectStepSummary {
        if !self.steps.contains_key(item_id) {
            self.step_order.push(item_id.to_string());
            self.steps.insert(item_id.to_string(), init());
        }
        let entry = self.steps.get_mut(item_id).expect("inserted");
        update(entry);
        entry.clone()
    }

    fn close_running_steps(&mut self, status: DirectStepStatus, error: Option<&str>) {
        for id in &self.step_order {
            if let Some(step) = self.steps.get_mut(id) {
                if step.status == DirectStepStatus::Running {
                    step.status = status;
                    if status == DirectStepStatus::Failed && step.error.is_none() {
                        step.error = error.map(ToOwned::to_owned);
                    }
                }
            }
        }
    }

    fn finalize(
        &mut self,
        status: DirectTurnStatus,
        error: Option<String>,
        duration_ms: Option<i64>,
    ) -> DirectTurnCompletion {
        self.finished = true;
        self.status = status;
        if let Some(err) = error {
            self.error = Some(err);
        }
        match status {
            DirectTurnStatus::Completed => {
                self.close_running_steps(DirectStepStatus::Completed, None);
            }
            DirectTurnStatus::Cancelled => {
                let err_hint = self.error.clone().or_else(|| Some("cancelled".to_string()));
                self.close_running_steps(DirectStepStatus::Failed, err_hint.as_deref());
            }
            DirectTurnStatus::Failed => {
                let err_hint = self.error.clone().or_else(|| Some("failed".to_string()));
                self.close_running_steps(DirectStepStatus::Failed, err_hint.as_deref());
            }
            DirectTurnStatus::Streaming => {}
        }
        self.cached_content = self.rebuild_content(true);
        DirectTurnCompletion {
            channel_id: self.channel_id.clone(),
            session_id: self.session_id.clone(),
            turn_id: self.effective_turn_id(),
            runtime: self.runtime,
            model: self.model.clone(),
            content: self.cached_content.clone(),
            steps: self.ordered_steps(),
            status: self.status,
            started_at: self.started_at.clone(),
            finished_at: utc_now_iso(),
            duration_ms,
            error: self.error.clone(),
        }
    }

    /// Apply a single [`TerminalActivityEvent`] and return any incremental stream events
    /// plus a deterministic [`DirectTurnCompletion`] if the turn reached a terminal state.
    pub fn apply_event(&mut self, event: &TerminalActivityEvent) -> ApplyOutcome {
        if self.finished {
            return ApplyOutcome::default();
        }
        let mut out = ApplyOutcome::default();
        match event {
            TerminalActivityEvent::TurnStarted { turn_id, .. } => {
                self.matches_or_binds_turn(turn_id, &mut out.events);
            }
            TerminalActivityEvent::TurnFinished {
                turn_id,
                status,
                error,
                duration_ms,
                ..
            } => {
                if !self.matches_or_binds_turn(turn_id, &mut out.events) {
                    return out;
                }
                let completion =
                    self.finalize(DirectTurnStatus::from(*status), error.clone(), *duration_ms);
                out.events.push(DirectStreamEvent::Finished {
                    completion: completion.clone(),
                });
                out.completion = Some(completion);
            }
            TerminalActivityEvent::ReasoningDelta {
                turn_id,
                item_id,
                delta,
                ..
            } => {
                if !self.matches_or_binds_turn(turn_id, &mut out.events) {
                    return out;
                }
                let step = self.upsert_step(
                    item_id,
                    || DirectStepSummary {
                        item_id: item_id.clone(),
                        kind: DirectStepKind::Reasoning,
                        title: "思考".to_string(),
                        status: DirectStepStatus::Running,
                        detail: None,
                        error: None,
                        duration_ms: None,
                        exit_code: None,
                        conflua_summary: None,
                        plan_entries: Vec::new(),
                    },
                    |s| {
                        append_bounded(&mut s.detail, delta);
                    },
                );
                out.events.push(DirectStreamEvent::Step {
                    channel_id: self.channel_id.clone(),
                    session_id: self.session_id.clone(),
                    turn_id: self.effective_turn_id(),
                    step,
                });
            }
            TerminalActivityEvent::ReasoningCompleted {
                turn_id,
                item_id,
                text,
                ..
            } => {
                if !self.matches_or_binds_turn(turn_id, &mut out.events) {
                    return out;
                }
                let step = self.upsert_step(
                    item_id,
                    || DirectStepSummary {
                        item_id: item_id.clone(),
                        kind: DirectStepKind::Reasoning,
                        title: "思考".to_string(),
                        status: DirectStepStatus::Completed,
                        detail: None,
                        error: None,
                        duration_ms: None,
                        exit_code: None,
                        conflua_summary: None,
                        plan_entries: Vec::new(),
                    },
                    |s| {
                        s.status = DirectStepStatus::Completed;
                        if let Some(t) = text.as_deref().filter(|t| !t.is_empty()) {
                            s.detail = set_bounded(t);
                        }
                    },
                );
                out.events.push(DirectStreamEvent::Step {
                    channel_id: self.channel_id.clone(),
                    session_id: self.session_id.clone(),
                    turn_id: self.effective_turn_id(),
                    step,
                });
            }
            TerminalActivityEvent::StepStarted {
                turn_id,
                item_id,
                kind,
                title,
                conflua_summary,
                ..
            } => {
                if !self.matches_or_binds_turn(turn_id, &mut out.events) {
                    return out;
                }
                let mapped_kind = DirectStepKind::from(*kind);
                let step = self.upsert_step(
                    item_id,
                    || DirectStepSummary {
                        item_id: item_id.clone(),
                        kind: mapped_kind,
                        title: title.clone(),
                        status: DirectStepStatus::Running,
                        detail: None,
                        error: None,
                        duration_ms: None,
                        exit_code: None,
                        conflua_summary: conflua_summary.clone(),
                        plan_entries: Vec::new(),
                    },
                    |s| {
                        s.kind = mapped_kind;
                        if !title.trim().is_empty() {
                            s.title = title.clone();
                        }
                        s.status = DirectStepStatus::Running;
                        if conflua_summary.is_some() {
                            s.conflua_summary = conflua_summary.clone();
                        }
                    },
                );
                out.events.push(DirectStreamEvent::Step {
                    channel_id: self.channel_id.clone(),
                    session_id: self.session_id.clone(),
                    turn_id: self.effective_turn_id(),
                    step,
                });
            }
            TerminalActivityEvent::StepOutputDelta {
                turn_id,
                item_id,
                delta,
                ..
            } => {
                if !self.matches_or_binds_turn(turn_id, &mut out.events) {
                    return out;
                }
                let step = self.upsert_step(
                    item_id,
                    || DirectStepSummary {
                        item_id: item_id.clone(),
                        kind: DirectStepKind::Tool,
                        title: "tool".to_string(),
                        status: DirectStepStatus::Running,
                        detail: None,
                        error: None,
                        duration_ms: None,
                        exit_code: None,
                        conflua_summary: None,
                        plan_entries: Vec::new(),
                    },
                    |s| {
                        append_bounded(&mut s.detail, delta);
                    },
                );
                out.events.push(DirectStreamEvent::Step {
                    channel_id: self.channel_id.clone(),
                    session_id: self.session_id.clone(),
                    turn_id: self.effective_turn_id(),
                    step,
                });
            }
            TerminalActivityEvent::StepFinished {
                turn_id,
                item_id,
                kind,
                status,
                title,
                exit_code,
                duration_ms,
                output,
                error,
                conflua_summary,
                ..
            } => {
                if !self.matches_or_binds_turn(turn_id, &mut out.events) {
                    return out;
                }
                let mapped_kind = DirectStepKind::from(*kind);
                let mapped_status = match status {
                    TerminalStepStatus::Completed => DirectStepStatus::Completed,
                    TerminalStepStatus::Failed => DirectStepStatus::Failed,
                };
                let step = self.upsert_step(
                    item_id,
                    || DirectStepSummary {
                        item_id: item_id.clone(),
                        kind: mapped_kind,
                        title: title
                            .clone()
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or_else(|| "tool".to_string()),
                        status: mapped_status,
                        detail: None,
                        error: None,
                        duration_ms: None,
                        exit_code: None,
                        conflua_summary: None,
                        plan_entries: Vec::new(),
                    },
                    |s| {
                        s.kind = mapped_kind;
                        s.status = mapped_status;
                        if let Some(t) = title.as_deref().filter(|t| !t.trim().is_empty()) {
                            s.title = t.to_string();
                        }
                        if exit_code.is_some() {
                            s.exit_code = *exit_code;
                        }
                        if duration_ms.is_some() {
                            s.duration_ms = *duration_ms;
                        }
                        if let Some(text) = output.as_deref().filter(|t| !t.is_empty()) {
                            s.detail = set_bounded(text);
                        }
                        if error.is_some() {
                            s.error = error.clone();
                        }
                        if conflua_summary.is_some() {
                            s.conflua_summary = conflua_summary.clone();
                        }
                    },
                );
                out.events.push(DirectStreamEvent::Step {
                    channel_id: self.channel_id.clone(),
                    session_id: self.session_id.clone(),
                    turn_id: self.effective_turn_id(),
                    step,
                });
            }
            TerminalActivityEvent::PlanUpdated {
                turn_id, entries, ..
            } => {
                if !self.matches_or_binds_turn(turn_id, &mut out.events) {
                    return out;
                }
                let plan_item_id = format!("{}-plan", self.effective_turn_id());
                let all_done = !entries.is_empty()
                    && entries
                        .iter()
                        .all(|e| e.status == TerminalPlanStatus::Completed);
                let step_status = if all_done {
                    DirectStepStatus::Completed
                } else {
                    DirectStepStatus::Running
                };
                let step = self.upsert_step(
                    &plan_item_id,
                    || DirectStepSummary {
                        item_id: plan_item_id.clone(),
                        kind: DirectStepKind::Plan,
                        title: "执行计划".to_string(),
                        status: step_status,
                        detail: None,
                        error: None,
                        duration_ms: None,
                        exit_code: None,
                        conflua_summary: None,
                        plan_entries: entries.clone(),
                    },
                    |s| {
                        s.status = step_status;
                        s.plan_entries = entries.clone();
                    },
                );
                out.events.push(DirectStreamEvent::Step {
                    channel_id: self.channel_id.clone(),
                    session_id: self.session_id.clone(),
                    turn_id: self.effective_turn_id(),
                    step,
                });
            }
            TerminalActivityEvent::AssistantDelta {
                turn_id,
                item_id,
                delta,
                ..
            } => {
                if !self.matches_or_binds_turn(turn_id, &mut out.events) {
                    return out;
                }
                if delta.is_empty() {
                    return out;
                }
                let seg = self.ensure_segment_slot(item_id);
                seg.delta_text.push_str(delta);
                self.emit_content_update(item_id, &mut out.events);
            }
            TerminalActivityEvent::AssistantCompleted {
                turn_id,
                item_id,
                text,
                ..
            } => {
                if !self.matches_or_binds_turn(turn_id, &mut out.events) {
                    return out;
                }
                let seg = self.ensure_segment_slot(item_id);
                if let Some(done_text) = text.as_deref().filter(|t| !t.is_empty()) {
                    seg.completed_text = Some(done_text.to_string());
                    self.emit_content_update(item_id, &mut out.events);
                }
            }
            TerminalActivityEvent::Error {
                message,
                turn_id,
                will_retry,
                ..
            } => {
                if let (Some(expected), Some(actual)) =
                    (self.bound_turn_id.as_deref(), turn_id.as_deref())
                {
                    if expected != actual {
                        return out;
                    }
                }
                if *will_retry == Some(true) {
                    return out;
                }
                if let Some(tid) = turn_id.as_deref() {
                    if !self.matches_or_binds_turn(tid, &mut out.events) {
                        return out;
                    }
                } else if !self.emitted_started {
                    self.emitted_started = true;
                    out.events.push(DirectStreamEvent::Started {
                        snapshot: self.snapshot(),
                    });
                }
                let completion =
                    self.finalize(DirectTurnStatus::Failed, Some(message.clone()), None);
                out.events.push(DirectStreamEvent::Finished {
                    completion: completion.clone(),
                });
                out.completion = Some(completion);
            }
        }
        out
    }

    /// Deterministically finalize the turn as `Cancelled`, preserving any already-aggregated
    /// assistant text and steps. Returns `None` if the turn was already finalized.
    pub fn finish_cancelled(&mut self, reason: Option<String>) -> Option<DirectTurnCompletion> {
        if self.finished {
            return None;
        }
        Some(self.finalize(DirectTurnStatus::Cancelled, reason, None))
    }

    /// Deterministically finalize the turn as `Failed` due to transport/process disconnect,
    /// preserving any already-aggregated assistant text and steps. Returns `None` if already finalized.
    pub fn finish_disconnected(
        &mut self,
        reason: impl Into<String>,
    ) -> Option<DirectTurnCompletion> {
        if self.finished {
            return None;
        }
        Some(self.finalize(DirectTurnStatus::Failed, Some(reason.into()), None))
    }
}

struct ActiveTurnEntry {
    turn_seq: u64,
    session_id: String,
    aggregator: DirectTurnAggregator,
    on_event: DirectStreamEventCallback,
    on_complete: DirectTurnCompletionCallback,
    stop_tx: Option<oneshot::Sender<()>>,
}

struct BridgeInner {
    next_seq: u64,
    active: HashMap<String, ActiveTurnEntry>,
}

/// Async coordinator subscribing to [`TerminalHub`] activity events for active direct-chat
/// channels, maintaining read-only reconnect snapshots, pushing incremental stream events,
/// and guaranteeing at-most-once [`DirectTurnCompletion`] on finish, cancel, error, or disconnect.
#[derive(Clone, Default)]
pub struct DirectStreamBridge {
    inner: Arc<Mutex<BridgeInner>>,
}

impl Default for BridgeInner {
    fn default() -> Self {
        Self {
            next_seq: 1,
            active: HashMap::new(),
        }
    }
}

impl DirectStreamBridge {
    pub fn new() -> Self {
        Self::default()
    }

    /// Capture the current latest event sequence number for `session_id` before calling `deliver`.
    pub fn capture_session_cursor(hub: &TerminalHub, session_id: &str) -> u64 {
        hub.latest_event_seq(session_id)
    }

    /// Return a read-only snapshot of the active direct-chat turn on `channel_id`, if any.
    pub fn active_snapshot(&self, channel_id: &str) -> Option<DirectActiveTurnSnapshot> {
        let guard = self.inner.lock().ok()?;
        guard
            .active
            .get(channel_id)
            .map(|entry| entry.aggregator.snapshot())
    }

    pub fn active_channel_ids(&self) -> Vec<String> {
        self.inner
            .lock()
            .map(|g| g.active.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// Subscribe to `hub` for `start.session_id` immediately (capturing all events with
    /// `seq > after_seq`), register the turn under `start.channel_id`, and spawn a background
    /// task that drives `on_event` and at-most-once `on_complete`.
    ///
    /// If an older turn is still active on `start.channel_id`, it is deterministically cancelled
    /// (`"superseded by a new turn"`) and its callbacks run outside internal locks before returning.
    pub fn start_turn(
        &self,
        hub: &TerminalHub,
        start: DirectTurnStart,
        after_seq: u64,
        on_event: DirectStreamEventCallback,
        on_complete: DirectTurnCompletionCallback,
    ) -> Result<(), TerminalCapacityExceededError> {
        let sub = hub.subscribe_events(&start.session_id)?;
        let channel_id = start.channel_id.clone();
        let session_id = start.session_id.clone();
        let (stop_tx, stop_rx) = oneshot::channel();

        let (turn_seq, superseded) = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let prev = guard.active.remove(&channel_id).and_then(|mut old| {
                if let Some(tx) = old.stop_tx.take() {
                    let _ = tx.send(());
                }
                let completion = old
                    .aggregator
                    .finish_cancelled(Some("superseded by a new turn".to_string()))?;
                Some((completion, old.on_event, old.on_complete))
            });
            let seq = guard.next_seq;
            guard.next_seq += 1;
            guard.active.insert(
                channel_id.clone(),
                ActiveTurnEntry {
                    turn_seq: seq,
                    session_id,
                    aggregator: DirectTurnAggregator::new(start),
                    on_event,
                    on_complete,
                    stop_tx: Some(stop_tx),
                },
            );
            (seq, prev)
        };

        if let Some((completion, old_on_event, old_on_complete)) = superseded {
            old_on_event(DirectStreamEvent::Finished {
                completion: completion.clone(),
            });
            old_on_complete(completion);
        }

        let bridge = self.clone();
        tokio::spawn(async move {
            bridge
                .run_watcher(channel_id, turn_seq, after_seq, sub, stop_rx)
                .await;
        });
        Ok(())
    }

    /// Deterministically cancel the active turn on `channel_id`, if any, invoking its
    /// `on_event(Finished)` and `on_complete` callbacks outside internal locks.
    pub fn cancel_channel(
        &self,
        channel_id: &str,
        reason: Option<String>,
    ) -> Option<DirectTurnCompletion> {
        let taken = {
            let mut guard = self.inner.lock().ok()?;
            let mut entry = guard.active.remove(channel_id)?;
            if let Some(tx) = entry.stop_tx.take() {
                let _ = tx.send(());
            }
            let completion = entry.aggregator.finish_cancelled(reason)?;
            Some((completion, entry.on_event, entry.on_complete))
        }?;
        let (completion, on_event, on_complete) = taken;
        on_event(DirectStreamEvent::Finished {
            completion: completion.clone(),
        });
        on_complete(completion.clone());
        Some(completion)
    }

    /// Deterministically fail the active turn on `channel_id` due to runtime/transport disconnect.
    pub fn finish_channel_disconnected(
        &self,
        channel_id: &str,
        reason: impl Into<String>,
    ) -> Option<DirectTurnCompletion> {
        let reason_str = reason.into();
        let taken = {
            let mut guard = self.inner.lock().ok()?;
            let mut entry = guard.active.remove(channel_id)?;
            if let Some(tx) = entry.stop_tx.take() {
                let _ = tx.send(());
            }
            let completion = entry.aggregator.finish_disconnected(reason_str)?;
            Some((completion, entry.on_event, entry.on_complete))
        }?;
        let (completion, on_event, on_complete) = taken;
        on_event(DirectStreamEvent::Finished {
            completion: completion.clone(),
        });
        on_complete(completion.clone());
        Some(completion)
    }

    /// Deterministically fail all active turns attached to `session_id` due to runtime disconnect.
    pub fn finish_session_disconnected(
        &self,
        session_id: &str,
        reason: impl Into<String>,
    ) -> Vec<DirectTurnCompletion> {
        let reason_str = reason.into();
        let entries: Vec<(
            DirectTurnCompletion,
            DirectStreamEventCallback,
            DirectTurnCompletionCallback,
        )> = {
            let Ok(mut guard) = self.inner.lock() else {
                return Vec::new();
            };
            let keys: Vec<String> = guard
                .active
                .iter()
                .filter(|(_, entry)| entry.session_id.eq_ignore_ascii_case(session_id))
                .map(|(k, _)| k.clone())
                .collect();
            let mut out = Vec::with_capacity(keys.len());
            for key in keys {
                if let Some(mut entry) = guard.active.remove(&key) {
                    if let Some(tx) = entry.stop_tx.take() {
                        let _ = tx.send(());
                    }
                    if let Some(completion) =
                        entry.aggregator.finish_disconnected(reason_str.clone())
                    {
                        out.push((completion, entry.on_event, entry.on_complete));
                    }
                }
            }
            out
        };
        let mut completions = Vec::with_capacity(entries.len());
        for (completion, on_event, on_complete) in entries {
            on_event(DirectStreamEvent::Finished {
                completion: completion.clone(),
            });
            on_complete(completion.clone());
            completions.push(completion);
        }
        completions
    }

    fn apply_if_current(
        &self,
        channel_id: &str,
        turn_seq: u64,
        event: &TerminalActivityEvent,
    ) -> (
        Vec<DirectStreamEvent>,
        Option<DirectTurnCompletion>,
        Option<DirectStreamEventCallback>,
        Option<DirectTurnCompletionCallback>,
    ) {
        let Ok(mut guard) = self.inner.lock() else {
            return (Vec::new(), None, None, None);
        };
        let matches = guard
            .active
            .get(channel_id)
            .is_some_and(|e| e.turn_seq == turn_seq);
        if !matches {
            return (Vec::new(), None, None, None);
        }
        let outcome = {
            let entry = guard.active.get_mut(channel_id).expect("checked");
            entry.aggregator.apply_event(event)
        };
        if let Some(completion) = outcome.completion {
            let removed = guard.active.remove(channel_id).expect("checked");
            return (
                outcome.events,
                Some(completion),
                Some(removed.on_event),
                Some(removed.on_complete),
            );
        }
        let on_event = guard
            .active
            .get(channel_id)
            .map(|e| Arc::clone(&e.on_event));
        (outcome.events, None, on_event, None)
    }

    fn disconnect_if_current(
        &self,
        channel_id: &str,
        turn_seq: u64,
        reason: &str,
    ) -> Option<(
        DirectTurnCompletion,
        DirectStreamEventCallback,
        DirectTurnCompletionCallback,
    )> {
        let mut guard = self.inner.lock().ok()?;
        let matches = guard
            .active
            .get(channel_id)
            .is_some_and(|e| e.turn_seq == turn_seq);
        if !matches {
            return None;
        }
        let mut entry = guard.active.remove(channel_id)?;
        let completion = entry.aggregator.finish_disconnected(reason)?;
        Some((completion, entry.on_event, entry.on_complete))
    }

    async fn run_watcher(
        self,
        channel_id: String,
        turn_seq: u64,
        after_seq: u64,
        mut sub: TerminalEventSubscription,
        mut stop_rx: oneshot::Receiver<()>,
    ) {
        // 1. Drain buffered events newer than `after_seq` captured atomically on subscribe.
        let initial = std::mem::take(&mut sub.initial_events);
        for ev in initial {
            if ev.seq() <= after_seq {
                continue;
            }
            let (events, completion, on_event, on_complete) =
                self.apply_if_current(&channel_id, turn_seq, &ev);
            if let Some(cb) = on_event {
                for stream_ev in events {
                    cb(stream_ev);
                }
            }
            if let (Some(done), Some(cb)) = (completion, on_complete) {
                cb(done);
                return;
            }
        }

        // 2. Consume live events until terminal event, external stop signal, or hub close.
        loop {
            tokio::select! {
                _ = &mut stop_rx => {
                    return;
                }
                next = sub.recv_serialized() => {
                    match next {
                        Some((ev, _)) => {
                            if ev.seq() <= after_seq {
                                continue;
                            }
                            let (events, completion, on_event, on_complete) =
                                self.apply_if_current(&channel_id, turn_seq, &ev);
                            if let Some(cb) = on_event {
                                for stream_ev in events {
                                    cb(stream_ev);
                                }
                            }
                            if let (Some(done), Some(cb)) = (completion, on_complete) {
                                cb(done);
                                return;
                            }
                        }
                        None => {
                            if let Some((completion, on_event, on_complete)) =
                                self.disconnect_if_current(
                                    &channel_id,
                                    turn_seq,
                                    "terminal stream closed",
                                )
                            {
                                on_event(DirectStreamEvent::Finished {
                                    completion: completion.clone(),
                                });
                                on_complete(completion);
                            }
                            return;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use super::*;
    use crate::terminal::{ConfluaMcpCategory, ConfluaMcpFieldValue, TerminalPlanEntry};

    fn make_start(channel_id: &str, session_id: &str, runtime: RuntimeKind) -> DirectTurnStart {
        DirectTurnStart {
            channel_id: channel_id.into(),
            session_id: session_id.into(),
            runtime,
            model: Some("test-model".into()),
            turn_id: None,
            direct_turn_id: None,
            started_at: Some("2027-01-02T01:00:00.000Z".into()),
        }
    }

    #[test]
    fn aggregator_dedups_delta_plus_completed_and_joins_multi_segments_with_double_newline() {
        let mut agg = DirectTurnAggregator::new(make_start("ch1", "s1", RuntimeKind::Codex));
        let mut deltas = Vec::new();
        let mut push = |ev: TerminalActivityEvent| {
            let outcome = agg.apply_event(&ev);
            for stream_ev in outcome.events {
                if let DirectStreamEvent::Delta { delta, .. } = stream_ev {
                    deltas.push(delta);
                }
            }
            outcome.completion
        };

        assert!(push(TerminalActivityEvent::TurnStarted {
            seq: 1,
            ts: String::new(),
            turn_id: "t1".into(),
            prompt: Some("go".into()),
            has_images: None,
        })
        .is_none());

        // Segment 1: AssistantDelta followed by AssistantCompleted { text: Some(...) } (same text)
        push(TerminalActivityEvent::AssistantDelta {
            seq: 2,
            ts: String::new(),
            turn_id: "t1".into(),
            item_id: "m1".into(),
            delta: "先查一下".into(),
        });
        push(TerminalActivityEvent::AssistantDelta {
            seq: 3,
            ts: String::new(),
            turn_id: "t1".into(),
            item_id: "m1".into(),
            delta: "房间列表。".into(),
        });
        push(TerminalActivityEvent::AssistantCompleted {
            seq: 4,
            ts: String::new(),
            turn_id: "t1".into(),
            item_id: "m1".into(),
            text: Some("先查一下房间列表。".into()),
        });
        // Duplicate AssistantCompleted for same item_id must be ignored.
        push(TerminalActivityEvent::AssistantCompleted {
            seq: 5,
            ts: String::new(),
            turn_id: "t1".into(),
            item_id: "m1".into(),
            text: Some("先查一下房间列表。".into()),
        });

        // Tool call with conflua_summary between segments.
        push(TerminalActivityEvent::StepStarted {
            seq: 6,
            ts: String::new(),
            turn_id: "t1".into(),
            item_id: "tool-1".into(),
            kind: TerminalStepKind::Mcp,
            title: "conflua.room_list".into(),
            server: Some("conflua".into()),
            tool: Some("room_list".into()),
            input: None,
            conflua_summary: Some(crate::terminal::ConfluaMcpSummary {
                tool: "room_list".into(),
                category: ConfluaMcpCategory::Room,
                action_key: "room_list".into(),
                fields: [("count".to_string(), ConfluaMcpFieldValue::Int(2))]
                    .into_iter()
                    .collect(),
            }),
        });
        push(TerminalActivityEvent::StepFinished {
            seq: 7,
            ts: String::new(),
            turn_id: "t1".into(),
            item_id: "tool-1".into(),
            kind: TerminalStepKind::Mcp,
            status: TerminalStepStatus::Completed,
            title: None,
            exit_code: None,
            duration_ms: Some(15),
            output: Some("ok".into()),
            truncated: None,
            error: None,
            files: None,
            conflua_summary: None,
        });

        // Segment 2: AssistantDelta followed by AssistantCompleted { text: None }
        push(TerminalActivityEvent::AssistantDelta {
            seq: 8,
            ts: String::new(),
            turn_id: "t1".into(),
            item_id: "m2".into(),
            delta: "共找到 2 个房间。".into(),
        });
        push(TerminalActivityEvent::AssistantCompleted {
            seq: 9,
            ts: String::new(),
            turn_id: "t1".into(),
            item_id: "m2".into(),
            text: None,
        });

        // Segment 3: Only AssistantCompleted { text: Some(...) } (no deltas)
        push(TerminalActivityEvent::AssistantCompleted {
            seq: 10,
            ts: String::new(),
            turn_id: "t1".into(),
            item_id: "m3".into(),
            text: Some("需要继续处理吗？".into()),
        });

        let done = push(TerminalActivityEvent::TurnFinished {
            seq: 11,
            ts: String::new(),
            turn_id: "t1".into(),
            status: TerminalTurnStatus::Completed,
            error: None,
            duration_ms: Some(250),
        })
        .expect("TurnFinished produces completion");

        assert_eq!(done.status, DirectTurnStatus::Completed);
        assert_eq!(done.duration_ms, Some(250));
        assert_eq!(
            done.content,
            "先查一下房间列表。\n\n共找到 2 个房间。\n\n需要继续处理吗？"
        );
        // Concatenated emitted deltas must match the final content identically (no duplication).
        assert_eq!(deltas.concat(), done.content);
        assert_eq!(done.steps.len(), 1);
        assert_eq!(done.steps[0].kind, DirectStepKind::Mcp);
        assert_eq!(done.steps[0].status, DirectStepStatus::Completed);
        assert_eq!(
            done.steps[0].conflua_summary.as_ref().unwrap().tool,
            "room_list"
        );
        assert_eq!(done.steps[0].duration_ms, Some(15));
    }

    #[test]
    fn aggregator_tracks_reasoning_plan_and_cancelled_partial_content() {
        let mut agg = DirectTurnAggregator::new(make_start("ch1", "s1", RuntimeKind::Claude));
        agg.apply_event(&TerminalActivityEvent::ReasoningDelta {
            seq: 1,
            ts: String::new(),
            turn_id: "t1".into(),
            item_id: "r1".into(),
            delta: "分析需求".into(),
        });
        agg.apply_event(&TerminalActivityEvent::ReasoningCompleted {
            seq: 2,
            ts: String::new(),
            turn_id: "t1".into(),
            item_id: "r1".into(),
            text: Some("分析需求完毕".into()),
        });
        agg.apply_event(&TerminalActivityEvent::PlanUpdated {
            seq: 3,
            ts: String::new(),
            turn_id: "t1".into(),
            entries: vec![TerminalPlanEntry {
                text: "步骤 1".into(),
                status: TerminalPlanStatus::InProgress,
            }],
        });
        agg.apply_event(&TerminalActivityEvent::AssistantDelta {
            seq: 4,
            ts: String::new(),
            turn_id: "t1".into(),
            item_id: "m1".into(),
            delta: "已输出一半内容".into(),
        });

        let snap = agg.snapshot();
        assert_eq!(snap.status, DirectTurnStatus::Streaming);
        assert_eq!(snap.content, "已输出一半内容");
        assert_eq!(snap.steps.len(), 2);
        assert_eq!(snap.steps[0].kind, DirectStepKind::Reasoning);
        assert_eq!(snap.steps[0].detail.as_deref(), Some("分析需求完毕"));
        assert_eq!(snap.steps[1].kind, DirectStepKind::Plan);

        // Retrying error must NOT close the turn.
        let retry_out = agg.apply_event(&TerminalActivityEvent::Error {
            seq: 5,
            ts: String::new(),
            message: "transient 429".into(),
            turn_id: Some("t1".into()),
            will_retry: Some(true),
        });
        assert!(retry_out.completion.is_none());
        assert!(!agg.is_finished());

        let done = agg
            .apply_event(&TerminalActivityEvent::TurnFinished {
                seq: 6,
                ts: String::new(),
                turn_id: "t1".into(),
                status: TerminalTurnStatus::Cancelled,
                error: None,
                duration_ms: Some(80),
            })
            .completion
            .expect("cancelled turn completes");
        assert_eq!(done.status, DirectTurnStatus::Cancelled);
        assert_eq!(done.content, "已输出一半内容");
        assert_eq!(done.steps[1].status, DirectStepStatus::Failed);
        assert!(agg.finish_disconnected("late").is_none());
    }

    #[tokio::test]
    async fn bridge_finishes_deterministically_on_error_disconnect_and_hub_close() {
        // Case 1: TerminalActivityEvent::Error (will_retry=false) closes turn preserving content.
        let hub1 = TerminalHub::default();
        let bridge1 = DirectStreamBridge::new();
        let (done_tx1, done_rx1) = oneshot::channel();
        let done_tx1 = Arc::new(Mutex::new(Some(done_tx1)));
        let call_count1 = Arc::new(AtomicUsize::new(0));
        let cc1 = Arc::clone(&call_count1);
        bridge1
            .start_turn(
                &hub1,
                make_start("ch-err", "s-err", RuntimeKind::Antigravity),
                DirectStreamBridge::capture_session_cursor(&hub1, "s-err"),
                Arc::new(|_| {}),
                Arc::new(move |c| {
                    cc1.fetch_add(1, Ordering::SeqCst);
                    if let Some(tx) = done_tx1.lock().unwrap().take() {
                        let _ = tx.send(c);
                    }
                }),
            )
            .unwrap();
        hub1.append_event(
            "s-err",
            TerminalActivityEvent::AssistantDelta {
                seq: 0,
                ts: String::new(),
                turn_id: "t-err".into(),
                item_id: "m1".into(),
                delta: "部分输出".into(),
            },
        );
        hub1.append_event(
            "s-err",
            TerminalActivityEvent::Error {
                seq: 0,
                ts: String::new(),
                message: "upstream exploded".into(),
                turn_id: Some("t-err".into()),
                will_retry: Some(false),
            },
        );
        let c1 = tokio::time::timeout(Duration::from_secs(2), done_rx1)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(c1.status, DirectTurnStatus::Failed);
        assert_eq!(c1.content, "部分输出");
        assert_eq!(c1.error.as_deref(), Some("upstream exploded"));
        assert_eq!(call_count1.load(Ordering::SeqCst), 1);
        assert!(bridge1.active_snapshot("ch-err").is_none());

        // Case 2: Explicit process disconnect closes active turn at most once.
        let hub2 = TerminalHub::default();
        let bridge2 = DirectStreamBridge::new();
        let call_count2 = Arc::new(AtomicUsize::new(0));
        let cc2 = Arc::clone(&call_count2);
        let received2 = Arc::new(Mutex::new(None));
        let rec2 = Arc::clone(&received2);
        bridge2
            .start_turn(
                &hub2,
                make_start("ch-disc", "s-disc", RuntimeKind::Grok),
                0,
                Arc::new(|_| {}),
                Arc::new(move |c| {
                    cc2.fetch_add(1, Ordering::SeqCst);
                    *rec2.lock().unwrap() = Some(c);
                }),
            )
            .unwrap();
        hub2.append_event(
            "s-disc",
            TerminalActivityEvent::AssistantDelta {
                seq: 0,
                ts: String::new(),
                turn_id: "t-disc".into(),
                item_id: "m1".into(),
                delta: "断连前内容".into(),
            },
        );
        // Wait briefly for watcher to ingest delta.
        for _ in 0..40 {
            if bridge2
                .active_snapshot("ch-disc")
                .is_some_and(|s| s.content == "断连前内容")
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let finished = bridge2.finish_session_disconnected("s-disc", "process exited");
        assert_eq!(finished.len(), 1);
        assert_eq!(finished[0].status, DirectTurnStatus::Failed);
        assert_eq!(finished[0].content, "断连前内容");
        assert_eq!(finished[0].error.as_deref(), Some("process exited"));
        assert_eq!(call_count2.load(Ordering::SeqCst), 1);
        assert!(bridge2
            .finish_session_disconnected("s-disc", "duplicate")
            .is_empty());

        // Case 3: TerminalHub close_all forces completion cleanly.
        let hub3 = TerminalHub::default();
        let bridge3 = DirectStreamBridge::new();
        let (done_tx3, done_rx3) = oneshot::channel();
        let done_tx3 = Arc::new(Mutex::new(Some(done_tx3)));
        bridge3
            .start_turn(
                &hub3,
                make_start("ch-close", "s-close", RuntimeKind::Claude),
                0,
                Arc::new(|_| {}),
                Arc::new(move |c| {
                    if let Some(tx) = done_tx3.lock().unwrap().take() {
                        let _ = tx.send(c);
                    }
                }),
            )
            .unwrap();
        hub3.close_all();
        let c3 = tokio::time::timeout(Duration::from_secs(2), done_rx3)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(c3.status, DirectTurnStatus::Failed);
        assert_eq!(c3.error.as_deref(), Some("terminal stream closed"));
        assert!(bridge3.active_snapshot("ch-close").is_none());
    }

    #[tokio::test]
    async fn bridge_skips_historical_events_prior_to_cursor_and_supersedes_old_turn() {
        let hub = TerminalHub::default();
        hub.append_event(
            "s-hist",
            TerminalActivityEvent::AssistantCompleted {
                seq: 0,
                ts: String::new(),
                turn_id: "old-turn".into(),
                item_id: "old-m".into(),
                text: Some("stale reply".into()),
            },
        );
        hub.append_event(
            "s-hist",
            TerminalActivityEvent::TurnFinished {
                seq: 0,
                ts: String::new(),
                turn_id: "old-turn".into(),
                status: TerminalTurnStatus::Completed,
                error: None,
                duration_ms: None,
            },
        );
        let cursor = DirectStreamBridge::capture_session_cursor(&hub, "s-hist");
        assert_eq!(cursor, 2);

        let bridge = DirectStreamBridge::new();
        let old_done = Arc::new(Mutex::new(None));
        let old_done_cb = Arc::clone(&old_done);
        bridge
            .start_turn(
                &hub,
                make_start("ch-same", "s-hist", RuntimeKind::Codex),
                cursor,
                Arc::new(|_| {}),
                Arc::new(move |c| {
                    *old_done_cb.lock().unwrap() = Some(c);
                }),
            )
            .unwrap();

        let (new_tx, new_rx) = oneshot::channel();
        let new_tx = Arc::new(Mutex::new(Some(new_tx)));
        bridge
            .start_turn(
                &hub,
                make_start("ch-same", "s-hist", RuntimeKind::Codex),
                cursor,
                Arc::new(|_| {}),
                Arc::new(move |c| {
                    if let Some(tx) = new_tx.lock().unwrap().take() {
                        let _ = tx.send(c);
                    }
                }),
            )
            .unwrap();

        // Superseded turn must have been cancelled immediately.
        let superseded = old_done.lock().unwrap().take().expect("old turn cancelled");
        assert_eq!(superseded.status, DirectTurnStatus::Cancelled);

        hub.append_event(
            "s-hist",
            TerminalActivityEvent::AssistantCompleted {
                seq: 0,
                ts: String::new(),
                turn_id: "new-turn".into(),
                item_id: "new-m".into(),
                text: Some("fresh reply".into()),
            },
        );
        hub.append_event(
            "s-hist",
            TerminalActivityEvent::TurnFinished {
                seq: 0,
                ts: String::new(),
                turn_id: "new-turn".into(),
                status: TerminalTurnStatus::Completed,
                error: None,
                duration_ms: None,
            },
        );
        let new_done = tokio::time::timeout(Duration::from_secs(2), new_rx)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(new_done.turn_id, "new-turn");
        assert_eq!(new_done.content, "fresh reply");
        assert_eq!(new_done.status, DirectTurnStatus::Completed);
    }

    #[test]
    fn aggregator_uses_unique_direct_turn_id_while_filtering_runtime_turn_ids() {
        let mut start = make_start("ch-uniq", "s-acp", RuntimeKind::Antigravity);
        start.direct_turn_id = Some(" 01DIRECT_UNIQUE ".into());
        let mut agg = DirectTurnAggregator::new(start);

        // Initial snapshot immediately carries the globally unique external turn ID.
        assert_eq!(agg.snapshot().turn_id, "01DIRECT_UNIQUE");

        let started = agg.apply_event(&TerminalActivityEvent::TurnStarted {
            seq: 1,
            ts: String::new(),
            turn_id: "acp-turn-1".into(),
            prompt: Some("check".into()),
            has_images: None,
        });
        assert!(matches!(
            started.events.first(),
            Some(DirectStreamEvent::Started { snapshot }) if snapshot.turn_id == "01DIRECT_UNIQUE"
        ));

        let reasoning = agg.apply_event(&TerminalActivityEvent::ReasoningDelta {
            seq: 2,
            ts: String::new(),
            turn_id: "acp-turn-1".into(),
            item_id: "r1".into(),
            delta: "analyzing".into(),
        });
        assert!(matches!(
            reasoning.events.first(),
            Some(DirectStreamEvent::Step { turn_id, .. }) if turn_id == "01DIRECT_UNIQUE"
        ));

        let step = agg.apply_event(&TerminalActivityEvent::StepStarted {
            seq: 3,
            ts: String::new(),
            turn_id: "acp-turn-1".into(),
            item_id: "t1".into(),
            kind: TerminalStepKind::Command,
            title: "cargo test".into(),
            server: None,
            tool: None,
            input: None,
            conflua_summary: None,
        });
        assert!(matches!(
            step.events.first(),
            Some(DirectStreamEvent::Step { turn_id, .. }) if turn_id == "01DIRECT_UNIQUE"
        ));

        // Events from an unrelated runtime turn ID must still be filtered out.
        let ignored = agg.apply_event(&TerminalActivityEvent::AssistantDelta {
            seq: 4,
            ts: String::new(),
            turn_id: "acp-turn-2".into(),
            item_id: "m-other".into(),
            delta: "wrong turn".into(),
        });
        assert!(ignored.events.is_empty());

        let plan = agg.apply_event(&TerminalActivityEvent::PlanUpdated {
            seq: 5,
            ts: String::new(),
            turn_id: "acp-turn-1".into(),
            entries: vec![TerminalPlanEntry {
                text: "verify".into(),
                status: TerminalPlanStatus::InProgress,
            }],
        });
        assert!(matches!(
            plan.events.first(),
            Some(DirectStreamEvent::Step { turn_id, step, .. })
                if turn_id == "01DIRECT_UNIQUE" && step.item_id == "01DIRECT_UNIQUE-plan"
        ));

        let delta = agg.apply_event(&TerminalActivityEvent::AssistantDelta {
            seq: 6,
            ts: String::new(),
            turn_id: "acp-turn-1".into(),
            item_id: "m1".into(),
            delta: "All clear".into(),
        });
        assert!(matches!(
            delta.events.first(),
            Some(DirectStreamEvent::Delta { turn_id, content, .. })
                if turn_id == "01DIRECT_UNIQUE" && content == "All clear"
        ));

        let finished = agg.apply_event(&TerminalActivityEvent::TurnFinished {
            seq: 7,
            ts: String::new(),
            turn_id: "acp-turn-1".into(),
            status: TerminalTurnStatus::Completed,
            error: None,
            duration_ms: Some(123),
        });
        let completion = finished.completion.expect("expected completion");
        assert_eq!(completion.turn_id, "01DIRECT_UNIQUE");
        assert_eq!(completion.content, "All clear");
        assert_eq!(completion.steps.len(), 3);
        assert!(matches!(
            finished.events.first(),
            Some(DirectStreamEvent::Finished { completion }) if completion.turn_id == "01DIRECT_UNIQUE"
        ));
    }
}
