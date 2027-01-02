use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};

use chrono::{DateTime, SecondsFormat, Utc};
use conflua_domain::models::{compact_persisted_steps, DirectStepSummary};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::sync::broadcast;

use super::ansi::{sanitize_event, AnsiEventStreamRenderer};
use super::direct_bridge::{DirectTurnAggregator, DirectTurnStart};
use super::types::TerminalActivityEvent;
use crate::traits::RuntimeKind;

pub const MAX_SESSION_BYTES: usize = 512 * 1024;
pub const MAX_SESSIONS: usize = 64;
pub const SUBSCRIBER_QUEUE_SIZE: usize = 256;
pub const DEFAULT_MAX_SUBSCRIPTIONS: usize = 16;
const PROGRESS_QUEUE_SIZE: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberActivityProgress {
    pub session_id: String,
    pub turn_id: String,
    pub step_count: usize,
    pub started_at: Option<String>,
    pub is_running: bool,
}

struct ActiveTurnProgressState {
    turn_id: String,
    started_at: Option<String>,
    seen_step_ids: HashSet<String>,
    has_plan: bool,
    is_running: bool,
}

impl ActiveTurnProgressState {
    fn new_running(turn_id: String, started_at: Option<String>) -> Self {
        Self {
            turn_id,
            started_at,
            seen_step_ids: HashSet::new(),
            has_plan: false,
            is_running: true,
        }
    }

    fn step_count(&self) -> usize {
        self.seen_step_ids.len() + usize::from(self.has_plan)
    }

    fn to_progress(&self, session_id: &str) -> MemberActivityProgress {
        MemberActivityProgress {
            session_id: session_id.to_string(),
            turn_id: self.turn_id.clone(),
            step_count: self.step_count(),
            started_at: self.started_at.clone(),
            is_running: self.is_running,
        }
    }
}

