use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use thiserror::Error;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
pub type SessionActivityCallback = Arc<dyn Fn(&str) + Send + Sync>;
pub type ModelEffortResolver = Arc<dyn Fn(Option<&str>) -> Option<String> + Send + Sync>;

pub const CONFLUA_SYSTEM_PROMPT_APPEND: &str =
    "你正在 Conflua 协作聊天室中作为成员工作。收到聊天室投递消息时，元数据在正文末尾的空行之后，\
     以空格分隔的 key:value 形式占一行，包含 channelId、messageSeq、sender 与 recipient；\
     跨频道投递在 sender 与 recipient 之间额外包含 senderChannelId，引用消息时行尾包含 referMessageSeq。\
     正文为空时只有元数据行。\
     需要了解同伴或聊天室背景时请调用 conflua MCP 的 member_catalog 或 member_context；\
     任何需要让同伴或人类成员（用户）看到的答复、认领、进度或交接，必须显式调用 conflua MCP \
     的 message_publish（携带 channel_id、唯一 publication_id、content 与 mentioned_member_ids/\
     mentioned_group_ids），普通的助手文本输出仅留在当前会话中，不会进入聊天室。\
     message_publish 支持同项目（同 room）跨频道投递（多活跃频道消歧时传 source_channel_id）；\
     发起跨频道投递时必须向 @用户 知会目标频道、接收人、消息 #seq 与投递目的，严禁静默串联或无意义跨频道“收到”循环。";

pub const CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND: &str =
    "你正在 Conflua 1 对 1 直聊模式中与用户直接对话。你的普通助手文本输出会实时流式展示给用户并自动保存为频道消息，\
     请直接输出正文回答用户即可，不要调用 conflua MCP 的 message_publish 向当前直聊频道重复发消息。\
     你仍可照常使用 conflua MCP 查询或管理其他项目、频道、成员、会话、任务与全局偏好；\
     若本轮消息附带只读参考上下文（如当前查看的项目或频道名称与 ID），仅作参考以便按需调用 MCP，勿自行切换工作目录。";

/// Prompt/delivery mode distinguishing multi-agent collaboration rooms from 1-on-1 direct chats.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PromptMode {
    #[default]
    Collaboration,
    Direct,
}

impl PromptMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Collaboration => "collaboration",
            Self::Direct => "direct",
        }
    }

    pub fn is_direct(self) -> bool {
        matches!(self, Self::Direct)
    }

    pub fn system_prompt_append(self) -> &'static str {
        match self {
            Self::Collaboration => CONFLUA_SYSTEM_PROMPT_APPEND,
            Self::Direct => CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND,
        }
    }
}

/// Optional options passed when creating or resuming a managed runtime session.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionCreateOptions {
    #[serde(default)]
    pub prompt_mode: PromptMode,
}

impl SessionCreateOptions {
    pub fn direct() -> Self {
        Self {
            prompt_mode: PromptMode::Direct,
        }
    }

