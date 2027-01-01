use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use chrono::Utc;
use conflua_domain::models::{
    CapabilityReference, Delivery, DeliveryMode, DeliveryStatus, HostingMode, SubmissionMethod,
};
use conflua_runtimes::codex::CodexQueueHead;
use conflua_runtimes::dispatch::{
    ActivationWork, ClaimedDelivery, DeliveryCoordinator, DeliveryOutcome, DeliveryOutcomeKind,
};
use conflua_runtimes::manager::RuntimeManager;
use conflua_runtimes::traits::{
    CapabilityRef, DeliveryRequest, RuntimeError, RuntimeKind, SessionActivityCallback,
};
use conflua_storage::{QueuedActivationCandidate, Storage, QUEUED_NOTE};

use crate::ports::BoxFuture;
use crate::state::ExternalSessionTracker;

use super::delivery_images::project_delivery_content_and_images;
use super::*;

/// Persisted-storage-backed `DeliveryCoordinator` driving background agent deliveries.
pub struct StorageDeliveryCoordinator {
    storage: Storage,
    manager: Arc<RuntimeManager>,
    external_sessions: ExternalSessionTracker,
    images_root: Option<PathBuf>,
    delivery_contexts: Mutex<HashMap<String, (String, String, String, Delivery)>>,
    retry_counts: Mutex<HashMap<String, u32>>,
    request_presence: Mutex<Option<SessionActivityCallback>>,
    activation_contexts: Mutex<HashMap<String, QueuedActivationCandidate>>,
    pub(super) activation_checked_at: Mutex<HashMap<String, Instant>>,
    queue_cursors: Mutex<HashMap<String, String>>,
    history_cursors: Mutex<HashMap<String, String>>,
    unavailable_queue_sessions: Mutex<HashSet<String>>,
    unavailable_history_sessions: Mutex<HashSet<String>>,
}

impl StorageDeliveryCoordinator {
    pub fn new(storage: Storage, manager: Arc<RuntimeManager>) -> Self {
        Self {
            storage,
            manager,
            external_sessions: ExternalSessionTracker::default(),
            images_root: None,
            delivery_contexts: Mutex::new(HashMap::new()),
            retry_counts: Mutex::new(HashMap::new()),
            request_presence: Mutex::new(None),
            activation_contexts: Mutex::new(HashMap::new()),
            activation_checked_at: Mutex::new(HashMap::new()),
            queue_cursors: Mutex::new(HashMap::new()),
            history_cursors: Mutex::new(HashMap::new()),
            unavailable_queue_sessions: Mutex::new(HashSet::new()),
            unavailable_history_sessions: Mutex::new(HashSet::new()),
        }
    }

    pub fn with_images_root(mut self, images_root: PathBuf) -> Self {
        self.images_root = Some(images_root);
        self
    }

    pub fn with_external_sessions(mut self, tracker: ExternalSessionTracker) -> Self {
        self.external_sessions = tracker;
        self
    }

    pub fn external_sessions(&self) -> &ExternalSessionTracker {
        &self.external_sessions
    }

    fn is_external_collision(&self, session_id: &str) -> bool {
        let managed_live = self
            .manager
            .active_managed_session_ids()
            .into_iter()
            .any(|active| active.eq_ignore_ascii_case(session_id));
        !managed_live && self.external_sessions.is_recently_active(session_id)
    }

    pub fn set_request_presence(&self, callback: SessionActivityCallback) {
        if let Ok(mut guard) = self.request_presence.lock() {
            *guard = Some(callback);
        }
    }

    pub(super) fn next_defer_backoff_seconds(&self, delivery_id: &str) -> i64 {
        let attempt = self
            .retry_counts
            .lock()
            .map(|mut map| {
                let entry = map.entry(delivery_id.to_string()).or_insert(0);
                let current = *entry;
                *entry = current.saturating_add(1);
                current
            })
            .unwrap_or(0);
        (1_i64 << attempt.min(5)).min(DEFER_RETRY_MAX_SECONDS)
    }

    fn clear_retry_count(&self, delivery_id: &str) {
        if let Ok(mut map) = self.retry_counts.lock() {
            map.remove(delivery_id);
        }
    }