fn non_empty_ts(ts: &str) -> Option<String> {
    let trimmed = ts.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

#[derive(Debug, Clone, Error, PartialEq, Eq)]
#[error("terminal buffer capacity exceeded")]
pub struct TerminalCapacityExceededError;

#[derive(Debug, Clone, Copy, Error, PartialEq, Eq)]
pub enum TerminalSubscribeError {
    #[error("terminal subscriber limit reached")]
    CapacityExceeded,
    #[error("terminal hub is closed")]
    Unavailable,
}

fn utc_now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

#[derive(Debug, Clone)]
enum BufferEntry {
    Event {
        byte_size: usize,
        wire_json: Arc<str>,
        event: Arc<TerminalActivityEvent>,
    },
    RawBytes {
        bytes: Arc<[u8]>,
    },
}

impl BufferEntry {
    fn byte_size(&self) -> usize {
        match self {
            Self::Event { byte_size, .. } => *byte_size,
            Self::RawBytes { bytes } => bytes.len(),
        }
    }
}

type SerializedEvent = (Arc<TerminalActivityEvent>, Arc<str>);

struct SessionBuffer {
    entries: VecDeque<BufferEntry>,
    byte_count: usize,
    next_seq: u64,
    has_live_data: bool,
    ansi_renderer: AnsiEventStreamRenderer,
    /// Tracks whether `ansi_renderer` has processed every entry currently in `entries`.
    /// When `bytes_subscribers == 0`, live appends skip ANSI rendering and set this to `false`
    /// so we pay zero ANSI/Regex cost until an ANSI subscriber actually attaches.
    ansi_renderer_synced: bool,
    bytes_tx: broadcast::Sender<Vec<u8>>,
    event_tx: broadcast::Sender<SerializedEvent>,
    active_progress: Option<ActiveTurnProgressState>,
}

impl SessionBuffer {
    fn new(queue_size: usize) -> Self {
        let cap = queue_size.max(1);
        let (bytes_tx, _) = broadcast::channel(cap);
        let (event_tx, _) = broadcast::channel(cap);
        Self {
            entries: VecDeque::new(),
            byte_count: 0,
            next_seq: 1,
            has_live_data: false,
            ansi_renderer: AnsiEventStreamRenderer::new(),
            ansi_renderer_synced: true,
            bytes_tx,
            event_tx,
            active_progress: None,
        }
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.byte_count = 0;
        self.has_live_data = false;
        self.ansi_renderer = AnsiEventStreamRenderer::new();
        self.ansi_renderer_synced = true;
        self.active_progress = None;
    }

    fn stop_active_progress(&mut self, session_id: &str) -> Option<MemberActivityProgress> {
        let mut state = self.active_progress.take()?;
        if !state.is_running {
            return None;
        }
        state.is_running = false;
        Some(state.to_progress(session_id))
    }

    fn ensure_running_progress(
        &mut self,
        turn_id: &str,
        ts: &str,
    ) -> Option<(&mut ActiveTurnProgressState, bool)> {
        let same_turn = self
            .active_progress
            .as_ref()
            .is_some_and(|state| state.turn_id == turn_id);
        if same_turn {
            let state = self.active_progress.as_mut()?;
            if !state.is_running {
                return None;
            }
            return Some((state, false));
        }
        self.active_progress = Some(ActiveTurnProgressState::new_running(
            turn_id.to_string(),
            non_empty_ts(ts),
        ));
        Some((self.active_progress.as_mut()?, true))
    }

    /// Incrementally update O(1) active-turn progress and return `Some` only when
    /// `turn_id`, `step_count`, or `is_running` actually changed.
    fn apply_progress_event(
        &mut self,
        session_id: &str,
        event: &TerminalActivityEvent,
    ) -> Option<MemberActivityProgress> {
        match event {
            TerminalActivityEvent::TurnStarted { turn_id, ts, .. } => {
                let turn_id = turn_id.trim();
                if turn_id.is_empty() {
                    return None;
                }
                if self.active_progress.as_ref().is_some_and(|state| {
                    state.turn_id == turn_id && state.is_running && state.step_count() == 0
                }) {
                    return None;
                }
                let state =
                    ActiveTurnProgressState::new_running(turn_id.to_string(), non_empty_ts(ts));
                let progress = state.to_progress(session_id);
                self.active_progress = Some(state);
                Some(progress)
            }
            TerminalActivityEvent::TurnFinished { turn_id, .. } => {
                let state = self.active_progress.as_mut()?;
                let trimmed = turn_id.trim();
                if !trimmed.is_empty() && state.turn_id != trimmed {
                    return None;
                }
                if !state.is_running {
                    return None;
                }
                state.is_running = false;
                Some(state.to_progress(session_id))
            }
            TerminalActivityEvent::Error {
                turn_id,
                will_retry,
                ..
            } => {
                if *will_retry == Some(true) {
                    return None;
                }
                let state = self.active_progress.as_mut()?;
                let matches = turn_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .is_none_or(|id| id == state.turn_id);
                if !matches || !state.is_running {
                    return None;
                }
                state.is_running = false;
                Some(state.to_progress(session_id))
            }
            TerminalActivityEvent::ReasoningDelta {
                turn_id,
                item_id,
                ts,
                ..
            }
            | TerminalActivityEvent::ReasoningCompleted {
                turn_id,
                item_id,
                ts,
                ..
            } => {
                let turn_id = turn_id.trim();
                if turn_id.is_empty() {
                    return None;
                }
                let (state, mut changed) = self.ensure_running_progress(turn_id, ts)?;
                if !item_id.is_empty() && !state.seen_step_ids.contains(item_id.as_str()) {
                    state.seen_step_ids.insert(item_id.clone());
                    changed = true;
                }
                changed.then(|| state.to_progress(session_id))
            }
            TerminalActivityEvent::StepStarted {
                turn_id,
                item_id,
                ts,
                conflua_summary,
                ..
            }
            | TerminalActivityEvent::StepFinished {
                turn_id,
                item_id,
                ts,
                conflua_summary,
                ..
            } => {
                let turn_id = turn_id.trim();
                if turn_id.is_empty() {
                    return None;
                }
                let is_self_publish = conflua_summary
                    .as_ref()
                    .is_some_and(|summary| summary.tool == "message_publish");
                let (state, mut changed) = self.ensure_running_progress(turn_id, ts)?;
                if is_self_publish {
                    if !item_id.is_empty() && state.seen_step_ids.remove(item_id.as_str()) {
                        changed = true;
                    }
                } else if !item_id.is_empty() && !state.seen_step_ids.contains(item_id.as_str()) {
                    state.seen_step_ids.insert(item_id.clone());
                    changed = true;
                }
                changed.then(|| state.to_progress(session_id))
            }
            TerminalActivityEvent::PlanUpdated { turn_id, ts, .. } => {
                let turn_id = turn_id.trim();
                if turn_id.is_empty() {
                    return None;
                }
                let (state, mut changed) = self.ensure_running_progress(turn_id, ts)?;
                if !state.has_plan {
                    state.has_plan = true;
                    changed = true;
                }
                changed.then(|| state.to_progress(session_id))
            }
            TerminalActivityEvent::AssistantDelta { turn_id, ts, .. }
            | TerminalActivityEvent::AssistantCompleted { turn_id, ts, .. }
            | TerminalActivityEvent::StepOutputDelta { turn_id, ts, .. } => {
                let turn_id = turn_id.trim();
                if turn_id.is_empty() {
                    return None;
                }
                let (state, changed) = self.ensure_running_progress(turn_id, ts)?;
                changed.then(|| state.to_progress(session_id))
            }
        }
    }

    fn append_entry(&mut self, entry: BufferEntry, max_bytes: usize) {
        let size = entry.byte_size();
        self.entries.push_back(entry);
        self.byte_count += size;
        while self.byte_count > max_bytes {
            if let Some(evicted) = self.entries.pop_front() {
                self.byte_count = self.byte_count.saturating_sub(evicted.byte_size());
            } else {
                break;
            }
        }
    }

    /// Stamp an already-sanitized event with monotonic `seq` + `ts` and serialize its wire JSON
    /// once so byte accounting, history storage, and live broadcast share the same `Arc<str>`.
    fn stamp_sanitized_event(
        &mut self,
        mut sanitized: TerminalActivityEvent,
    ) -> (Arc<TerminalActivityEvent>, Arc<str>, usize) {
        let seq = self.next_seq;
        self.next_seq += 1;
        sanitized.set_stamp(seq, utc_now_iso);
        let wire_json: Arc<str> = serde_json::to_string(&sanitized)
            .unwrap_or_else(|_| "{}".to_string())
            .into();
        let byte_size = wire_json.len();
        (Arc::new(sanitized), wire_json, byte_size)
    }

    fn render_entries_with(
        entries: &[BufferEntry],
        renderer: &mut AnsiEventStreamRenderer,
    ) -> Vec<u8> {
        let mut out = Vec::new();
        for entry in entries {
            match entry {
                BufferEntry::Event { event, .. } => {
                    let rendered = renderer.render_event(event);
                    if !rendered.is_empty() {
                        out.extend_from_slice(&rendered);
                    }
                }
                BufferEntry::RawBytes { bytes } => out.extend_from_slice(bytes),
            }
        }
        out
    }

    fn render_deque_with(
        entries: &VecDeque<BufferEntry>,
        renderer: &mut AnsiEventStreamRenderer,
    ) -> Vec<u8> {
        let mut out = Vec::new();
        for entry in entries {
            match entry {
                BufferEntry::Event { event, .. } => {
                    let rendered = renderer.render_event(event);
                    if !rendered.is_empty() {
                        out.extend_from_slice(&rendered);
                    }
                }
                BufferEntry::RawBytes { bytes } => out.extend_from_slice(bytes),
            }
        }
        out
    }
}

/// Per-session isolated state with atomic subscriber counters so the global registry never
/// needs to lock a session buffer to inspect subscriber counts or evict idle sessions.
struct SessionSlot {
    bytes_subscribers: AtomicUsize,
    event_subscribers: AtomicUsize,
    buffer: Mutex<SessionBuffer>,
}

impl SessionSlot {
    fn new(queue_size: usize) -> Self {
        Self {
            bytes_subscribers: AtomicUsize::new(0),
            event_subscribers: AtomicUsize::new(0),
            buffer: Mutex::new(SessionBuffer::new(queue_size)),
        }
    }

    fn has_subscribers(&self) -> bool {
        self.bytes_subscribers.load(Ordering::Acquire) > 0
            || self.event_subscribers.load(Ordering::Acquire) > 0
    }

    fn subscriber_count(&self) -> usize {
        self.bytes_subscribers.load(Ordering::Acquire)
            + self.event_subscribers.load(Ordering::Acquire)
    }
}

/// Lightweight global registry mapping `session_id -> Arc<SessionSlot>`, LRU order, and global
/// subscription quota. Never holds any per-session `Mutex<SessionBuffer>`.
struct HubRegistry {
    max_session_bytes: usize,
    max_sessions: usize,
    subscriber_queue_size: usize,
    max_subscriptions: usize,
    reserved_subscriptions: usize,
    closed: bool,
    sessions: HashMap<String, Arc<SessionSlot>>,
    /// LRU order: front = least recently used, back = most recently used.
    order: VecDeque<String>,
}

impl HubRegistry {
    fn has_session_slot(&self, session_id: &str) -> bool {
        if self.sessions.contains_key(session_id) || self.sessions.len() < self.max_sessions {
            return true;
        }
        self.sessions.values().any(|slot| !slot.has_subscribers())
    }

    fn touch(&mut self, session_id: &str) {
        if self.order.back().is_some_and(|back| back == session_id) {
            return;
        }
        if let Some(pos) = self.order.iter().position(|id| id == session_id) {
            if let Some(existing) = self.order.remove(pos) {
                self.order.push_back(existing);
                return;
            }
        }
        self.order.push_back(session_id.to_string());
    }

    fn get_or_create_slot(&mut self, session_id: &str) -> Option<(Arc<SessionSlot>, usize)> {
        let max_bytes = self.max_session_bytes;
        if let Some(existing) = self.sessions.get(session_id).cloned() {
            self.touch(session_id);
            return Some((existing, max_bytes));
        }
        if self.sessions.len() >= self.max_sessions {
            let evict_key = self
                .order
                .iter()
                .find(|key| {
                    self.sessions
                        .get(key.as_str())
                        .is_some_and(|slot| !slot.has_subscribers())
                })
                .cloned()?;
            self.sessions.remove(&evict_key);
            if let Some(pos) = self.order.iter().position(|id| id == &evict_key) {
                self.order.remove(pos);
            }
        }
        let slot = Arc::new(SessionSlot::new(self.subscriber_queue_size));
        self.sessions
            .insert(session_id.to_string(), Arc::clone(&slot));
        self.order.push_back(session_id.to_string());
        Some((slot, max_bytes))
    }
}

/// RAII reservation occupying one slot of `TerminalHub`'s global `max_subscriptions` budget.
///
/// Acquired before invoking `prepare_terminal` so concurrent connections cannot exceed the
/// global subscription cap or race during preparation; automatically released on drop.
pub struct SubscriptionReservation {
    registry: Arc<Mutex<HubRegistry>>,
    active: bool,
}

impl SubscriptionReservation {
    fn disarm(&mut self) {
        self.active = false;
    }

    fn release(&mut self) {
        if !self.active {
            return;
        }
        self.active = false;
        if let Ok(mut reg) = self.registry.lock() {
            reg.reserved_subscriptions = reg.reserved_subscriptions.saturating_sub(1);
        }
    }
}

impl Drop for SubscriptionReservation {
    fn drop(&mut self) {
        self.release();
    }
}

/// Real-time ANSI byte subscription backed by `tokio::sync::broadcast`.
pub struct TerminalSubscription {
    pub initial_bytes: Vec<u8>,
    registry: Arc<Mutex<HubRegistry>>,
    slot: Weak<SessionSlot>,
    rx: broadcast::Receiver<Vec<u8>>,
    renderer: AnsiEventStreamRenderer,
    reservation: Option<SubscriptionReservation>,
    active: bool,
}

impl TerminalSubscription {
    pub async fn recv(&mut self) -> Option<Vec<u8>> {
        loop {
            match self.rx.recv().await {
                Ok(data) if !data.is_empty() => return Some(data),
                Ok(_) => continue,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    }

    pub fn render_event(&mut self, event: &TerminalActivityEvent) -> Vec<u8> {
        self.renderer.render_event(event)
    }

    pub fn close(mut self) {
        self.unsubscribe();
    }

    fn unsubscribe(&mut self) {
        if !self.active {
            return;
        }
        self.active = false;
        if let Some(mut res) = self.reservation.take() {
            res.disarm();
        }
        if let Some(slot) = self.slot.upgrade() {
            slot.bytes_subscribers.fetch_sub(1, Ordering::AcqRel);
        }
        if let Ok(mut reg) = self.registry.lock() {
            reg.reserved_subscriptions = reg.reserved_subscriptions.saturating_sub(1);
        }
    }
}

impl Drop for TerminalSubscription {
    fn drop(&mut self) {
        self.unsubscribe();
    }
}

/// Real-time structured activity event subscription backed by `tokio::sync::broadcast`.
pub struct TerminalEventSubscription {
    pub initial_events: Vec<TerminalActivityEvent>,
    initial_events_json: Vec<Arc<str>>,
    registry: Arc<Mutex<HubRegistry>>,
    slot: Weak<SessionSlot>,
    rx: broadcast::Receiver<SerializedEvent>,
    reservation: Option<SubscriptionReservation>,
    active: bool,
}

impl TerminalEventSubscription {
    /// Pre-serialized wire JSON strings corresponding 1-to-1 with `initial_events`.
    pub fn initial_events_json(&self) -> &[Arc<str>] {
        &self.initial_events_json
    }

    pub async fn recv(&mut self) -> Option<TerminalActivityEvent> {
        self.recv_serialized().await.map(|(ev, _)| (*ev).clone())
    }

    /// Receive the next live event along with its pre-serialized wire JSON payload.
    pub async fn recv_serialized(&mut self) -> Option<(Arc<TerminalActivityEvent>, Arc<str>)> {
        loop {
            match self.rx.recv().await {
                Ok(pair) => return Some(pair),
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    }

    pub fn close(mut self) {
        self.unsubscribe();
    }

    fn unsubscribe(&mut self) {
        if !self.active {
            return;
        }
        self.active = false;
        if let Some(mut res) = self.reservation.take() {
            res.disarm();
        }
        if let Some(slot) = self.slot.upgrade() {
            slot.event_subscribers.fetch_sub(1, Ordering::AcqRel);
        }
        if let Ok(mut reg) = self.registry.lock() {
            reg.reserved_subscriptions = reg.reserved_subscriptions.saturating_sub(1);
        }
    }
}

impl Drop for TerminalEventSubscription {
    fn drop(&mut self) {
        self.unsubscribe();
    }
}

/// Thread-safe in-memory ring-buffered terminal hub with per-session locks, pre-serialized
/// event JSON, and on-demand ANSI rendering.
#[derive(Clone)]
pub struct TerminalHub {
    registry: Arc<Mutex<HubRegistry>>,
    progress_tx: broadcast::Sender<MemberActivityProgress>,
}

pub type SessionTerminalHub = TerminalHub;

impl Default for TerminalHub {
    fn default() -> Self {
        Self::new(MAX_SESSION_BYTES, MAX_SESSIONS, SUBSCRIBER_QUEUE_SIZE)
    }
}

impl TerminalHub {
    pub fn new(
        max_session_bytes: usize,
        max_sessions: usize,
        subscriber_queue_size: usize,
    ) -> Self {
        Self::with_limits(
            max_session_bytes,
            max_sessions,
            subscriber_queue_size,
            DEFAULT_MAX_SUBSCRIPTIONS,
        )
    }

    pub fn with_limits(
        max_session_bytes: usize,
        max_sessions: usize,
        subscriber_queue_size: usize,
        max_subscriptions: usize,
    ) -> Self {
        let (progress_tx, _) = broadcast::channel(PROGRESS_QUEUE_SIZE);
        Self {
            registry: Arc::new(Mutex::new(HubRegistry {
                max_session_bytes: max_session_bytes.max(1),
                max_sessions: max_sessions.max(1),
                subscriber_queue_size: subscriber_queue_size.max(1),
                max_subscriptions: max_subscriptions.max(1),
                reserved_subscriptions: 0,
                closed: false,
                sessions: HashMap::new(),
                order: VecDeque::new(),
            })),
            progress_tx,
        }
    }

    pub fn subscribe_progress(&self) -> broadcast::Receiver<MemberActivityProgress> {
        self.progress_tx.subscribe()
    }

    pub fn snapshot_active_turn_progress(
        &self,
        session_id: &str,
    ) -> Option<MemberActivityProgress> {
        let trimmed = session_id.trim();
        if trimmed.is_empty() {
            return None;
        }
        let (canonical_id, slot) = {
            let reg = self.registry.lock().ok()?;
            if let Some((key, value)) = reg.sessions.get_key_value(trimmed) {
                (key.clone(), Arc::clone(value))
            } else {
                reg.sessions
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(trimmed))
                    .map(|(key, value)| (key.clone(), Arc::clone(value)))?
            }
        };
        let buffer = slot.buffer.lock().ok()?;
        let state = buffer.active_progress.as_ref()?;
        if !state.is_running {
            return None;
        }
        Some(state.to_progress(&canonical_id))
    }

    pub fn with_max_subscriptions(self, max_subscriptions: usize) -> Self {
        if let Ok(mut reg) = self.registry.lock() {
            reg.max_subscriptions = max_subscriptions.max(1);
        }
        self
    }

    pub fn active_reservations(&self) -> usize {
        self.registry
            .lock()
            .map(|reg| reg.reserved_subscriptions)
            .unwrap_or(0)
    }

    pub fn is_closed(&self) -> bool {
        self.registry.lock().map(|reg| reg.closed).unwrap_or(true)
    }

    fn get_slot(&self, session_id: &str, touch: bool) -> Option<Arc<SessionSlot>> {
        let mut reg = self.registry.lock().ok()?;
        let slot = reg.sessions.get(session_id).cloned()?;
        if touch {
            reg.touch(session_id);
        }
        Some(slot)
    }

    fn get_or_create_slot(&self, session_id: &str) -> Option<(Arc<SessionSlot>, usize)> {
        let mut reg = self.registry.lock().ok()?;
        reg.get_or_create_slot(session_id)
    }

    pub fn append_event(
        &self,
        session_id: &str,
        event: TerminalActivityEvent,
    ) -> Option<TerminalActivityEvent> {
        // Sanitize outside all locks so regex/string work never blocks any mutex.
        let sanitized = sanitize_event(event);
        let (slot, max_bytes) = self.get_or_create_slot(session_id)?;
        let (stamped_event, progress_update) = {
            let mut buffer = slot.buffer.lock().ok()?;
            let (stamped, wire_json, byte_size) = buffer.stamp_sanitized_event(sanitized);
            buffer.append_entry(
                BufferEntry::Event {
                    byte_size,
                    wire_json: Arc::clone(&wire_json),
                    event: Arc::clone(&stamped),
                },
                max_bytes,
            );
            buffer.has_live_data = true;
            let progress_update = buffer.apply_progress_event(session_id, &stamped);
            if slot.event_subscribers.load(Ordering::Acquire) > 0 {
                let _ = buffer.event_tx.send((Arc::clone(&stamped), wire_json));
            }
            if slot.bytes_subscribers.load(Ordering::Acquire) > 0 {
                let rendered = buffer.ansi_renderer.render_event(&stamped);
                if !rendered.is_empty() {
                    let _ = buffer.bytes_tx.send(rendered);
                }
            } else {
                buffer.ansi_renderer_synced = false;
            }
            ((*stamped).clone(), progress_update)
        };
        if let Some(progress) = progress_update {
            let _ = self.progress_tx.send(progress);
        }
        Some(stamped_event)
    }

    pub fn append_events(
        &self,
        session_id: &str,
        events: Vec<TerminalActivityEvent>,
    ) -> Vec<TerminalActivityEvent> {
        if events.is_empty() {
            return Vec::new();
        }
        // Sanitize the entire batch outside all locks.
        let sanitized_batch: Vec<TerminalActivityEvent> =
            events.into_iter().map(sanitize_event).collect();
        let Some((slot, max_bytes)) = self.get_or_create_slot(session_id) else {
            return Vec::new();
        };
        let (out, progress_updates) = {
            let Ok(mut buffer) = slot.buffer.lock() else {
                return Vec::new();
            };
            let mut stamped_entries = Vec::with_capacity(sanitized_batch.len());
            let mut progress_updates = Vec::new();
            for sanitized in sanitized_batch {
                let (stamped, wire_json, byte_size) = buffer.stamp_sanitized_event(sanitized);
                buffer.append_entry(
                    BufferEntry::Event {
                        byte_size,
                        wire_json: Arc::clone(&wire_json),
                        event: Arc::clone(&stamped),
                    },
                    max_bytes,
                );
                if let Some(progress) = buffer.apply_progress_event(session_id, &stamped) {
                    progress_updates.push(progress);
                }
                stamped_entries.push((stamped, wire_json));
            }
            buffer.has_live_data = true;
            let has_event_subs = slot.event_subscribers.load(Ordering::Acquire) > 0;
            let has_bytes_subs = slot.bytes_subscribers.load(Ordering::Acquire) > 0;
            if !has_bytes_subs {
                buffer.ansi_renderer_synced = false;
            }
            let mut out = Vec::with_capacity(stamped_entries.len());
            for (stamped, wire_json) in stamped_entries {
                if has_event_subs {
                    let _ = buffer.event_tx.send((Arc::clone(&stamped), wire_json));
                }
                if has_bytes_subs {
                    let rendered = buffer.ansi_renderer.render_event(&stamped);
                    if !rendered.is_empty() {
                        let _ = buffer.bytes_tx.send(rendered);
                    }
                }
                out.push((*stamped).clone());
            }
            (out, progress_updates)
        };
        for progress in progress_updates {
            let _ = self.progress_tx.send(progress);
        }
        out
    }

    pub fn seed_events_if_empty(
        &self,
        session_id: &str,
        events: Vec<TerminalActivityEvent>,
    ) -> bool {
        if events.is_empty() {
            return false;
        }
        // Sanitize outside all locks.
        let sanitized_batch: Vec<TerminalActivityEvent> =
            events.into_iter().map(sanitize_event).collect();
        let Some((slot, max_bytes)) = self.get_or_create_slot(session_id) else {
            return false;
        };
        let Ok(mut buffer) = slot.buffer.lock() else {
            return false;
        };
        if !buffer.entries.is_empty() || buffer.has_live_data {
            return false;
        }
        for sanitized in sanitized_batch {
            let (stamped, wire_json, byte_size) = buffer.stamp_sanitized_event(sanitized);
            buffer.append_entry(
                BufferEntry::Event {
                    byte_size,
                    wire_json,
                    event: stamped,
                },
                max_bytes,
            );
        }
        if buffer.entries.is_empty() {
            return false;
        }
        let has_event_subs = slot.event_subscribers.load(Ordering::Acquire) > 0;
        let has_bytes_subs = slot.bytes_subscribers.load(Ordering::Acquire) > 0;
        buffer.ansi_renderer = AnsiEventStreamRenderer::new();
        if !has_bytes_subs {
            buffer.ansi_renderer_synced = false;
            if has_event_subs {
                for entry in &buffer.entries {
                    if let BufferEntry::Event {
                        event, wire_json, ..
                    } = entry
                    {
                        let _ = buffer
                            .event_tx
                            .send((Arc::clone(event), Arc::clone(wire_json)));
                    }
                }
            }
            return true;
        }

        buffer.ansi_renderer_synced = true;
        let SessionBuffer {
            entries,
            ansi_renderer,
            event_tx,
            bytes_tx,
            ..
        } = &mut *buffer;
        for entry in entries.iter() {
            if let BufferEntry::Event {
                event, wire_json, ..
            } = entry
            {
                let rendered = ansi_renderer.render_event(event);
                if has_event_subs {
                    let _ = event_tx.send((Arc::clone(event), Arc::clone(wire_json)));
                }
                if !rendered.is_empty() {
                    let _ = bytes_tx.send(rendered);
                }
            }
        }
        true
    }

    pub fn append(&self, session_id: &str, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        let Some((slot, max_bytes)) = self.get_or_create_slot(session_id) else {
            return;
        };
        let slice = if data.len() > max_bytes {
            &data[data.len() - max_bytes..]
        } else {
            data
        };
        let owned_arc: Arc<[u8]> = Arc::from(slice);
        let Ok(mut buffer) = slot.buffer.lock() else {
            return;
        };
        buffer.append_entry(
            BufferEntry::RawBytes {
                bytes: Arc::clone(&owned_arc),
            },
            max_bytes,
        );
        buffer.has_live_data = true;
        if slot.bytes_subscribers.load(Ordering::Acquire) > 0 {
            let _ = buffer.bytes_tx.send(owned_arc.to_vec());
        }
    }

    pub fn seed_if_empty(&self, session_id: &str, data: &[u8]) -> bool {
        if data.is_empty() {
            return false;
        }
        let Some((slot, max_bytes)) = self.get_or_create_slot(session_id) else {
            return false;
        };
        let slice = if data.len() > max_bytes {
            &data[data.len() - max_bytes..]
        } else {
            data
        };
        let owned_arc: Arc<[u8]> = Arc::from(slice);
        let Ok(mut buffer) = slot.buffer.lock() else {
            return false;
        };
        if !buffer.entries.is_empty() || buffer.has_live_data {
            return false;
        }
        buffer.append_entry(
            BufferEntry::RawBytes {
                bytes: Arc::clone(&owned_arc),
            },
            max_bytes,
        );
        if slot.bytes_subscribers.load(Ordering::Acquire) > 0 {
            let _ = buffer.bytes_tx.send(owned_arc.to_vec());
        }
        true
    }

    pub fn has_buffer(&self, session_id: &str) -> bool {
        let Some(slot) = self.get_slot(session_id, true) else {
            return false;
        };
        slot.buffer
            .lock()
            .map(|b| !b.entries.is_empty())
            .unwrap_or(false)
    }

    pub fn buffer_byte_count(&self, session_id: &str) -> usize {
        let Some(slot) = self.get_slot(session_id, false) else {
            return 0;
        };
        slot.buffer.lock().map(|b| b.byte_count).unwrap_or(0)
    }

    /// Return the latest stamped event sequence number for `session_id` (`0` if empty/absent)
    /// without consuming a subscription slot.
    pub fn latest_event_seq(&self, session_id: &str) -> u64 {
        let Some(slot) = self.get_slot(session_id, false) else {
            return 0;
        };
        slot.buffer
            .lock()
            .map(|b| b.next_seq.saturating_sub(1))
            .unwrap_or(0)
    }

    /// Snapshot bounded execution steps for the latest non-empty `turn_id` in `session_id`,
    /// excluding self-referential `message_publish` MCP steps.
    pub fn snapshot_latest_turn_steps(
        &self,
        session_id: &str,
    ) -> Option<(String, Vec<DirectStepSummary>, Option<i64>)> {
        let trimmed = session_id.trim();
        if trimmed.is_empty() {
            return None;
        }
        let slot = {
            let reg = self.registry.lock().ok()?;
            reg.sessions.get(trimmed).cloned().or_else(|| {
                reg.sessions
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(trimmed))
                    .map(|(_, value)| Arc::clone(value))
            })?
        };

        let (turn_id, turn_events) = {
            let buffer = slot.buffer.lock().ok()?;
            let latest_turn_id = buffer.entries.iter().rev().find_map(|entry| match entry {
                BufferEntry::Event { event, .. } => event_turn_id(event).map(ToOwned::to_owned),
                BufferEntry::RawBytes { .. } => None,
            })?;
            let events: Vec<Arc<TerminalActivityEvent>> = buffer
                .entries
                .iter()
                .filter_map(|entry| match entry {
                    BufferEntry::Event { event, .. }
                        if event_turn_id(event) == Some(latest_turn_id.as_str()) =>
                    {
                        Some(Arc::clone(event))
                    }
                    _ => None,
                })
                .collect();
            (latest_turn_id, events)
        };

        let mut aggregator = DirectTurnAggregator::new(DirectTurnStart {
            channel_id: String::new(),
            session_id: trimmed.to_string(),
            runtime: RuntimeKind::Codex,
            model: None,
            turn_id: Some(turn_id.clone()),
            direct_turn_id: None,
            started_at: None,
        });
        let mut started_at: Option<DateTime<Utc>> = None;
        let mut finished_duration_ms: Option<i64> = None;

        for event in &turn_events {
            if let TerminalActivityEvent::TurnStarted { ts, .. } = event.as_ref() {
                if started_at.is_none() {
                    started_at = DateTime::parse_from_rfc3339(ts)
                        .ok()
                        .map(|dt| dt.with_timezone(&Utc));
                }
            } else if let TerminalActivityEvent::TurnFinished { duration_ms, .. } = event.as_ref() {
                if duration_ms.is_some() {
                    finished_duration_ms = *duration_ms;
                }
            }
            let _ = aggregator.apply_event(event);
        }

        let raw_steps = aggregator.snapshot().steps;
        let filtered: Vec<DirectStepSummary> = raw_steps
            .into_iter()
            .filter(|step| {
                step.conflua_summary
                    .as_ref()
                    .is_none_or(|summary| summary.tool != "message_publish")
            })
            .collect();
        let steps = compact_persisted_steps(&filtered);
        if steps.is_empty() {
            return None;
        }

        let duration_ms = finished_duration_ms.or_else(|| {
            started_at.and_then(|start| {
                let elapsed = (Utc::now() - start).num_milliseconds();
                (elapsed > 0).then_some(elapsed)
            })
        });

        Some((turn_id, steps, duration_ms))
    }

    pub fn subscriber_count(&self, session_id: &str) -> usize {
        let Some(slot) = self.get_slot(session_id, false) else {
            return 0;
        };
        slot.subscriber_count()
    }

    /// Return whether `subscribe` / `subscribe_events` currently has capacity for `session_id`
    /// without mutating hub state or evicting any session buffer.
    pub fn has_subscriber_capacity(&self, session_id: &str) -> bool {
        let Ok(reg) = self.registry.lock() else {
            return false;
        };
        if reg.closed || reg.reserved_subscriptions >= reg.max_subscriptions {
            return false;
        }
        reg.has_session_slot(session_id)
    }

    /// Atomically reserve a global subscription slot (and check session slot + closed state)
    /// before running stream preparation. Dropping the returned guard releases the slot.
    pub fn reserve_subscription(
        &self,
        session_id: &str,
    ) -> Result<SubscriptionReservation, TerminalSubscribeError> {
        let mut reg = self
            .registry
            .lock()
            .map_err(|_| TerminalSubscribeError::Unavailable)?;
        if reg.closed {
            return Err(TerminalSubscribeError::Unavailable);
        }
        if reg.reserved_subscriptions >= reg.max_subscriptions || !reg.has_session_slot(session_id)
        {
            return Err(TerminalSubscribeError::CapacityExceeded);
        }
        reg.reserved_subscriptions += 1;
        Ok(SubscriptionReservation {
            registry: Arc::clone(&self.registry),
            active: true,
        })
    }

    pub fn subscribe_with_reservation(
        &self,
        session_id: &str,
        reservation: SubscriptionReservation,
    ) -> Result<TerminalSubscription, TerminalSubscribeError> {
        let slot = {
            let mut reg = self
                .registry
                .lock()
                .map_err(|_| TerminalSubscribeError::Unavailable)?;
            if reg.closed {
                return Err(TerminalSubscribeError::Unavailable);
            }
            let (slot, _) = reg
                .get_or_create_slot(session_id)
                .ok_or(TerminalSubscribeError::CapacityExceeded)?;
            // Increment under registry lock so concurrent eviction immediately sees this subscriber.
            slot.bytes_subscribers.fetch_add(1, Ordering::AcqRel);
            slot
        };

        let (rx, initial_bytes, renderer) = {
            let Ok(mut buffer) = slot.buffer.lock() else {
                slot.bytes_subscribers.fetch_sub(1, Ordering::AcqRel);
                return Err(TerminalSubscribeError::Unavailable);
            };
            let rx = buffer.bytes_tx.subscribe();
            if !buffer.ansi_renderer_synced {
                // Bring the session's live ANSI renderer up to date with all buffered entries
                // in one pass, reusing the rendered output as `initial_bytes`.
                buffer.ansi_renderer = AnsiEventStreamRenderer::new();
                let SessionBuffer {
                    entries,
                    ansi_renderer,
                    ..
                } = &mut *buffer;
                let initial_bytes = SessionBuffer::render_deque_with(entries, ansi_renderer);
                let renderer = ansi_renderer.clone();
                buffer.ansi_renderer_synced = true;
                (rx, initial_bytes, renderer)
            } else {
                // Live renderer is already synced; clone lightweight Arc entries and render
                // the historical snapshot completely outside the session mutex.
                let snapshot: Vec<BufferEntry> = buffer.entries.iter().cloned().collect();
                drop(buffer);
                let mut renderer = AnsiEventStreamRenderer::new();
                let initial_bytes = SessionBuffer::render_entries_with(&snapshot, &mut renderer);
                (rx, initial_bytes, renderer)
            }
        };

        Ok(TerminalSubscription {
            initial_bytes,
            registry: Arc::clone(&self.registry),
            slot: Arc::downgrade(&slot),
            rx,
            renderer,
            reservation: Some(reservation),
            active: true,
        })
    }

    pub fn subscribe_events_with_reservation(
        &self,
        session_id: &str,
        reservation: SubscriptionReservation,
    ) -> Result<TerminalEventSubscription, TerminalSubscribeError> {
        let slot = {
            let mut reg = self
                .registry
                .lock()
                .map_err(|_| TerminalSubscribeError::Unavailable)?;
            if reg.closed {
                return Err(TerminalSubscribeError::Unavailable);
            }
            let (slot, _) = reg
                .get_or_create_slot(session_id)
                .ok_or(TerminalSubscribeError::CapacityExceeded)?;
            slot.event_subscribers.fetch_add(1, Ordering::AcqRel);
            slot
        };

        let (rx, snapshot): (broadcast::Receiver<SerializedEvent>, Vec<SerializedEvent>) = {
            let Ok(buffer) = slot.buffer.lock() else {
                slot.event_subscribers.fetch_sub(1, Ordering::AcqRel);
                return Err(TerminalSubscribeError::Unavailable);
            };
            let rx = buffer.event_tx.subscribe();
            let snapshot = buffer
                .entries
                .iter()
                .filter_map(|entry| match entry {
                    BufferEntry::Event {
                        event, wire_json, ..
                    } => Some((Arc::clone(event), Arc::clone(wire_json))),
                    BufferEntry::RawBytes { .. } => None,
                })
                .collect();
            (rx, snapshot)
        };

        let mut initial_events = Vec::with_capacity(snapshot.len());
        let mut initial_events_json = Vec::with_capacity(snapshot.len());
        for (ev, json_str) in snapshot {
            initial_events.push((*ev).clone());
            initial_events_json.push(json_str);
        }

        Ok(TerminalEventSubscription {
            initial_events,
            initial_events_json,
            registry: Arc::clone(&self.registry),
            slot: Arc::downgrade(&slot),
            rx,
            reservation: Some(reservation),
            active: true,
        })
    }

    pub fn subscribe(
        &self,
        session_id: &str,
    ) -> Result<TerminalSubscription, TerminalCapacityExceededError> {
        let reservation = self
            .reserve_subscription(session_id)
            .map_err(|_| TerminalCapacityExceededError)?;
        self.subscribe_with_reservation(session_id, reservation)
            .map_err(|_| TerminalCapacityExceededError)
    }

    pub fn subscribe_events(
        &self,
        session_id: &str,
    ) -> Result<TerminalEventSubscription, TerminalCapacityExceededError> {
        let reservation = self
            .reserve_subscription(session_id)
            .map_err(|_| TerminalCapacityExceededError)?;
        self.subscribe_events_with_reservation(session_id, reservation)
            .map_err(|_| TerminalCapacityExceededError)
    }

    pub fn subscribe_ansi(
        &self,
        session_id: &str,
    ) -> Result<TerminalSubscription, TerminalCapacityExceededError> {
        self.subscribe(session_id)
    }

    /// Clear buffered history and reset the stateful ANSI renderer for a session.
    pub fn clear(&self, session_id: &str) -> bool {
        let Some(slot) = self.get_slot(session_id, false) else {
            return false;
        };
        let stopped = {
            let Ok(mut buffer) = slot.buffer.lock() else {
                return false;
            };
            let stopped = buffer.stop_active_progress(session_id);
            buffer.clear();
            stopped
        };
        if let Some(progress) = stopped {
            let _ = self.progress_tx.send(progress);
        }
        true
    }

    /// Remove a session buffer completely, resetting its ANSI renderer state and closing subscribers.
    pub fn remove(&self, session_id: &str) -> bool {
        let removed_slot = {
            let Ok(mut reg) = self.registry.lock() else {
                return false;
            };
            let removed_slot = reg.sessions.remove(session_id);
            if let Some(pos) = reg.order.iter().position(|id| id == session_id) {
                reg.order.remove(pos);
            }
            removed_slot
        };
        let Some(slot) = removed_slot else {
            return false;
        };
        let stopped = slot
            .buffer
            .lock()
            .ok()
            .and_then(|mut buffer| buffer.stop_active_progress(session_id));
        if let Some(progress) = stopped {
            let _ = self.progress_tx.send(progress);
        }
        true
    }

    pub fn close_all(&self) {
        let drained = {
            let Ok(mut reg) = self.registry.lock() else {
                return;
            };
            reg.closed = true;
            let drained: Vec<(String, Arc<SessionSlot>)> = reg.sessions.drain().collect();
            reg.order.clear();
            drained
        };
        for (sid, slot) in drained {
            let stopped = slot
                .buffer
                .lock()
                .ok()
                .and_then(|mut buffer| buffer.stop_active_progress(&sid));
            if let Some(progress) = stopped {
                let _ = self.progress_tx.send(progress);
            }
        }
    }
}

fn event_turn_id(event: &TerminalActivityEvent) -> Option<&str> {
    let raw = match event {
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
    };
    raw.filter(|id| !id.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::{render_events_to_ansi, TerminalTurnStatus};

    fn drain_available(sub: &mut TerminalSubscription) -> Vec<u8> {
        let mut out = Vec::new();
        while let Ok(chunk) = sub.rx.try_recv() {
            out.extend_from_slice(&chunk);
        }
        out
    }

    #[test]
    fn append_event_preserves_ansi_renderer_state_across_chunks() {
        let hub = TerminalHub::default();
        let mut live_sub = hub.subscribe("s1").unwrap();
        assert!(live_sub.initial_bytes.is_empty());

        let events = vec![
            TerminalActivityEvent::TurnStarted {
                seq: 0,
                ts: String::new(),
                turn_id: "t1".into(),
                prompt: Some("check build".into()),
                has_images: None,
            },
            TerminalActivityEvent::ReasoningDelta {
                seq: 0,
                ts: String::new(),
                turn_id: "t1".into(),
                item_id: "r1".into(),
                delta: "part 1 ".into(),
            },
            TerminalActivityEvent::ReasoningDelta {
                seq: 0,
                ts: String::new(),
                turn_id: "t1".into(),
                item_id: "r1".into(),
                delta: "part 2".into(),
            },
            TerminalActivityEvent::AssistantDelta {
                seq: 0,
                ts: String::new(),
                turn_id: "t1".into(),
                item_id: "m1".into(),
                delta: "hello ".into(),
            },
            TerminalActivityEvent::AssistantDelta {
                seq: 0,
                ts: String::new(),
                turn_id: "t1".into(),
                item_id: "m1".into(),
                delta: "world".into(),
            },
            TerminalActivityEvent::TurnFinished {
                seq: 0,
                ts: String::new(),
                turn_id: "t1".into(),
                status: TerminalTurnStatus::Completed,
                error: None,
                duration_ms: Some(42),
            },
        ];

        let mut stamped = Vec::with_capacity(events.len());
        for ev in events {
            stamped.push(hub.append_event("s1", ev).unwrap());
        }

        let expected = render_events_to_ansi(&stamped);
        let live_bytes = drain_available(&mut live_sub);
        assert_eq!(live_bytes, expected);

        // Consecutive reasoning/assistant chunks stay inline, while transitions insert CRLF.
        let rendered_str = String::from_utf8_lossy(&live_bytes);
        assert!(rendered_str.contains("part 1 \x1b[0m\x1b[90;3mpart 2\x1b[0m\r\nhello world\r\n"));
        assert!(rendered_str.contains("completed (42 ms)"));

        // A late subscriber receives the exact same accumulated snapshot.
        let late_sub = hub.subscribe_ansi("s1").unwrap();
        assert_eq!(late_sub.initial_bytes, expected);
    }

    #[test]
    fn append_event_closes_empty_completed_markers_with_newline() {
        let hub = TerminalHub::default();
        let mut sub = hub.subscribe("s2").unwrap();

        let events = vec![
            TerminalActivityEvent::ReasoningDelta {
                seq: 0,
                ts: String::new(),
                turn_id: "t1".into(),
                item_id: "r1".into(),
                delta: "thinking".into(),
            },
            TerminalActivityEvent::ReasoningCompleted {
                seq: 0,
                ts: String::new(),
                turn_id: "t1".into(),
                item_id: "r1".into(),
                text: None,
            },
            TerminalActivityEvent::AssistantDelta {
                seq: 0,
                ts: String::new(),
                turn_id: "t1".into(),
                item_id: "m1".into(),
                delta: "answer".into(),
            },
            TerminalActivityEvent::AssistantCompleted {
                seq: 0,
                ts: String::new(),
                turn_id: "t1".into(),
                item_id: "m1".into(),
                text: None,
            },
        ];

        let mut stamped = Vec::new();
        for ev in events {
            stamped.push(hub.append_event("s2", ev).unwrap());
        }

        let live_bytes = drain_available(&mut sub);
        assert_eq!(live_bytes, render_events_to_ansi(&stamped));
        assert!(live_bytes.ends_with(b"answer\r\n"));
    }

    #[test]
    fn seed_events_if_empty_then_live_append_matches_single_batch_rendering() {
        let history = vec![
            TerminalActivityEvent::TurnStarted {
                seq: 0,
                ts: String::new(),
                turn_id: "t1".into(),
                prompt: Some("resume work".into()),
                has_images: None,
            },
            TerminalActivityEvent::ReasoningDelta {
                seq: 0,
                ts: String::new(),
                turn_id: "t1".into(),
                item_id: "r1".into(),
                delta: "hist-1 ".into(),
            },
        ];
        let live = vec![
            TerminalActivityEvent::ReasoningDelta {
                seq: 0,
                ts: String::new(),
                turn_id: "t1".into(),
                item_id: "r1".into(),
                delta: "live-2".into(),
            },
            TerminalActivityEvent::AssistantDelta {
                seq: 0,
                ts: String::new(),
                turn_id: "t1".into(),
                item_id: "m1".into(),
                delta: "reply-1 ".into(),
            },
            TerminalActivityEvent::AssistantDelta {
                seq: 0,
                ts: String::new(),
                turn_id: "t1".into(),
                item_id: "m1".into(),
                delta: "reply-2".into(),
            },
            TerminalActivityEvent::TurnFinished {
                seq: 0,
                ts: String::new(),
                turn_id: "t1".into(),
                status: TerminalTurnStatus::Completed,
                error: None,
                duration_ms: None,
            },
        ];

        let mut all = history.clone();
        all.extend(live.clone());
        let expected = render_events_to_ansi(&all);

        // Case 1: seed BEFORE subscriber attaches, then append live events across calls.
        let hub1 = TerminalHub::default();
        assert!(hub1.seed_events_if_empty("seeded-before", history.clone()));
        let mut sub1 = hub1.subscribe("seeded-before").unwrap();
        hub1.append_event("seeded-before", live[0].clone());
        hub1.append_events("seeded-before", live[1..].to_vec());
        let mut combined1 = sub1.initial_bytes.clone();
        combined1.extend_from_slice(&drain_available(&mut sub1));
        assert_eq!(combined1, expected);
        assert_eq!(
            hub1.subscribe("seeded-before").unwrap().initial_bytes,
            expected
        );

        // Case 2: subscriber attaches BEFORE seed, then seed + live events stream through.
        let hub2 = TerminalHub::default();
        let mut sub2 = hub2.subscribe("seeded-after").unwrap();
        assert!(hub2.seed_events_if_empty("seeded-after", history));
        for ev in live {
            hub2.append_event("seeded-after", ev);
        }
        let combined2 = drain_available(&mut sub2);
        assert_eq!(combined2, expected);
        assert_eq!(
            hub2.subscribe("seeded-after").unwrap().initial_bytes,
            expected
        );
    }

    #[test]
    fn clear_and_remove_reset_ansi_renderer_state() {
        let hub = TerminalHub::default();
        let mut sub = hub.subscribe("s-clear").unwrap();

        // Leave the ANSI renderer with an open unterminated assistant line.
        hub.append_event(
            "s-clear",
            TerminalActivityEvent::AssistantDelta {
                seq: 0,
                ts: String::new(),
                turn_id: "t1".into(),
                item_id: "m1".into(),
                delta: "partial".into(),
            },
        );
        assert_eq!(drain_available(&mut sub), b"partial");

        assert!(hub.clear("s-clear"));
        assert!(!hub.has_buffer("s-clear"));

        let fresh_start = TerminalActivityEvent::TurnStarted {
            seq: 0,
            ts: String::new(),
            turn_id: "t2".into(),
            prompt: Some("fresh".into()),
            has_images: None,
        };
        hub.append_event("s-clear", fresh_start.clone());
        let after_clear = drain_available(&mut sub);
        // Must NOT begin with a stray CRLF leaked from the pre-clear open delta line.
        assert_eq!(
            after_clear,
            render_events_to_ansi(std::slice::from_ref(&fresh_start))
        );
        assert!(!after_clear.starts_with(b"\r\n"));

        // Removing the session also resets state cleanly for subsequent sessions with the same id.
        hub.append_event(
            "s-clear",
            TerminalActivityEvent::AssistantDelta {
                seq: 0,
                ts: String::new(),
                turn_id: "t2".into(),
                item_id: "m2".into(),
                delta: "open-again".into(),
            },
        );
        assert!(hub.remove("s-clear"));
        assert!(!hub.has_buffer("s-clear"));

        let mut fresh_sub = hub.subscribe("s-clear").unwrap();
        assert!(fresh_sub.initial_bytes.is_empty());
        hub.append_event("s-clear", fresh_start.clone());
        assert_eq!(
            drain_available(&mut fresh_sub),
            render_events_to_ansi(&[fresh_start])
        );
    }

    #[test]
    fn has_subscriber_capacity_matches_eviction_and_full_hub_rules() {
        let hub = TerminalHub::new(1024, 2, 8);
        assert!(hub.has_subscriber_capacity("s1"));

        // Idle (unsubscribed) buffers remain evictable so capacity stays true.
        hub.append("s1", b"one");
        hub.append("s2", b"two");
        assert!(hub.has_subscriber_capacity("s3"));

        // Once all slots hold active subscribers, new sessions have no capacity,
        // while already-buffered sessions still allow additional subscribers.
        let sub1 = hub.subscribe("s1").unwrap();
        let _sub2 = hub.subscribe_events("s2").unwrap();
        assert!(hub.has_subscriber_capacity("s1"));
        assert!(hub.has_subscriber_capacity("s2"));
        assert!(!hub.has_subscriber_capacity("s3"));
        assert!(hub.subscribe("s3").is_err());

        // Dropping a subscriber makes its slot evictable again.
        drop(sub1);
        assert!(hub.has_subscriber_capacity("s3"));
    }

    #[test]
    fn global_max_subscriptions_atomic_reservation_and_close_gate() {
        let hub = TerminalHub::with_limits(1024, 64, 8, 2);

        // Same session still obeys global max_subscriptions = 2.
        let r1 = hub.reserve_subscription("same").unwrap();
        assert_eq!(hub.active_reservations(), 1);
        let r2 = hub.reserve_subscription("same").unwrap();
        assert_eq!(hub.active_reservations(), 2);
        assert!(!hub.has_subscriber_capacity("same"));
        assert_eq!(
            hub.reserve_subscription("same").err(),
            Some(TerminalSubscribeError::CapacityExceeded)
        );
        assert_eq!(
            hub.reserve_subscription("other").err(),
            Some(TerminalSubscribeError::CapacityExceeded)
        );

        // Dropping an unused reservation releases the slot cleanly.
        drop(r2);
        assert_eq!(hub.active_reservations(), 1);
        let r2_again = hub.reserve_subscription("same").unwrap();
        let sub1 = hub.subscribe_events_with_reservation("same", r1).unwrap();
        let sub2 = hub.subscribe_with_reservation("same", r2_again).unwrap();
        assert_eq!(hub.active_reservations(), 2);

        // Dropping subscriptions decrements reservations.
        drop(sub1);
        assert_eq!(hub.active_reservations(), 1);

        // close_all closes the hub and rejects any subsequent reservations or subscriptions.
        let r3 = hub.reserve_subscription("same").unwrap();
        hub.close_all();
        assert!(hub.is_closed());
        assert!(!hub.has_subscriber_capacity("same"));
        assert_eq!(
            hub.reserve_subscription("same").err(),
            Some(TerminalSubscribeError::Unavailable)
        );
        assert_eq!(
            hub.subscribe_events_with_reservation("same", r3).err(),
            Some(TerminalSubscribeError::Unavailable)
        );
        drop(sub2);
        assert_eq!(hub.active_reservations(), 0);
    }

    #[tokio::test]
    async fn deferred_ansi_rendering_and_preserialized_event_json_stay_consistent() {
        let hub = TerminalHub::default();

        // Append events while NO ANSI subscriber is attached (bytes_subscribers == 0).
        let e1 = hub
            .append_event(
                "lazy-ansi",
                TerminalActivityEvent::ReasoningDelta {
                    seq: 0,
                    ts: String::new(),
                    turn_id: "t1".into(),
                    item_id: "r1".into(),
                    delta: "alpha ".into(),
                },
            )
            .unwrap();
        let e2 = hub
            .append_event(
                "lazy-ansi",
                TerminalActivityEvent::ReasoningDelta {
                    seq: 0,
                    ts: String::new(),
                    turn_id: "t1".into(),
                    item_id: "r1".into(),
                    delta: "beta".into(),
                },
            )
            .unwrap();

        // Structured event subscription exposes matching pre-serialized wire JSON.
        let mut ev_sub = hub.subscribe_events("lazy-ansi").unwrap();
        assert_eq!(ev_sub.initial_events_json().len(), 2);
        assert_eq!(
            ev_sub.initial_events_json()[0].as_ref(),
            serde_json::to_string(&e1).unwrap()
        );
        assert_eq!(
            ev_sub.initial_events_json()[1].as_ref(),
            serde_json::to_string(&e2).unwrap()
        );

        // Now attach an ANSI subscriber late and verify it syncs state for subsequent live deltas.
        let mut ansi_sub = hub.subscribe("lazy-ansi").unwrap();
        let e3 = hub
            .append_event(
                "lazy-ansi",
                TerminalActivityEvent::AssistantDelta {
                    seq: 0,
                    ts: String::new(),
                    turn_id: "t1".into(),
                    item_id: "m1".into(),
                    delta: "reply".into(),
                },
            )
            .unwrap();

        let (live_ev, live_json) = ev_sub.recv_serialized().await.unwrap();
        assert_eq!(*live_ev, e3);
        assert_eq!(live_json.as_ref(), serde_json::to_string(&e3).unwrap());

        let mut combined_ansi = ansi_sub.initial_bytes.clone();
        combined_ansi.extend_from_slice(&drain_available(&mut ansi_sub));
        assert_eq!(combined_ansi, render_events_to_ansi(&[e1, e2, e3]));
    }

    #[test]
    fn snapshot_latest_turn_steps_extracts_active_turn_and_filters_message_publish() {
        use crate::terminal::{TerminalStepKind, TerminalStepStatus};
        use conflua_domain::models::{ConfluaMcpCategory, ConfluaMcpSummary, DirectStepKind};
        use std::collections::BTreeMap;

        let hub = TerminalHub::default();
        let started_ts = (Utc::now() - chrono::Duration::milliseconds(180)).to_rfc3339();
        hub.append_event(
            "Sess-Mixed-Case",
            TerminalActivityEvent::TurnStarted {
                seq: 0,
                ts: started_ts,
                turn_id: "turn-snap-1".into(),
                prompt: Some("inspect repo".into()),
                has_images: None,
            },
        );
        hub.append_event(
            "Sess-Mixed-Case",
            TerminalActivityEvent::StepFinished {
                seq: 0,
                ts: String::new(),
                turn_id: "turn-snap-1".into(),
                item_id: "cmd-1".into(),
                kind: TerminalStepKind::Command,
                status: TerminalStepStatus::Completed,
                title: Some("cargo check".into()),
                exit_code: Some(0),
                duration_ms: Some(95),
                output: Some("ok".into()),
                truncated: Some(false),
                error: None,
                files: None,
                conflua_summary: None,
            },
        );
        hub.append_event(
            "Sess-Mixed-Case",
            TerminalActivityEvent::StepStarted {
                seq: 0,
                ts: String::new(),
                turn_id: "turn-snap-1".into(),
                item_id: "mcp-pub".into(),
                kind: TerminalStepKind::Mcp,
                title: "conflua.message_publish".into(),
                server: Some("conflua".into()),
                tool: Some("message_publish".into()),
                input: None,
                conflua_summary: Some(ConfluaMcpSummary {
                    tool: "message_publish".into(),
                    category: ConfluaMcpCategory::Message,
                    action_key: "message_publish".into(),
                    fields: BTreeMap::new(),
                }),
            },
        );

        let (turn_id, steps, duration_ms) = hub
            .snapshot_latest_turn_steps("sess-mixed-case")
            .expect("expected active turn snapshot");
        assert_eq!(turn_id, "turn-snap-1");
        assert!(duration_ms.unwrap() > 0);
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].item_id, "cmd-1");
        assert_eq!(steps[0].kind, DirectStepKind::Command);
    }

    #[test]
    fn member_activity_progress_tracks_dedup_steps_and_turn_lifecycle() {
        use crate::terminal::{TerminalStepKind, TerminalStepStatus};
        use conflua_domain::models::{
            ConfluaMcpCategory, ConfluaMcpSummary, TerminalPlanEntry, TerminalPlanStatus,
        };
        use std::collections::BTreeMap;

        let hub = TerminalHub::default();
        let mut rx = hub.subscribe_progress();
        let started_ts = "2027-01-02T14:24:41.000Z".to_string();

        // 1. TurnStarted opens running progress at step_count = 0.
        hub.append_event(
            "Sess-Progress-1",
            TerminalActivityEvent::TurnStarted {
                seq: 0,
                ts: started_ts.clone(),
                turn_id: "acp-turn-1".into(),
                prompt: Some("check workspace".into()),
                has_images: None,
            },
        );
        let p0 = rx.try_recv().expect("TurnStarted emits progress");
        assert_eq!(
            p0,
            MemberActivityProgress {
                session_id: "Sess-Progress-1".into(),
                turn_id: "acp-turn-1".into(),
                step_count: 0,
                started_at: Some(started_ts.clone()),
                is_running: true,
            }
        );

        // 2. Repeated ReasoningDelta with the same item_id increments once and does not re-broadcast.
        hub.append_event(
            "Sess-Progress-1",
            TerminalActivityEvent::ReasoningDelta {
                seq: 0,
                ts: String::new(),
                turn_id: "acp-turn-1".into(),
                item_id: "reason-1".into(),
                delta: "thinking part 1 ".into(),
            },
        );
        let p1 = rx.try_recv().expect("first ReasoningDelta emits progress");
        assert_eq!(p1.step_count, 1);
        assert!(p1.is_running);

        hub.append_event(
            "Sess-Progress-1",
            TerminalActivityEvent::ReasoningDelta {
                seq: 0,
                ts: String::new(),
                turn_id: "acp-turn-1".into(),
                item_id: "reason-1".into(),
                delta: "thinking part 2".into(),
            },
        );
        hub.append_event(
            "Sess-Progress-1",
            TerminalActivityEvent::ReasoningCompleted {
                seq: 0,
                ts: String::new(),
                turn_id: "acp-turn-1".into(),
                item_id: "reason-1".into(),
                text: Some("thinking part 1 thinking part 2".into()),
            },
        );
        assert!(rx.try_recv().is_err());

        // 3. Regular StepStarted increments once; matching StepFinished and message_publish do not.
        hub.append_event(
            "Sess-Progress-1",
            TerminalActivityEvent::StepStarted {
                seq: 0,
                ts: String::new(),
                turn_id: "acp-turn-1".into(),
                item_id: "cmd-1".into(),
                kind: TerminalStepKind::Command,
                title: "cargo test".into(),
                server: None,
                tool: None,
                input: None,
                conflua_summary: None,
            },
        );
        let p2 = rx.try_recv().expect("StepStarted emits progress");
        assert_eq!(p2.step_count, 2);

        hub.append_event(
            "Sess-Progress-1",
            TerminalActivityEvent::StepFinished {
                seq: 0,
                ts: String::new(),
                turn_id: "acp-turn-1".into(),
                item_id: "cmd-1".into(),
                kind: TerminalStepKind::Command,
                status: TerminalStepStatus::Completed,
                title: Some("cargo test".into()),
                exit_code: Some(0),
                duration_ms: Some(120),
                output: Some("ok".into()),
                truncated: Some(false),
                error: None,
                files: None,
                conflua_summary: None,
            },
        );
        hub.append_event(
            "Sess-Progress-1",
            TerminalActivityEvent::StepStarted {
                seq: 0,
                ts: String::new(),
                turn_id: "acp-turn-1".into(),
                item_id: "mcp-pub-1".into(),
                kind: TerminalStepKind::Mcp,
                title: "conflua.message_publish".into(),
                server: Some("conflua".into()),
                tool: Some("message_publish".into()),
                input: None,
                conflua_summary: Some(ConfluaMcpSummary {
                    tool: "message_publish".into(),
                    category: ConfluaMcpCategory::Message,
                    action_key: "message_publish".into(),
                    fields: BTreeMap::new(),
                }),
            },
        );
        hub.append_event(
            "Sess-Progress-1",
            TerminalActivityEvent::AssistantDelta {
                seq: 0,
                ts: String::new(),
                turn_id: "acp-turn-1".into(),
                item_id: "msg-1".into(),
                delta: "draft answer".into(),
            },
        );
        assert!(rx.try_recv().is_err());

        // 4. PlanUpdated counts as 1 step total even across multiple updates.
        hub.append_event(
            "Sess-Progress-1",
            TerminalActivityEvent::PlanUpdated {
                seq: 0,
                ts: String::new(),
                turn_id: "acp-turn-1".into(),
                entries: vec![TerminalPlanEntry {
                    text: "verify tests".into(),
                    status: TerminalPlanStatus::InProgress,
                }],
            },
        );
        let p3 = rx.try_recv().expect("first PlanUpdated emits progress");
        assert_eq!(p3.step_count, 3);
        hub.append_event(
            "Sess-Progress-1",
            TerminalActivityEvent::PlanUpdated {
                seq: 0,
                ts: String::new(),
                turn_id: "acp-turn-1".into(),
                entries: vec![TerminalPlanEntry {
                    text: "verify tests".into(),
                    status: TerminalPlanStatus::Completed,
                }],
            },
        );
        // Retryable errors keep the turn running without extra broadcasts.
        hub.append_event(
            "Sess-Progress-1",
            TerminalActivityEvent::Error {
                seq: 0,
                ts: String::new(),
                message: "transient network glitch".into(),
                turn_id: Some("acp-turn-1".into()),
                will_retry: Some(true),
            },
        );
        assert!(rx.try_recv().is_err());

        // 5. Case-insensitive snapshot returns current active progress while running.
        let snap = hub
            .snapshot_active_turn_progress("sess-progress-1")
            .expect("active progress snapshot");
        assert_eq!(snap, p3);

        // 6. TurnFinished transitions is_running to false and hides active snapshot.
        hub.append_event(
            "Sess-Progress-1",
            TerminalActivityEvent::TurnFinished {
                seq: 0,
                ts: String::new(),
                turn_id: "acp-turn-1".into(),
                status: TerminalTurnStatus::Completed,
                error: None,
                duration_ms: Some(320),
            },
        );
        let p4 = rx.try_recv().expect("TurnFinished emits stopped progress");
        assert_eq!(p4.turn_id, "acp-turn-1");
        assert_eq!(p4.step_count, 3);
        assert!(!p4.is_running);
        assert!(hub
            .snapshot_active_turn_progress("sess-progress-1")
            .is_none());

        // 7. Non-retryable Error closes an active turn cleanly.
        hub.append_event(
            "Sess-Progress-1",
            TerminalActivityEvent::TurnStarted {
                seq: 0,
                ts: started_ts.clone(),
                turn_id: "acp-turn-err".into(),
                prompt: None,
                has_images: None,
            },
        );
        let p_err_start = rx
            .try_recv()
            .expect("error turn TurnStarted emits progress");
        assert!(p_err_start.is_running);
        hub.append_event(
            "Sess-Progress-1",
            TerminalActivityEvent::Error {
                seq: 0,
                ts: String::new(),
                message: "upstream disconnected".into(),
                turn_id: Some("acp-turn-err".into()),
                will_retry: Some(false),
            },
        );
        let p_err_end = rx
            .try_recv()
            .expect("non-retryable Error emits stopped progress");
        assert_eq!(p_err_end.turn_id, "acp-turn-err");
        assert!(!p_err_end.is_running);
        assert!(hub
            .snapshot_active_turn_progress("sess-progress-1")
            .is_none());

        // 8. Clearing an active turn emits is_running = false cleanly.
        hub.append_event(
            "Sess-Progress-1",
            TerminalActivityEvent::TurnStarted {
                seq: 0,
                ts: started_ts,
                turn_id: "acp-turn-2".into(),
                prompt: None,
                has_images: None,
            },
        );
        let p5 = rx.try_recv().expect("second TurnStarted emits progress");
        assert_eq!(p5.turn_id, "acp-turn-2");
        assert!(p5.is_running);
        assert!(hub.clear("Sess-Progress-1"));
        let p6 = rx.try_recv().expect("clear emits stopped progress");
        assert_eq!(p6.turn_id, "acp-turn-2");
        assert!(!p6.is_running);
        assert!(hub
            .snapshot_active_turn_progress("sess-progress-1")
            .is_none());
    }
}