    pub fn collaboration() -> Self {
        Self {
            prompt_mode: PromptMode::Collaboration,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuntimeKind {
    Codex,
    Antigravity,
    Grok,
    Claude,
}

impl RuntimeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Antigravity => "antigravity",
            Self::Grok => "grok",
            Self::Claude => "claude",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Antigravity => "Antigravity",
            Self::Grok => "Grok Build",
            Self::Claude => "Claude Code",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "codex" => Some(Self::Codex),
            "antigravity" | "agy" => Some(Self::Antigravity),
            "grok" => Some(Self::Grok),
            "claude" | "claude-code" => Some(Self::Claude),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionStatus {
    Active,
    Idle,
    Offline,
    Unavailable,
    Error,
}

impl SessionStatus {
    pub fn is_usable(self) -> bool {
        matches!(self, Self::Active | Self::Idle | Self::Offline)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub id: String,
    pub runtime: RuntimeKind,
    pub provider: String,
    pub name: String,
    pub status: SessionStatus,
    #[serde(default)]
    pub archived: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// Forward-compatible container for runtime-specific extra metadata.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub extra: Value,
}

impl SessionInfo {
    pub fn is_usable(&self) -> bool {
        !self.archived && self.status.is_usable()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub model_id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_reasoning_effort: Option<String>,
    #[serde(default)]
    pub supported_reasoning_efforts: Vec<String>,
    #[serde(default)]
    pub is_default: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionModelOption {
    pub id: String,
    pub model: String,
    pub display_name: String,
    pub description: String,
    #[serde(default)]
    pub default_reasoning_effort: Option<String>,
    #[serde(default)]
    pub supported_reasoning_efforts: Vec<String>,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default)]
    pub configured_reasoning_effort: Option<String>,
    #[serde(default)]
    pub effective_reasoning_effort: Option<String>,
}

impl From<ModelInfo> for SessionModelOption {
    fn from(info: ModelInfo) -> Self {
        Self {
            id: info.model_id.clone(),
            model: info.model_id,
            display_name: info.name,
            description: info.description,
            default_reasoning_effort: info.default_reasoning_effort,
            supported_reasoning_efforts: info.supported_reasoning_efforts,
            is_default: info.is_default,
            configured_reasoning_effort: None,
            effective_reasoning_effort: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionModelCatalog {
    pub session_id: String,
    pub provider: String,
    pub current_model: Option<String>,
    pub current_model_display_name: Option<String>,
    pub current_reasoning_effort: Option<String>,
    #[serde(default)]
    pub current_model_reasoning_efforts: Vec<String>,
    pub models: Vec<SessionModelOption>,
}

pub fn filter_allowed_models(
    options: &[SessionModelOption],
    allowed: &[String],
) -> Vec<SessionModelOption> {
    if allowed.is_empty() {
        return options.to_vec();
    }
    let mut out = Vec::new();
    for model_name in allowed {
        if let Some(opt) = options.iter().find(|o| &o.model == model_name) {
            out.push(opt.clone());
        }
    }
    out
}

pub fn apply_allowed_models_to_catalog(
    mut catalog: SessionModelCatalog,
    allowed: &[String],
) -> SessionModelCatalog {
    if let Some(current_model) = catalog.current_model.as_deref() {
        if let Some(current_opt) = catalog.models.iter().find(|o| o.model == current_model) {
            catalog.current_model_display_name = Some(current_opt.display_name.clone());
            catalog.current_model_reasoning_efforts =
                current_opt.supported_reasoning_efforts.clone();
        }
    }
    catalog.models = filter_allowed_models(&catalog.models, allowed);
    catalog
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilityRef {
    #[serde(rename = "type")]
    pub kind: String,
    pub id: String,
    #[serde(default)]
    pub name: String,
}

fn default_skill_type() -> String {
    "skill".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillOption {
    #[serde(rename = "type", default = "default_skill_type")]
    pub kind: String,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub display_name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// `"repo"` or `"user"` (normalized from `"global"`)
    #[serde(default)]
    pub scope: String,
    /// `"repo"`, `"user"`, `"plugin"`, `"system"`, or `"admin"`
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub plugin_id: Option<String>,
    #[serde(default, skip_serializing)]
    pub path: Option<PathBuf>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogIssue {
    pub code: String,
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolOption {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

fn default_mcp_server_type() -> String {
    "mcp_server".to_string()
}

fn default_mcp_status() -> String {
    "unknown".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerOption {
    #[serde(rename = "type", default = "default_mcp_server_type")]
    pub kind: String,
    pub id: String,
    pub name: String,
    pub available: bool,
    #[serde(default = "default_mcp_status")]
    pub status: String,
    #[serde(default)]
    pub tools: Vec<McpToolOption>,
    #[serde(default)]
    pub errors: Vec<CatalogIssue>,
    #[serde(default, skip_serializing)]
    pub runtime_status: Option<String>,
    #[serde(default, skip_serializing)]
    pub auth_status: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryImage {
    pub path: String,
    pub media_type: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryRequest {
    pub delivery_id: String,
    pub channel_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sender_channel_id: Option<String>,
    pub message_seq: i64,
    pub sender: String,
    pub recipient: String,
    pub target_session_id: String,
    pub client_message_id: String,
    pub workspace_path: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refer_message_seq: Option<i64>,
    #[serde(default)]
    pub capabilities: Vec<CapabilityRef>,
    #[serde(default)]
    pub images: Vec<DeliveryImage>,
    #[serde(default)]
    pub steer_if_active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_reasoning_effort: Option<String>,
    #[serde(default)]
    pub prompt_mode: PromptMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direct_context_header: Option<String>,
}

/// Encode bytes using RFC 4648 standard Base64 (used for ACP / Claude multimodal image blocks).
pub(crate) fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Read an existing local image file and return its standard Base64 encoding (async via `tokio::fs`).
pub(crate) async fn read_image_base64_async(path: &str) -> Option<String> {
    let bytes = tokio::fs::read(path).await.ok()?;
    Some(encode_base64(&bytes))
}

impl DeliveryRequest {
    /// Format delivery text matching the exact Conflua wire convention:
    /// body (with inline skills expanded using `/`), blank line, then space-delimited `key:value` metadata footer.
    pub fn render_text(&self) -> String {
        self.render_text_with_skill_prefix("/")
    }

    /// Format delivery text expanding known inline `[label](skill:<id>)` references with `skill_prefix`
    /// (`/` for ACP/Claude, `$` for Codex).
    ///
    /// In `PromptMode::Collaboration`, appends the Conflua routing metadata footer verbatim.
    /// In `PromptMode::Direct`, omits the routing footer and optionally prepends
    /// `direct_context_header` when non-empty.
    pub fn render_text_with_skill_prefix(&self, skill_prefix: &str) -> String {
        let rendered = crate::inline_skills::render_inline_skills(
            &self.content,
            &self.capabilities,
            skill_prefix,
        );
        let body = rendered.trim_end();
        if self.prompt_mode.is_direct() {
            let header = self
                .direct_context_header
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            return match (header, body.is_empty()) {
                (Some(h), true) => h.to_string(),
                (Some(h), false) => format!("{h}\n\n{body}"),
                (None, _) => body.to_string(),
            };
        }
        let mut meta = vec![
            format!("channelId:{}", self.channel_id),
            format!("messageSeq:{}", self.message_seq),
            format!("sender:{}", self.sender),
        ];
        if let Some(src) = self
            .sender_channel_id
            .as_deref()
            .filter(|src| !src.is_empty() && *src != self.channel_id)
        {
            meta.push(format!("senderChannelId:{src}"));
        }
        meta.push(format!("recipient:{}", self.recipient));
        if let Some(refer) = self.refer_message_seq {
            meta.push(format!("referMessageSeq:{refer}"));
        }
        let footer = meta.join(" ");
        if body.is_empty() {
            footer
        } else {
            format!("{body}\n\n{footer}")
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubmissionMethod {
    Queue,
    Steer,
    Prompt,
}

impl SubmissionMethod {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queue => "queue",
            Self::Steer => "steer",
            Self::Prompt => "prompt",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryReceipt {
    pub submission_id: String,
    pub method: SubmissionMethod,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub raw: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InterruptResult {
    pub session_id: String,
    pub interrupted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Error)]
pub enum RuntimeError {
    #[error("{runtime} configuration error: {message}")]
    Configuration { runtime: String, message: String },
    #[error("{runtime} transport disconnected: {message}")]
    Disconnected { runtime: String, message: String },
    #[error("{runtime} RPC rejected ({code}): {message}")]
    RpcRejected {
        runtime: String,
        code: i64,
        message: String,
        data: Option<Value>,
    },
    #[error("{runtime} request timed out: {operation}")]
    Timeout { runtime: String, operation: String },
    #[error("{runtime} session unavailable: {message}")]
    SessionUnavailable { runtime: String, message: String },
    #[error("{runtime} delivery rejected: {message}")]
    DeliveryRejected { runtime: String, message: String },
    #[error("{runtime} delivery deferred: {message}")]
    DeliveryDeferred { runtime: String, message: String },
    #[error("{runtime} delivery outcome uncertain ({method}): {message}")]
    SubmissionUnknown {
        runtime: String,
        method: String,
        message: String,
    },
    #[error("{runtime} process error: {message}")]
    Process { runtime: String, message: String },
}

pub type RuntimeResult<T> = Result<T, RuntimeError>;

/// Build the standard `conflua` MCP stdio server definition injected into hosted runtimes.
pub fn build_conflua_mcp_server(
    cli_executable: &str,
    session_id: &str,
    conflua_url: &str,
) -> Value {
    json!({
        "name": "conflua",
        "command": cli_executable,
        "args": ["mcp"],
        "env": [
            { "name": "CONFLUA_SESSION_ID", "value": session_id },
            { "name": "CONFLUA_URL", "value": conflua_url.trim_end_matches('/') },
        ]
    })
}

/// Shared runtime adapter boundary implemented independently by Codex, ACP
/// (Antigravity/Grok), and Claude adapters, then aggregated in `T22`.
pub trait AgentRuntimeAdapter: Send + Sync {
    fn runtime(&self) -> RuntimeKind;

    fn list_sessions<'a>(
        &'a self,
        workspace_path: Option<&'a str>,
    ) -> BoxFuture<'a, RuntimeResult<Vec<SessionInfo>>>;

    fn list_models<'a>(
        &'a self,
        session_id: Option<&'a str>,
    ) -> BoxFuture<'a, RuntimeResult<Vec<ModelInfo>>>;

    fn deliver<'a>(
        &'a self,
        request: &'a DeliveryRequest,
    ) -> BoxFuture<'a, RuntimeResult<DeliveryReceipt>>;

    fn interrupt<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, RuntimeResult<InterruptResult>>;

    fn update_session_model<'a>(
        &'a self,
        session_id: &'a str,
        model: Option<&'a str>,
        reasoning_effort: Option<&'a str>,
    ) -> BoxFuture<'a, RuntimeResult<SessionInfo>>;

    fn close_session<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, RuntimeResult<()>>;

    /// Fast-path session close used during member, group, channel, or room removal.
    ///
    /// Implementations may skip cold-starting subprocesses, scanning disk history,
    /// or paginating archived history when no live session is attached.
    /// Defaults to [`Self::close_session`].
    fn close_session_on_removal<'a>(
        &'a self,
        session_id: &'a str,
    ) -> BoxFuture<'a, RuntimeResult<()>> {
        self.close_session(session_id)
    }

    fn shutdown<'a>(&'a self) -> BoxFuture<'a, ()>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delivery_request_renders_footer_matching_python_contract() {
        let req = DeliveryRequest {
            delivery_id: "d1".into(),
            channel_id: "ch1".into(),
            sender_channel_id: None,
            message_seq: 42,
            sender: "产品（u1）".into(),
            recipient: "Rust开发-1（a1）".into(),
            target_session_id: "s1".into(),
            client_message_id: "c1".into(),
            workspace_path: "/tmp/ws".into(),
            content: "hello world  \n".into(),
            refer_message_seq: Some(40),
            capabilities: vec![],
            images: vec![],
            steer_if_active: false,
            preferred_reasoning_effort: None,
            prompt_mode: PromptMode::Collaboration,
            direct_context_header: None,
        };
        assert_eq!(
            req.render_text(),
            "hello world\n\nchannelId:ch1 messageSeq:42 sender:产品（u1） recipient:Rust开发-1（a1） referMessageSeq:40"
        );

        let empty = DeliveryRequest {
            content: "   ".into(),
            refer_message_seq: None,
            ..req
        };
        assert_eq!(
            empty.render_text(),
            "channelId:ch1 messageSeq:42 sender:产品（u1） recipient:Rust开发-1（a1）"
        );

        let skill_id = "skill-0123456789abcdef";
        let with_skill = DeliveryRequest {
            content: format!("请使用 [dbtalk:dbtalk](skill:{skill_id}) 查询"),
            refer_message_seq: None,
            capabilities: vec![CapabilityRef {
                kind: "skill".into(),
                id: skill_id.into(),
                name: "dbtalk:dbtalk".into(),
            }],
            ..empty
        };
        assert_eq!(
            with_skill.render_text(),
            "请使用 /dbtalk:dbtalk 查询\n\nchannelId:ch1 messageSeq:42 sender:产品（u1） recipient:Rust开发-1（a1）"
        );
        assert_eq!(
            with_skill.render_text_with_skill_prefix("$"),
            "请使用 $dbtalk:dbtalk 查询\n\nchannelId:ch1 messageSeq:42 sender:产品（u1） recipient:Rust开发-1（a1）"
        );

        let same_channel = DeliveryRequest {
            sender_channel_id: Some("ch1".into()),
            ..with_skill.clone()
        };
        assert_eq!(same_channel.render_text(), with_skill.render_text());

        let cross_channel = DeliveryRequest {
            content: "cross msg".into(),
            sender_channel_id: Some("ch0".into()),
            refer_message_seq: None,
            capabilities: vec![],
            ..with_skill.clone()
        };
        assert_eq!(
            cross_channel.render_text(),
            "cross msg\n\nchannelId:ch1 messageSeq:42 sender:产品（u1） senderChannelId:ch0 recipient:Rust开发-1（a1）"
        );

        let cross_with_refer = DeliveryRequest {
            refer_message_seq: Some(39),
            ..cross_channel.clone()
        };
        assert_eq!(
            cross_with_refer.render_text(),
            "cross msg\n\nchannelId:ch1 messageSeq:42 sender:产品（u1） senderChannelId:ch0 recipient:Rust开发-1（a1） referMessageSeq:39"
        );

        let cross_empty = DeliveryRequest {
            content: "   ".into(),
            ..cross_channel
        };
        assert_eq!(
            cross_empty.render_text(),
            "channelId:ch1 messageSeq:42 sender:产品（u1） senderChannelId:ch0 recipient:Rust开发-1（a1）"
        );
    }

    #[test]
    fn runtime_kind_parses_aliases() {
        assert_eq!(RuntimeKind::parse("agy"), Some(RuntimeKind::Antigravity));
        assert_eq!(RuntimeKind::parse("Claude-Code"), Some(RuntimeKind::Claude));
        assert_eq!(RuntimeKind::parse("codex"), Some(RuntimeKind::Codex));
        assert_eq!(RuntimeKind::parse("grok"), Some(RuntimeKind::Grok));
        assert_eq!(RuntimeKind::parse("unknown"), None);
    }

    #[test]
    fn encode_base64_matches_rfc4648_vectors() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn apply_allowed_models_preserves_current_model_metadata_when_filtered_out() {
        let catalog = SessionModelCatalog {
            session_id: "s-1".into(),
            provider: "antigravity".into(),
            current_model: Some("gemini-4-carbon".into()),
            current_model_display_name: None,
            current_reasoning_effort: Some("medium".into()),
            current_model_reasoning_efforts: vec![],
            models: vec![
                SessionModelOption {
                    id: "gemini-4-neon".into(),
                    model: "gemini-4-neon".into(),
                    display_name: "Gemini Neon".into(),
                    description: String::new(),
                    default_reasoning_effort: Some("high".into()),
                    supported_reasoning_efforts: vec!["low".into(), "high".into()],
                    is_default: false,
                    configured_reasoning_effort: None,
                    effective_reasoning_effort: None,
                },
                SessionModelOption {
                    id: "gemini-4-carbon".into(),
                    model: "gemini-4-carbon".into(),
                    display_name: "Gemini Carbon".into(),
                    description: String::new(),
                    default_reasoning_effort: Some("medium".into()),
                    supported_reasoning_efforts: vec!["low".into(), "medium".into(), "high".into()],
                    is_default: false,
                    configured_reasoning_effort: None,
                    effective_reasoning_effort: None,
                },
            ],
        };
        let filtered = apply_allowed_models_to_catalog(catalog, &["gemini-4-neon".into()]);
        assert_eq!(
            filtered.current_model_display_name.as_deref(),
            Some("Gemini Carbon")
        );
        assert_eq!(
            filtered.current_model_reasoning_efforts,
            vec!["low", "medium", "high"]
        );
        assert_eq!(filtered.models.len(), 1);
        assert_eq!(filtered.models[0].model, "gemini-4-neon");
    }

    #[test]
    fn delivery_request_direct_mode_omits_footer_expands_skills_and_attaches_context_header() {
        let skill_id = "skill-0123456789abcdef";
        let req = DeliveryRequest {
            delivery_id: "d-direct-1".into(),
            channel_id: "ch-direct".into(),
            sender_channel_id: Some("ch-other".into()),
            message_seq: 9,
            sender: "user".into(),
            recipient: "agent".into(),
            target_session_id: "s-direct".into(),
            client_message_id: "c-direct".into(),
            workspace_path: "/chats".into(),
            content: format!("请用 [dbtalk:dbtalk](skill:{skill_id}) 查一下  \n"),
            refer_message_seq: Some(3),
            capabilities: vec![CapabilityRef {
                kind: "skill".into(),
                id: skill_id.into(),
                name: "dbtalk:dbtalk".into(),
            }],
            images: vec![],
            steer_if_active: false,
            preferred_reasoning_effort: None,
            prompt_mode: PromptMode::Direct,
            direct_context_header: None,
        };
        assert_eq!(req.render_text(), "请用 /dbtalk:dbtalk 查一下");
        assert_eq!(
            req.render_text_with_skill_prefix("$"),
            "请用 $dbtalk:dbtalk 查一下"
        );
        assert!(!req.render_text().contains("channelId:"));
        assert!(!req.render_text().contains("messageSeq:"));
        assert!(!req.render_text().contains("sender:"));
        assert!(!req.render_text().contains("recipient:"));

        let with_header = DeliveryRequest {
            direct_context_header: Some(
                "[参考上下文] 项目：Conflua (r1) · 频道：general (c1)".into(),
            ),
            ..req.clone()
        };
        assert_eq!(
            with_header.render_text(),
            "[参考上下文] 项目：Conflua (r1) · 频道：general (c1)\n\n请用 /dbtalk:dbtalk 查一下"
        );
        assert_eq!(with_header.workspace_path, "/chats");

        let header_only = DeliveryRequest {
            content: "   ".into(),
            ..with_header
        };
        assert_eq!(
            header_only.render_text(),
            "[参考上下文] 项目：Conflua (r1) · 频道：general (c1)"
        );

        let empty_direct = DeliveryRequest {
            content: "   ".into(),
            direct_context_header: Some("   ".into()),
            ..req
        };
        assert_eq!(empty_direct.render_text(), "");
    }

    #[test]
    fn prompt_mode_serde_and_direct_prompt_append_contract() {
        assert_eq!(PromptMode::default(), PromptMode::Collaboration);
        assert_eq!(
            PromptMode::Collaboration.system_prompt_append(),
            CONFLUA_SYSTEM_PROMPT_APPEND
        );
        assert_eq!(
            PromptMode::Direct.system_prompt_append(),
            CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND
        );
        assert!(CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND.contains("message_publish"));
        assert!(CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND.contains("直聊"));
        assert!(CONFLUA_DIRECT_SYSTEM_PROMPT_APPEND.contains("conflua MCP"));

        // Deserializing legacy JSON without promptMode/directContextHeader defaults to Collaboration.
        let legacy = json!({
            "deliveryId": "d1",
            "channelId": "c1",
            "messageSeq": 1,
            "sender": "u",
            "recipient": "a",
            "targetSessionId": "s1",
            "clientMessageId": "cm1",
            "workspacePath": "/ws",
            "content": "hi"
        });
        let parsed: DeliveryRequest = serde_json::from_value(legacy).unwrap();
        assert_eq!(parsed.prompt_mode, PromptMode::Collaboration);
        assert_eq!(parsed.direct_context_header, None);
    }
}
