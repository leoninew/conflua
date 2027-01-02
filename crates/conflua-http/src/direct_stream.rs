//! Process-local coordinator wrapping [`DirectStreamBridge`] for Conflua 1-on-1 direct chats.
//!
//! Responsibilities:
//! - Serialize per-channel direct operations (`message`, `selection`, `interrupt`).
//! - Maintain reconnect-safe `activeTurn` snapshots (including the brief persistence window
//!   between `TurnFinished` and database commit).
//! - Broadcast typed `direct_stream_*` wire events for both SSE (`/direct/stream`) and
//!   WebSocket (`/event/stream`) subscribers.
//! - Track channel epochs so clearing/deleting a channel deterministically prevents an older
//!   in-flight turn from persisting a stale assistant reply afterwards.

use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex};

use chrono::Utc;
use conflua_domain::models::{compact_persisted_steps, DirectMessageMeta, Message, MessageKind};
use conflua_domain::tsid::new_tsid;
use conflua_runtimes::terminal::direct_bridge::{
    DirectActiveTurnSnapshot, DirectStepSummary, DirectStreamBridge, DirectStreamEvent,
    DirectTurnCompletion, DirectTurnStart, DirectTurnStatus,
};
use conflua_runtimes::terminal::{TerminalCapacityExceededError, TerminalHub};
use conflua_runtimes::traits::RuntimeKind;
use conflua_storage::{PublishOutcome, Storage};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{broadcast, Mutex as AsyncMutex};

pub const DIRECT_STREAM_BROADCAST_CAPACITY: usize = 1024;
const TOOL_ONLY_FALLBACK_TEXT: &str = "已完成操作（无文本回复）";

/// Wire event broadcast to SSE and WebSocket listeners for a direct-chat channel.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectChannelWireEvent {
    #[serde(rename = "type")]
    pub event_type: String,
    pub channel_id: String,
    pub payload: Value,
}

/// Context needed to persist a finished direct-chat turn as a standard channel `Message`.
#[derive(Debug, Clone)]
pub struct DirectTurnPersistContext {
    pub storage: Storage,
    pub room_id: String,
    pub channel_id: String,
    pub member_id: String,
    pub member_name: String,
    pub runtime: String,
    pub model: Option<String>,
    pub reasoning_effort: Option<String>,
}

#[derive(Default)]
struct CoordinatorInner {
    channel_epochs: HashMap<String, u64>,
    finishing: HashMap<String, DirectActiveTurnSnapshot>,
    channel_locks: HashMap<String, Arc<AsyncMutex<()>>>,
}

#[derive(Clone)]
pub struct DirectStreamCoordinator {
    bridge: DirectStreamBridge,
    events_tx: broadcast::Sender<DirectChannelWireEvent>,
    inner: Arc<StdMutex<CoordinatorInner>>,
}

impl Default for DirectStreamCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl DirectStreamCoordinator {
    pub fn new() -> Self {
        let (events_tx, _) = broadcast::channel(DIRECT_STREAM_BROADCAST_CAPACITY);
        Self {
            bridge: DirectStreamBridge::new(),
            events_tx,
            inner: Arc::new(StdMutex::new(CoordinatorInner::default())),
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<DirectChannelWireEvent> {
        self.events_tx.subscribe()
    }

    pub fn channel_lock(&self, channel_id: &str) -> Arc<AsyncMutex<()>> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .channel_locks
            .entry(channel_id.to_string())
            .or_insert_with(|| Arc::new(AsyncMutex::new(())))
            .clone()
    }

    pub fn current_epoch(&self, channel_id: &str) -> u64 {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.channel_epochs.get(channel_id).copied())
            .unwrap_or(0)
    }

    pub fn is_epoch_current(&self, channel_id: &str, expected: u64) -> bool {
        self.current_epoch(channel_id) == expected
    }