    fn notify_presence_refresh(&self, session_id: &str) {
        let cb = self.request_presence.lock().ok().and_then(|g| g.clone());
        if let Some(callback) = cb {
            callback(session_id);
        }
    }

    async fn claim_activation_if_dispatchable(
        &self,
        session_id: &str,
        head: &CodexQueueHead,
        channel_hint: Option<(&str, &str)>,
    ) -> bool {
        let now = Utc::now();
        if let Some((room_id, channel_id)) = channel_hint {
            match self
                .storage
                .claim_activation_atomic(
                    room_id,
                    channel_id,
                    session_id,
                    &head.id,
                    head.client_message_id.as_deref(),
                    now,
                )
                .await
            {
                Ok(true) => return true,
                Ok(false) => {}
                Err(err) => {
                    tracing::warn!(
                        session_id = %session_id,
                        queued_submission_id = %head.id,
                        error = %err,
                        "unable to claim Codex queue activation on channel hint"
                    );
                    return false;
                }
            }
        }

        // Fallback lookup across active channels in case the FIFO head belongs to another channel.
        let candidates = match self
            .storage
            .list_queued_activation_candidates(&HashSet::new(), now)
            .await
        {
            Ok(list) => list,
            Err(err) => {
                tracing::warn!(
                    session_id = %session_id,
                    error = %err,
                    "unable to list queued activation candidates"
                );
                return false;
            }
        };
        let matched = candidates.into_iter().find(|cand| {
            cand.target_session_id == session_id
                && cand.queued_submission_id == head.id
                && head
                    .client_message_id
                    .as_deref()
                    .is_none_or(|cid| cand.client_message_id == cid)
        });
        let Some(cand) = matched else {
            return false;
        };
        if channel_hint == Some((cand.room_id.as_str(), cand.channel_id.as_str())) {
            return false;
        }
        match self
            .storage
            .claim_activation_atomic(
                &cand.room_id,
                &cand.channel_id,
                session_id,
                &head.id,
                head.client_message_id.as_deref(),
                now,
            )
            .await
        {
            Ok(claimed) => claimed,
            Err(err) => {
                tracing::warn!(
                    session_id = %session_id,
                    queued_submission_id = %head.id,
                    error = %err,
                    "unable to claim Codex queue activation"
                );
                false
            }
        }
    }

    pub(crate) async fn activate_after_submission(
        &self,
        session_id: &str,
        client_message_id: &str,
        submission_note: Option<&str>,
        expected_head: Option<&CodexQueueHead>,
        channel_hint: Option<(&str, &str)>,
    ) {
        let trimmed_note = submission_note.map(str::trim).filter(|s| !s.is_empty());
        let prefix = trimmed_note.map(|s| format!("{s}；")).unwrap_or_default();
        let fallback_note = trimmed_note.unwrap_or(QUEUED_NOTE);

        let head = match self.manager.codex_activation_candidate(session_id).await {
            Ok(Some(head)) => head,
            Ok(None) => {
                let _ = self
                    .storage
                    .set_delivery_note_atomic(
                        session_id,
                        client_message_id,
                        fallback_note,
                        Utc::now(),
                    )
                    .await;
                return;
            }
            Err(err) => {
                tracing::warn!(
                    session_id = %session_id,
                    client_message_id = %client_message_id,
                    error = %err,
                    "unable to inspect Codex queue activation candidate"
                );
                let note = format!("{prefix}{ACTIVATION_UNKNOWN_NOTE}");
                let _ = self
                    .storage
                    .set_delivery_note_atomic(session_id, client_message_id, &note, Utc::now())
                    .await;
                return;
            }
        };

        if let Some(expected) = expected_head {
            if head != *expected {
                let _ = self
                    .storage
                    .set_delivery_note_atomic(
                        session_id,
                        client_message_id,
                        fallback_note,
                        Utc::now(),
                    )
                    .await;
                return;
            }
        }

        if self.is_external_collision(session_id) {
            tracing::warn!(
                session_id = %session_id,
                queued_submission_id = %head.id,
                "external_session_collision_prevented"
            );
            return;
        }

        if !self
            .claim_activation_if_dispatchable(session_id, &head, channel_hint)
            .await
        {
            let _ = self
                .storage
                .set_delivery_note_atomic(session_id, client_message_id, fallback_note, Utc::now())
                .await;
            return;
        }

        let note_client_id = head
            .client_message_id
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(client_message_id);

        match self
            .manager
            .codex_activate_queued_submission(session_id, &head.id)
            .await
        {
            Ok(_turn_id) => {
                let note = format!("{prefix}{ACTIVATION_REQUESTED_NOTE}");
                let _ = self
                    .storage
                    .set_delivery_note_atomic(session_id, note_client_id, &note, Utc::now())
                    .await;
                self.notify_presence_refresh(session_id);
            }
            Err(RuntimeError::RpcRejected { message, .. }) => {
                tracing::info!(
                    session_id = %session_id,
                    queued_submission_id = %head.id,
                    error = %message,
                    "Codex queue activation rejected"
                );
                let note = format!("{prefix}{ACTIVATION_REJECTED_NOTE}");
                let _ = self
                    .storage
                    .set_delivery_note_atomic(session_id, client_message_id, &note, Utc::now())
                    .await;
            }
            Err(err) => {
                tracing::warn!(
                    session_id = %session_id,
                    queued_submission_id = %head.id,
                    error = %err,
                    "Codex queue activation outcome unknown"
                );
                let note = format!("{prefix}{ACTIVATION_UNKNOWN_NOTE}");
                let _ = self
                    .storage
                    .set_delivery_note_atomic(session_id, client_message_id, &note, Utc::now())
                    .await;
            }
        }
    }

