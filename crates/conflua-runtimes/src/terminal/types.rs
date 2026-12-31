use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalTurnStatus {
    Completed,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalStepKind {
    Command,
    FileChange,
    Mcp,
    Tool,
    WebSearch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalStepStream {
    Output,
    Progress,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalStepStatus {
    Completed,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalFileAction {
    Add,
    Update,
    Delete,
    Rename,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TerminalPlanStatus {
    Pending,
    InProgress,
    Completed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfluaMcpCategory {
    Message,
    Task,
    Member,
    Channel,
    Room,
    Context,
    Queue,
    Capability,
    Preferences,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ConfluaMcpFieldValue {
    Bool(bool),
    Int(i64),
    String(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfluaMcpSummary {
    pub tool: String,
    pub category: ConfluaMcpCategory,
    pub action_key: String,
    #[serde(default)]
    pub fields: BTreeMap<String, ConfluaMcpFieldValue>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalFileChange {
    pub path: String,
    #[serde(default = "default_file_action")]
    pub action: TerminalFileAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff: Option<String>,
}

fn default_file_action() -> TerminalFileAction {
    TerminalFileAction::Other
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalPlanEntry {
    pub text: String,
    #[serde(default = "default_plan_status")]
    pub status: TerminalPlanStatus,
}

fn default_plan_status() -> TerminalPlanStatus {
    TerminalPlanStatus::Pending
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TerminalActivityEvent {
    #[serde(rename_all = "camelCase")]
    TurnStarted {
        #[serde(default)]
        seq: u64,
        #[serde(default)]
        ts: String,
        turn_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        prompt: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        has_images: Option<bool>,
    },
    #[serde(rename_all = "camelCase")]
    TurnFinished {
        #[serde(default)]
        seq: u64,
        #[serde(default)]
        ts: String,
        turn_id: String,
        status: TerminalTurnStatus,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        duration_ms: Option<i64>,
    },
    #[serde(rename_all = "camelCase")]
    ReasoningDelta {
        #[serde(default)]
        seq: u64,
        #[serde(default)]
        ts: String,
        turn_id: String,
        item_id: String,
        delta: String,
    },
    #[serde(rename_all = "camelCase")]
    ReasoningCompleted {
        #[serde(default)]
        seq: u64,
        #[serde(default)]
        ts: String,
        turn_id: String,
        item_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    StepStarted {
        #[serde(default)]
        seq: u64,
        #[serde(default)]
        ts: String,
        turn_id: String,
        item_id: String,
        kind: TerminalStepKind,
        title: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        server: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        tool: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        input: Option<Value>,
        #[serde(skip_serializing_if = "Option::is_none")]
        conflua_summary: Option<ConfluaMcpSummary>,
    },
    #[serde(rename_all = "camelCase")]
    StepOutputDelta {
        #[serde(default)]
        seq: u64,
        #[serde(default)]
        ts: String,
        turn_id: String,
        item_id: String,
        stream: TerminalStepStream,
        delta: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        truncated: Option<bool>,
    },
    #[serde(rename_all = "camelCase")]
    StepFinished {
        #[serde(default)]
        seq: u64,
        #[serde(default)]
        ts: String,
        turn_id: String,
        item_id: String,
        kind: TerminalStepKind,
        status: TerminalStepStatus,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        exit_code: Option<i64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        duration_ms: Option<i64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        output: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        truncated: Option<bool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        files: Option<Vec<TerminalFileChange>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        conflua_summary: Option<ConfluaMcpSummary>,
    },
    #[serde(rename_all = "camelCase")]
    PlanUpdated {
        #[serde(default)]
        seq: u64,
        #[serde(default)]
        ts: String,
        turn_id: String,
        entries: Vec<TerminalPlanEntry>,
    },
    #[serde(rename_all = "camelCase")]
    AssistantDelta {
        #[serde(default)]
        seq: u64,
        #[serde(default)]
        ts: String,
        turn_id: String,
        item_id: String,
        delta: String,
    },
    #[serde(rename_all = "camelCase")]
    AssistantCompleted {
        #[serde(default)]
        seq: u64,
        #[serde(default)]
        ts: String,
        turn_id: String,
        item_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Error {
        #[serde(default)]
        seq: u64,
        #[serde(default)]
        ts: String,
        message: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        turn_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        will_retry: Option<bool>,
    },
}

impl TerminalActivityEvent {
    pub fn event_type(&self) -> &'static str {
        match self {
            Self::TurnStarted { .. } => "turn_started",
            Self::TurnFinished { .. } => "turn_finished",
            Self::ReasoningDelta { .. } => "reasoning_delta",
            Self::ReasoningCompleted { .. } => "reasoning_completed",
            Self::StepStarted { .. } => "step_started",
            Self::StepOutputDelta { .. } => "step_output_delta",
            Self::StepFinished { .. } => "step_finished",
            Self::PlanUpdated { .. } => "plan_updated",
            Self::AssistantDelta { .. } => "assistant_delta",
            Self::AssistantCompleted { .. } => "assistant_completed",
            Self::Error { .. } => "error",
        }
    }

    pub fn seq(&self) -> u64 {
        match self {
            Self::TurnStarted { seq, .. }
            | Self::TurnFinished { seq, .. }
            | Self::ReasoningDelta { seq, .. }
            | Self::ReasoningCompleted { seq, .. }
            | Self::StepStarted { seq, .. }
            | Self::StepOutputDelta { seq, .. }
            | Self::StepFinished { seq, .. }
            | Self::PlanUpdated { seq, .. }
            | Self::AssistantDelta { seq, .. }
            | Self::AssistantCompleted { seq, .. }
            | Self::Error { seq, .. } => *seq,
        }
    }

    pub fn set_stamp(&mut self, new_seq: u64, new_ts: impl FnOnce() -> String) {
        let (seq, ts) = match self {
            Self::TurnStarted { seq, ts, .. }
            | Self::TurnFinished { seq, ts, .. }
            | Self::ReasoningDelta { seq, ts, .. }
            | Self::ReasoningCompleted { seq, ts, .. }
            | Self::StepStarted { seq, ts, .. }
            | Self::StepOutputDelta { seq, ts, .. }
            | Self::StepFinished { seq, ts, .. }
            | Self::PlanUpdated { seq, ts, .. }
            | Self::AssistantDelta { seq, ts, .. }
            | Self::AssistantCompleted { seq, ts, .. }
            | Self::Error { seq, ts, .. } => (seq, ts),
        };
        *seq = new_seq;
        if ts.is_empty() {
            *ts = new_ts();
        }
    }

    pub fn to_wire_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).unwrap_or_default()
    }
}