    pub fn active_snapshot(&self, channel_id: &str) -> Option<DirectActiveTurnSnapshot> {
        if let Some(snap) = self.bridge.active_snapshot(channel_id) {
            return Some(snap);
        }
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.finishing.get(channel_id).cloned())
    }

    pub fn is_turn_active(&self, channel_id: &str) -> bool {
        self.active_snapshot(channel_id).is_some()
    }

    pub fn publish_wire(&self, event_type: &str, channel_id: &str, payload: Value) {
        let _ = self.events_tx.send(DirectChannelWireEvent {
            event_type: event_type.to_string(),
            channel_id: channel_id.to_string(),
            payload,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_turn(
        &self,
        hub: &TerminalHub,
        session_id: String,
        runtime: RuntimeKind,
        model: Option<String>,
        after_seq: u64,
        persist_ctx: DirectTurnPersistContext,
    ) -> Result<DirectActiveTurnSnapshot, TerminalCapacityExceededError> {
        let channel_id = persist_ctx.channel_id.clone();
        let epoch = self.current_epoch(&channel_id);
        let direct_turn_id = new_tsid();
        let start = DirectTurnStart {
            channel_id: channel_id.clone(),
            session_id,
            runtime,
            model,
            turn_id: None,
            direct_turn_id: Some(direct_turn_id),
            started_at: None,
        };

        let coordinator = self.clone();
        let ev_channel_id = channel_id.clone();
        let on_event = Arc::new(move |event: DirectStreamEvent| {
            match event {
                DirectStreamEvent::Started { snapshot } => {
                    let payload = json!({
                        "type": "direct_stream_started",
                        "channelId": snapshot.channel_id,
                        "sessionId": snapshot.session_id,
                        "turnId": snapshot.turn_id,
                        "runtime": snapshot.runtime.as_str(),
                        "model": snapshot.model,
                        "status": snapshot.status,
                        "startedAt": snapshot.started_at,
                    });
                    coordinator.publish_wire("direct_stream_started", &ev_channel_id, payload);
                }
                DirectStreamEvent::Delta {
                    channel_id,
                    session_id,
                    turn_id,
                    item_id,
                    delta,
                    content,
                } => {
                    let payload = json!({
                        "type": "direct_stream_delta",
                        "channelId": channel_id,
                        "sessionId": session_id,
                        "turnId": turn_id,
                        "itemId": item_id,
                        "delta": delta,
                        "content": content,
                    });
                    coordinator.publish_wire("direct_stream_delta", &channel_id, payload);
                }
                DirectStreamEvent::Step {
                    channel_id,
                    session_id,
                    turn_id,
                    step,
                } => {
                    let payload = json!({
                        "type": "direct_stream_step",
                        "channelId": channel_id,
                        "sessionId": session_id,
                        "turnId": turn_id,
                        "step": step,
                    });
                    coordinator.publish_wire("direct_stream_step", &channel_id, payload);
                }
                DirectStreamEvent::Finished { .. } => {
                    // Emitted once from `on_complete` after database persistence so clients
                    // always receive the finalized `messageId` and `seq`.
                }
            }
        });

        let finish_coord = self.clone();
        let on_complete = Arc::new(move |completion: DirectTurnCompletion| {
            let coord = finish_coord.clone();
            let ctx = persist_ctx.clone();
            // Hold a snapshot in `finishing` ONLY when there is content to persist so
            // empty failures (e.g. `deliver_direct` rejection) release `is_turn_active`
            // synchronously and allow immediate retry without hitting `409 direct_turn_in_progress`.
            if build_final_message_content(
                completion.status,
                &completion.content,
                &completion.steps,
            )
            .is_some()
            {
                if let Ok(mut guard) = coord.inner.lock() {
                    if guard
                        .channel_epochs
                        .get(&completion.channel_id)
                        .copied()
                        .unwrap_or(0)
                        == epoch
                    {
                        guard.finishing.insert(
                            completion.channel_id.clone(),
                            completion_to_snapshot(&completion),
                        );
                    }
                }
            }
            tokio::spawn(async move {
                finalize_and_persist_turn(coord, ctx, epoch, completion).await;
            });
        });

        self.bridge
            .start_turn(hub, start, after_seq, on_event, on_complete)?;
        Ok(self
            .bridge
            .active_snapshot(&channel_id)
            .expect("turn just registered"))
    }

    pub fn cancel_channel(
        &self,
        channel_id: &str,
        reason: Option<String>,
    ) -> Option<DirectTurnCompletion> {
        self.bridge.cancel_channel(channel_id, reason)
    }

    pub fn fail_channel(&self, channel_id: &str, reason: impl Into<String>) {
        let _ = self.bridge.finish_channel_disconnected(channel_id, reason);
    }

    /// Increment the channel epoch, clear any pending snapshot, and cancel any in-flight turn.
    /// Used on channel clear/delete to prevent stale replies from being persisted afterwards.
    pub fn invalidate_channel(&self, channel_id: &str, reason: Option<String>) {
        {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let entry = guard
                .channel_epochs
                .entry(channel_id.to_string())
                .or_insert(0);
            *entry = entry.saturating_add(1);
            guard.finishing.remove(channel_id);
        }
        let _ = self.bridge.cancel_channel(channel_id, reason);
    }

    /// Cancel all active direct-chat turns across every channel (e.g. during graceful shutdown).
    pub fn cancel_all(&self, reason: Option<String>) {
        for ch_id in self.bridge.active_channel_ids() {
            let _ = self.bridge.cancel_channel(&ch_id, reason.clone());
        }
    }
}

fn completion_to_snapshot(c: &DirectTurnCompletion) -> DirectActiveTurnSnapshot {
    DirectActiveTurnSnapshot {
        channel_id: c.channel_id.clone(),
        session_id: c.session_id.clone(),
        turn_id: c.turn_id.clone(),
        runtime: c.runtime,
        model: c.model.clone(),
        content: c.content.clone(),
        steps: c.steps.clone(),
        status: c.status,
        started_at: c.started_at.clone(),
        error: c.error.clone(),
    }
}

fn turn_status_str(status: DirectTurnStatus) -> &'static str {
    match status {
        DirectTurnStatus::Streaming => "streaming",
        DirectTurnStatus::Completed => "completed",
        DirectTurnStatus::Cancelled => "cancelled",
        DirectTurnStatus::Failed => "failed",
    }
}

fn build_final_message_content(
    status: DirectTurnStatus,
    raw_content: &str,
    steps: &[DirectStepSummary],
) -> Option<String> {
    let trimmed = raw_content.trim();
    if !trimmed.is_empty() {
        return Some(trimmed.to_string());
    }
    match status {
        DirectTurnStatus::Completed => {
            if steps.is_empty() {
                Some(TOOL_ONLY_FALLBACK_TEXT.to_string())
            } else {
                Some(format!(
                    "已完成操作（执行 {} 项步骤，无文本回复）",
                    steps.len()
                ))
            }
        }
        DirectTurnStatus::Cancelled | DirectTurnStatus::Failed | DirectTurnStatus::Streaming => {
            None
        }
    }
}

async fn finalize_and_persist_turn(
    coordinator: DirectStreamCoordinator,
    ctx: DirectTurnPersistContext,
    epoch: u64,
    completion: DirectTurnCompletion,
) {
    let mut persisted_message_id: Option<String> = None;
    let mut persisted_seq: Option<i64> = None;
    let mut persist_error: Option<String> = completion.error.clone();

    if coordinator.is_epoch_current(&ctx.channel_id, epoch) {
        if let Some(final_text) =
            build_final_message_content(completion.status, &completion.content, &completion.steps)
        {
            let channel_active = ctx
                .storage
                .find_channel(&ctx.channel_id)
                .await
                .ok()
                .flatten()
                .is_some_and(|ch| ch.status == conflua_domain::models::ChannelStatus::Active);
            if channel_active {
                let effective_turn_id = if completion.turn_id.trim().is_empty() {
                    new_tsid()
                } else {
                    completion.turn_id.clone()
                };
                let pub_id = format!("direct-turn-{effective_turn_id}");
                let mut msg = Message {
                    id: new_tsid(),
                    publication_id: Some(pub_id),
                    seq: 0,
                    sender_id: ctx.member_id.clone(),
                    sender_name: ctx.member_name.clone(),
                    sender_channel_id: None,
                    sender_channel_name: None,
                    content: final_text,
                    capabilities: Vec::new(),
                    mentioned_member_ids: Vec::new(),
                    mentioned_group_ids: Vec::new(),
                    group_mentions: Vec::new(),
                    recipient_ids: Vec::new(),
                    reply_to_message_id: None,
                    created_at: Utc::now(),
                    deliveries: Vec::new(),
                    message_kind: MessageKind::Chat,
                    direct_meta: Some(DirectMessageMeta {
                        runtime: Some(ctx.runtime.clone()),
                        model: ctx.model.clone().or_else(|| completion.model.clone()),
                        reasoning_effort: ctx.reasoning_effort.clone(),
                        turn_id: Some(effective_turn_id),
                        turn_status: Some(turn_status_str(completion.status).to_string()),
                        duration_ms: completion.duration_ms,
                        steps: compact_persisted_steps(&completion.steps),
                        notice_kind: None,
                        previous_runtime: None,
                        previous_model: None,
                    }),
                };
                match ctx
                    .storage
                    .publish_direct_message_atomic(&ctx.room_id, &ctx.channel_id, &mut msg)
                    .await
                {
                    Ok(PublishOutcome::Created(saved)) | Ok(PublishOutcome::Existing(saved)) => {
                        persisted_message_id = Some(saved.id);
                        persisted_seq = Some(saved.seq);
                    }
                    Err(err) => {
                        tracing::error!(
                            channel_id = %ctx.channel_id,
                            turn_id = %completion.turn_id,
                            error = %err,
                            "failed to persist direct assistant reply"
                        );
                        if persist_error.is_none() {
                            persist_error = Some(err.message);
                        }
                    }
                }
            }
        }
    }

    // Clear finishing snapshot before announcing `direct_stream_finished`.
    if let Ok(mut guard) = coordinator.inner.lock() {
        let same_turn = guard
            .finishing
            .get(&completion.channel_id)
            .is_some_and(|s| {
                s.started_at == completion.started_at && s.turn_id == completion.turn_id
            });
        if same_turn {
            guard.finishing.remove(&completion.channel_id);
        }
    }

    let payload = json!({
        "type": "direct_stream_finished",
        "channelId": completion.channel_id,
        "sessionId": completion.session_id,
        "turnId": completion.turn_id,
        "runtime": completion.runtime.as_str(),
        "model": ctx.model.as_deref().or(completion.model.as_deref()),
        "content": completion.content,
        "steps": completion.steps,
        "status": turn_status_str(completion.status),
        "startedAt": completion.started_at,
        "finishedAt": completion.finished_at,
        "durationMs": completion.duration_ms,
        "messageId": persisted_message_id,
        "messageSeq": persisted_seq,
        "error": persist_error,
    });
    coordinator.publish_wire("direct_stream_finished", &completion.channel_id, payload);
}