    async fn observe_queue(&self, session_id: &str, target_ids: &HashSet<String>) {
        let latest = match self.manager.codex_read_queue_page(session_id, None).await {
            Ok(page) => page,
            Err(err) => {
                let first_time = self
                    .unavailable_queue_sessions
                    .lock()
                    .map(|mut set| set.insert(session_id.to_string()))
                    .unwrap_or(false);
                if first_time {
                    tracing::warn!(
                        session_id = %session_id,
                        error = %err,
                        "queue receipt observation unavailable"
                    );
                }
                return;
            }
        };

        let mut inputs = latest.inputs;
        let saved_cursor = self
            .queue_cursors
            .lock()
            .ok()
            .and_then(|map| map.get(session_id).cloned());
        let next_cursor = if let Some(cursor) = saved_cursor {
            match self
                .manager
                .codex_read_queue_page(session_id, Some(&cursor))
                .await
            {
                Ok(older) => {
                    inputs.extend(older.inputs);
                    older.next_cursor
                }
                Err(err) => {
                    tracing::debug!(
                        session_id = %session_id,
                        error = %err,
                        "resetting stale Codex queue cursor"
                    );
                    latest.next_cursor
                }
            }
        } else {
            latest.next_cursor
        };

        if let Ok(mut cursors) = self.queue_cursors.lock() {
            if let Some(next) = next_cursor {
                cursors.insert(session_id.to_string(), next);
            } else {
                cursors.remove(session_id);
            }
        }
        if let Ok(mut unavail) = self.unavailable_queue_sessions.lock() {
            unavail.remove(session_id);
        }

        let now = Utc::now();
        for queued in inputs {
            if !target_ids.contains(&queued.client_message_id) {
                continue;
            }
            if let Err(err) = self
                .storage
                .confirm_delivery_queued_atomic(
                    session_id,
                    &queued.client_message_id,
                    &queued.submission_id,
                    &queued.receipt,
                    now,
                )
                .await
            {
                tracing::warn!(
                    session_id = %session_id,
                    client_message_id = %queued.client_message_id,
                    error = %err,
                    "unable to confirm queued Codex delivery"
                );
            }
        }
    }
}

impl DeliveryCoordinator for StorageDeliveryCoordinator {
    fn recover<'a>(&'a self) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let interrupted = self
                .storage
                .interrupt_submitting_deliveries(Utc::now())
                .await
                .map_err(|e| e.to_string())?;
            if !interrupted.is_empty() {
                tracing::info!(
                    count = interrupted.len(),
                    "recovered interrupted submitting deliveries as unknown"
                );
            }
            Ok(())
        })
    }

    fn claim_activation<'a>(
        &'a self,
        excluded_sessions: &'a HashSet<String>,
    ) -> BoxFuture<'a, Result<Option<ActivationWork>, String>> {
        Box::pin(async move {
            let candidates = self
                .storage
                .list_queued_activation_candidates(excluded_sessions, Utc::now())
                .await
                .map_err(|e| e.to_string())?;
            if candidates.is_empty() {
                return Ok(None);
            }

            let now_inst = Instant::now();
            let chosen = {
                let mut checked = self
                    .activation_checked_at
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                checked.retain(|_, ts| now_inst.duration_since(*ts) < ACTIVATION_CHECK_PRUNE_AFTER);
                let mut found = None;
                for cand in candidates {
                    if checked
                        .get(&cand.delivery_id)
                        .is_some_and(|ts| now_inst.duration_since(*ts) < ACTIVATION_CHECK_COOLDOWN)
                    {
                        continue;
                    }
                    checked.insert(cand.delivery_id.clone(), now_inst);
                    found = Some(cand);
                    break;
                }
                found
            };

            let Some(cand) = chosen else {
                return Ok(None);
            };
            let work = ActivationWork {
                session_id: cand.target_session_id.clone(),
                delivery_id: cand.delivery_id.clone(),
            };
            if let Ok(mut map) = self.activation_contexts.lock() {
                map.insert(cand.delivery_id.clone(), cand);
            }
            Ok(Some(work))
        })
    }

    fn check_activation<'a>(&'a self, work: ActivationWork) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let cand = self
                .activation_contexts
                .lock()
                .ok()
                .and_then(|mut map| map.remove(&work.delivery_id));
            let Some(cand) = cand else {
                return;
            };
            let expected = CodexQueueHead {
                id: cand.queued_submission_id.clone(),
                client_message_id: Some(cand.client_message_id.clone()),
            };
            self.activate_after_submission(
                &cand.target_session_id,
                &cand.client_message_id,
                None,
                Some(&expected),
                Some((&cand.room_id, &cand.channel_id)),
            )
            .await;
        })
    }

    fn claim_delivery<'a>(
        &'a self,
        excluded_sessions: &'a HashSet<String>,
    ) -> BoxFuture<'a, Result<Option<ClaimedDelivery>, String>> {
        Box::pin(async move {
            let channels = self
                .storage
                .list_pending_delivery_channels(excluded_sessions)
                .await
                .map_err(|e| e.to_string())?;
            if channels.is_empty() {
                return Ok(None);
            }

            let now = Utc::now();
            for (room_id, channel_id) in channels {
                let Some(claimed) = self
                    .storage
                    .claim_next_pending_delivery_in_channel(
                        &room_id,
                        &channel_id,
                        excluded_sessions,
                        now,
                    )
                    .await
                    .map_err(|e| e.to_string())?
                else {
                    continue;
                };

                if claimed.delivery.delivery_mode == DeliveryMode::Pull
                    || claimed.target_member_hosting_mode == HostingMode::External
                {
                    continue;
                }

                if let Some(ref rt) = claimed.session_runtime {
                    if let Some(kind) = RuntimeKind::parse(rt) {
                        self.manager
                            .remember_session_runtime(&claimed.delivery.target_session_id, kind);
                    }
                }

                let delivery_id = claimed.delivery.id.clone();
                let target_session_id = claimed.delivery.target_session_id.clone();
                let client_message_id = claimed.delivery.client_message_id.clone();
                let sender = format!("{}（{}）", claimed.sender_name, claimed.sender_id);
                let recipient = if claimed.recipient_name.is_empty() {
                    claimed.recipient_id.clone()
                } else {
                    format!("{}（{}）", claimed.recipient_name, claimed.recipient_id)
                };
                let capabilities = claimed
                    .capabilities
                    .into_iter()
                    .map(|cap| match cap {
                        CapabilityReference::Skill { id, name } => CapabilityRef {
                            kind: "skill".to_string(),
                            id,
                            name,
                        },
                        CapabilityReference::McpServer { id, name } => CapabilityRef {
                            kind: "mcp_server".to_string(),
                            id,
                            name,
                        },
                    })
                    .collect();

                let (projected_content, delivery_images) = project_delivery_content_and_images(
                    self.images_root.as_deref(),
                    &claimed.room_id,
                    &claimed.channel_id,
                    &claimed.message_content,
                    &claimed.workspace_path,
                );

                if let Ok(mut map) = self.delivery_contexts.lock() {
                    map.insert(
                        delivery_id.clone(),
                        (
                            claimed.room_id,
                            claimed.channel_id.clone(),
                            claimed.message_id,
                            claimed.delivery,
                        ),
                    );
                }

                let preferred_reasoning_effort = match self
                    .storage
                    .find_session_model_and_effort_globally(&target_session_id)
                    .await
                {
                    Ok(Some((_rt, _model, effort))) => effort,
                    Ok(None) => None,
                    Err(err) => {
                        tracing::warn!(
                            session_id = %target_session_id,
                            error = %err,
                            "failed to load session effort for delivery resume"
                        );
                        None
                    }
                };

                return Ok(Some(ClaimedDelivery {
                    request: DeliveryRequest {
                        delivery_id,
                        channel_id: claimed.channel_id,
                        sender_channel_id: claimed.sender_channel_id,
                        message_seq: claimed.message_seq,
                        sender,
                        recipient,
                        target_session_id,
                        client_message_id,
                        workspace_path: claimed.workspace_path,
                        content: projected_content,
                        refer_message_seq: claimed.reply_to_message_seq,
                        capabilities,
                        images: delivery_images,
                        steer_if_active: true,
                        preferred_reasoning_effort,
                        prompt_mode: conflua_runtimes::traits::PromptMode::Collaboration,
                        direct_context_header: None,
                    },
                }));
            }
            Ok(None)
        })
    }

    fn submit<'a>(&'a self, work: ClaimedDelivery) -> BoxFuture<'a, Option<DeliveryOutcome>> {
        Box::pin(async move {
            let delivery_id = work.request.delivery_id.clone();
            let sid = work.request.target_session_id.clone();
            if self.is_external_collision(&sid) {
                tracing::warn!(
                    delivery_id = %delivery_id,
                    session_id = %sid,
                    "external_session_collision_prevented"
                );
                return Some(DeliveryOutcome {
                    delivery_id,
                    target_session_id: sid,
                    kind: DeliveryOutcomeKind::Deferred,
                    receipt: None,
                    error: Some(EXTERNAL_SESSION_COLLISION_NOTE.to_string()),
                });
            }
            match self.manager.deliver(&work.request).await {
                Ok(receipt) => Some(DeliveryOutcome {
                    delivery_id,
                    target_session_id: sid,
                    kind: DeliveryOutcomeKind::Submitted,
                    receipt: Some(receipt),
                    error: None,
                }),
                Err(RuntimeError::DeliveryDeferred { message, .. }) => Some(DeliveryOutcome {
                    delivery_id,
                    target_session_id: sid,
                    kind: DeliveryOutcomeKind::Deferred,
                    receipt: None,
                    error: Some(message),
                }),
                Err(RuntimeError::SubmissionUnknown { message, .. }) => Some(DeliveryOutcome {
                    delivery_id,
                    target_session_id: sid,
                    kind: DeliveryOutcomeKind::Unknown,
                    receipt: None,
                    error: Some(if message.trim().is_empty() {
                        UNCERTAIN_SUBMISSION_ERROR.to_string()
                    } else {
                        message
                    }),
                }),
                Err(RuntimeError::Timeout { .. }) => Some(DeliveryOutcome {
                    delivery_id,
                    target_session_id: sid,
                    kind: DeliveryOutcomeKind::Unknown,
                    receipt: None,
                    error: Some(UNCERTAIN_SUBMISSION_ERROR.to_string()),
                }),
                Err(err) => Some(DeliveryOutcome {
                    delivery_id,
                    target_session_id: sid,
                    kind: DeliveryOutcomeKind::Rejected,
                    receipt: None,
                    error: Some(err.to_string()),
                }),
            }
        })
    }

    fn complete<'a>(&'a self, outcome: DeliveryOutcome) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            let ctx = self
                .delivery_contexts
                .lock()
                .ok()
                .and_then(|mut m| m.remove(&outcome.delivery_id));
            let Some((room_id, channel_id, msg_id, mut delivery)) = ctx else {
                return;
            };
            let now = Utc::now();
            delivery.updated_at = now;

            match outcome.kind {
                DeliveryOutcomeKind::Deferred => {
                    let delay_secs = self.next_defer_backoff_seconds(&delivery.id);
                    let reason = outcome
                        .error
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(DEFAULT_DEFERRED_REASON);
                    let next_attempt_at = now + chrono::Duration::seconds(delay_secs);
                    if let Err(err) = self
                        .storage
                        .defer_delivery_atomic(
                            &room_id,
                            &channel_id,
                            &msg_id,
                            &delivery.id,
                            reason,
                            next_attempt_at,
                            now,
                        )
                        .await
                    {
                        tracing::warn!(
                            delivery_id = %delivery.id,
                            error = %err,
                            "unable to persist deferred delivery"
                        );
                    }
                    return;
                }
                DeliveryOutcomeKind::Unknown => {
                    self.clear_retry_count(&delivery.id);
                    delivery.status = DeliveryStatus::Unknown;
                    delivery.error = Some(
                        outcome
                            .error
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or_else(|| UNCERTAIN_SUBMISSION_ERROR.to_string()),
                    );
                }
                DeliveryOutcomeKind::Rejected => {
                    self.clear_retry_count(&delivery.id);
                    delivery.status = DeliveryStatus::Rejected;
                    delivery.error = outcome.error;
                }
                DeliveryOutcomeKind::Submitted => {
                    self.clear_retry_count(&delivery.id);
                    if let Some(receipt) = outcome.receipt {
                        match receipt.method {
                            conflua_runtimes::traits::SubmissionMethod::Queue => {
                                delivery.status = DeliveryStatus::Queued;
                                delivery.queued_at = Some(now);
                                delivery.queued_submission_id = Some(receipt.submission_id);
                                delivery.submission_method = Some(SubmissionMethod::Queue);
                                delivery.receipt = (!receipt.raw.is_null()).then_some(receipt.raw);
                            }
                            conflua_runtimes::traits::SubmissionMethod::Steer => {
                                delivery.status = DeliveryStatus::Queued;
                                delivery.submission_method = Some(SubmissionMethod::Steer);
                                delivery.steered_turn_id =
                                    Some(if receipt.submission_id.trim().is_empty() {
                                        delivery.client_message_id.clone()
                                    } else {
                                        receipt.submission_id
                                    });
                                delivery.queued_at = None;
                                delivery.queued_submission_id = None;
                                delivery.receipt = None;
                                delivery.activation_attempted_at = None;
                            }
                            conflua_runtimes::traits::SubmissionMethod::Prompt => {
                                let turn_id = if receipt.submission_id.trim().is_empty() {
                                    delivery.client_message_id.clone()
                                } else {
                                    receipt.submission_id
                                };
                                delivery.status = DeliveryStatus::Received;
                                delivery.submission_method = Some(SubmissionMethod::Prompt);
                                delivery.received_at = Some(now);
                                delivery.received_item_id =
                                    Some(delivery.client_message_id.clone());
                                delivery.received_turn_id = Some(turn_id);
                                delivery.queued_at = None;
                                delivery.queued_submission_id = None;
                                delivery.receipt = None;
                                delivery.activation_attempted_at = None;
                                delivery.steered_turn_id = None;
                            }
                        }
                    } else {
                        delivery.status = DeliveryStatus::Rejected;
                        delivery.error = outcome.error;
                    }
                }
            }

            let is_prompt_received = delivery.status == DeliveryStatus::Received
                && delivery.submission_method == Some(SubmissionMethod::Prompt);
            let is_queued_queue = delivery.status == DeliveryStatus::Queued
                && delivery.submission_method == Some(SubmissionMethod::Queue);
            let target_session_id = delivery.target_session_id.clone();
            let client_message_id = delivery.client_message_id.clone();
            let submission_note = delivery.note.clone();

            match self
                .storage
                .complete_delivery_atomic(&room_id, &channel_id, &msg_id, &delivery)
                .await
            {
                Ok(()) => {
                    if is_queued_queue {
                        self.activate_after_submission(
                            &target_session_id,
                            &client_message_id,
                            submission_note.as_deref(),
                            None,
                            Some((&room_id, &channel_id)),
                        )
                        .await;
                    } else if is_prompt_received {
                        self.notify_presence_refresh(&target_session_id);
                    }
                }
                Err(err) => {
                    tracing::warn!(
                        delivery_id = %delivery.id,
                        error = %err,
                        "unable to persist completed delivery"
                    );
                }
            }
        })
    }

    fn unconfirmed_inputs<'a>(
        &'a self,
    ) -> BoxFuture<'a, Result<HashMap<String, Vec<String>>, String>> {
        Box::pin(async move {
            self.storage
                .list_unconfirmed_codex_inputs()
                .await
                .map_err(|e| e.to_string())
        })
    }

    fn observe<'a>(&'a self, session_id: String, client_ids: Vec<String>) -> BoxFuture<'a, ()> {
        Box::pin(async move {
            if client_ids.is_empty() {
                return;
            }
            let target_ids: HashSet<String> = client_ids.into_iter().collect();
            self.observe_queue(&session_id, &target_ids).await;

            let latest = match self.manager.codex_read_input_page(&session_id, None).await {
                Ok(page) => page,
                Err(err) => {
                    let first_time = self
                        .unavailable_history_sessions
                        .lock()
                        .map(|mut set| set.insert(session_id.clone()))
                        .unwrap_or(false);
                    if first_time {
                        if matches!(
                            err,
                            RuntimeError::SessionUnavailable { .. }
                                | RuntimeError::RpcRejected { code: -32601, .. }
                        ) {
                            tracing::info!(
                                session_id = %session_id,
                                error = %err,
                                "input receipt observation unavailable"
                            );
                        } else {
                            tracing::warn!(
                                session_id = %session_id,
                                error = %err,
                                "input receipt observation unavailable"
                            );
                        }
                    }
                    return;
                }
            };

            let mut inputs = latest.inputs;
            let saved_cursor = self
                .history_cursors
                .lock()
                .ok()
                .and_then(|map| map.get(&session_id).cloned());
            let next_cursor = if let Some(cursor) = saved_cursor {
                match self
                    .manager
                    .codex_read_input_page(&session_id, Some(&cursor))
                    .await
                {
                    Ok(older) => {
                        inputs.extend(older.inputs);
                        older.next_cursor
                    }
                    Err(err) => {
                        tracing::debug!(
                            session_id = %session_id,
                            error = %err,
                            "resetting stale Codex input history cursor"
                        );
                        latest.next_cursor
                    }
                }
            } else {
                latest.next_cursor
            };

            if let Ok(mut cursors) = self.history_cursors.lock() {
                if let Some(next) = next_cursor {
                    cursors.insert(session_id.clone(), next);
                } else {
                    cursors.remove(&session_id);
                }
            }
            if let Ok(mut unavail) = self.unavailable_history_sessions.lock() {
                unavail.remove(&session_id);
            }

            let now = Utc::now();
            let mut confirmed = false;
            for received in inputs {
                if !target_ids.contains(&received.client_message_id) {
                    continue;
                }
                match self
                    .storage
                    .confirm_delivery_received_atomic(
                        &session_id,
                        &received.client_message_id,
                        &received.item_id,
                        &received.turn_id,
                        now,
                    )
                    .await
                {
                    Ok(true) => confirmed = true,
                    Ok(false) => {}
                    Err(err) => {
                        tracing::warn!(
                            session_id = %session_id,
                            client_message_id = %received.client_message_id,
                            error = %err,
                            "unable to confirm received Codex delivery"
                        );
                    }
                }
            }

            if confirmed {
                self.notify_presence_refresh(&session_id);
            }
        })
    }
}
