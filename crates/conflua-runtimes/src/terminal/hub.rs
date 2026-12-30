use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use chrono::{SecondsFormat, Utc};
use thiserror::Error;
use tokio::sync::broadcast;

use super::ansi::{sanitize_event, AnsiEventStreamRenderer};
use super::types::TerminalActivityEvent;

pub const MAX_SESSION_BYTES: usize = 512 * 1024;
pub const MAX_SESSIONS: usize = 64;
pub const SUBSCRIBER_QUEUE_SIZE: usize = 256;
pub const DEFAULT_MAX_SUBSCRIPTIONS: usize = 16;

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
        event: Box<TerminalActivityEvent>,
    },
    RawBytes {
        bytes: Vec<u8>,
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

struct SessionBuffer {
    entries: VecDeque<BufferEntry>,
    byte_count: usize,
    next_seq: u64,
    has_live_data: bool,
    ansi_renderer: AnsiEventStreamRenderer,
    bytes_subscribers: usize,
    event_subscribers: usize,
    bytes_tx: broadcast::Sender<Vec<u8>>,
    event_tx: broadcast::Sender<TerminalActivityEvent>,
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
            bytes_subscribers: 0,
            event_subscribers: 0,
            bytes_tx,
            event_tx,
        }
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.byte_count = 0;
        self.has_live_data = false;
        self.ansi_renderer = AnsiEventStreamRenderer::new();
    }

    fn has_subscribers(&self) -> bool {
        self.bytes_subscribers > 0 || self.event_subscribers > 0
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

    fn stamp_event(&mut self, event: TerminalActivityEvent) -> (TerminalActivityEvent, usize) {
        let mut sanitized = sanitize_event(event);
        let seq = self.next_seq;
        self.next_seq += 1;
        sanitized.set_stamp(seq, utc_now_iso);
        let byte_size = sanitized.to_wire_bytes().len();
        (sanitized, byte_size)
    }
}

struct HubInner {
    max_session_bytes: usize,
    max_sessions: usize,
    subscriber_queue_size: usize,
    max_subscriptions: usize,
    reserved_subscriptions: usize,
    closed: bool,
    buffers: HashMap<String, SessionBuffer>,
    /// LRU order: front = least recently used, back = most recently used.
    order: VecDeque<String>,
}

impl HubInner {
    fn has_session_slot(&self, session_id: &str) -> bool {
        if self.buffers.contains_key(session_id) || self.buffers.len() < self.max_sessions {
            return true;
        }
        self.buffers.values().any(|buf| !buf.has_subscribers())
    }

    fn touch(&mut self, session_id: &str) {
        if let Some(pos) = self.order.iter().position(|id| id == session_id) {
            self.order.remove(pos);
        }
        self.order.push_back(session_id.to_string());
    }

    fn get_or_create(&mut self, session_id: &str) -> Option<&mut SessionBuffer> {
        if self.buffers.contains_key(session_id) {
            self.touch(session_id);
            return self.buffers.get_mut(session_id);
        }
        if self.buffers.len() >= self.max_sessions {
            let evict_key = self
                .order
                .iter()
                .find(|key| {
                    self.buffers
                        .get(key.as_str())
                        .is_some_and(|buf| !buf.has_subscribers())
                })
                .cloned()?;
            self.buffers.remove(&evict_key);
            if let Some(pos) = self.order.iter().position(|id| id == &evict_key) {
                self.order.remove(pos);
            }
        }
        self.buffers.insert(
            session_id.to_string(),
            SessionBuffer::new(self.subscriber_queue_size),
        );
        self.order.push_back(session_id.to_string());
        self.buffers.get_mut(session_id)
    }
}

/// RAII reservation occupying one slot of `TerminalHub`'s global `max_subscriptions` budget.
///
/// Acquired before invoking `prepare_terminal` so concurrent connections cannot exceed the
/// global subscription cap or race during preparation; automatically released on drop.
pub struct SubscriptionReservation {
    inner: Arc<Mutex<HubInner>>,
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
        if let Ok(mut inner) = self.inner.lock() {
            inner.reserved_subscriptions = inner.reserved_subscriptions.saturating_sub(1);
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
    session_id: String,
    inner: Arc<Mutex<HubInner>>,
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
        if let Ok(mut inner) = self.inner.lock() {
            inner.reserved_subscriptions = inner.reserved_subscriptions.saturating_sub(1);
            if let Some(buf) = inner.buffers.get_mut(&self.session_id) {
                buf.bytes_subscribers = buf.bytes_subscribers.saturating_sub(1);
            }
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
    session_id: String,
    inner: Arc<Mutex<HubInner>>,
    rx: broadcast::Receiver<TerminalActivityEvent>,
    reservation: Option<SubscriptionReservation>,
    active: bool,
}

impl TerminalEventSubscription {
    pub async fn recv(&mut self) -> Option<TerminalActivityEvent> {
        loop {
            match self.rx.recv().await {
                Ok(event) => return Some(event),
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
        if let Ok(mut inner) = self.inner.lock() {
            inner.reserved_subscriptions = inner.reserved_subscriptions.saturating_sub(1);
            if let Some(buf) = inner.buffers.get_mut(&self.session_id) {
                buf.event_subscribers = buf.event_subscribers.saturating_sub(1);
            }
        }
    }
}

impl Drop for TerminalEventSubscription {
    fn drop(&mut self) {
        self.unsubscribe();
    }
}

/// Thread-safe in-memory ring-buffered terminal hub with broadcast live streaming.
#[derive(Clone)]
pub struct TerminalHub {
    inner: Arc<Mutex<HubInner>>,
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
        Self {
            inner: Arc::new(Mutex::new(HubInner {
                max_session_bytes: max_session_bytes.max(1),
                max_sessions: max_sessions.max(1),
                subscriber_queue_size: subscriber_queue_size.max(1),
                max_subscriptions: max_subscriptions.max(1),
                reserved_subscriptions: 0,
                closed: false,
                buffers: HashMap::new(),
                order: VecDeque::new(),
            })),
        }
    }

    pub fn with_max_subscriptions(self, max_subscriptions: usize) -> Self {
        if let Ok(mut inner) = self.inner.lock() {
            inner.max_subscriptions = max_subscriptions.max(1);
        }
        self
    }

    pub fn active_reservations(&self) -> usize {
        self.inner
            .lock()
            .map(|inner| inner.reserved_subscriptions)
            .unwrap_or(0)
    }

    pub fn is_closed(&self) -> bool {
        self.inner.lock().map(|inner| inner.closed).unwrap_or(true)
    }

    pub fn append_event(
        &self,
        session_id: &str,
        event: TerminalActivityEvent,
    ) -> Option<TerminalActivityEvent> {
        let mut inner = self.inner.lock().ok()?;
        let max_bytes = inner.max_session_bytes;
        let buffer = inner.get_or_create(session_id)?;
        let (stamped, byte_size) = buffer.stamp_event(event);
        buffer.append_entry(
            BufferEntry::Event {
                byte_size,
                event: Box::new(stamped.clone()),
            },
            max_bytes,
        );
        buffer.has_live_data = true;
        let rendered = buffer.ansi_renderer.render_event(&stamped);
        if buffer.event_subscribers > 0 {
            let _ = buffer.event_tx.send(stamped.clone());
        }
        if buffer.bytes_subscribers > 0 && !rendered.is_empty() {
            let _ = buffer.bytes_tx.send(rendered);
        }
        Some(stamped)
    }

    pub fn append_events(
        &self,
        session_id: &str,
        events: Vec<TerminalActivityEvent>,
    ) -> Vec<TerminalActivityEvent> {
        if events.is_empty() {
            return Vec::new();
        }
        let Ok(mut inner) = self.inner.lock() else {
            return Vec::new();
        };
        let max_bytes = inner.max_session_bytes;
        let Some(buffer) = inner.get_or_create(session_id) else {
            return Vec::new();
        };
        let mut stamped_events = Vec::with_capacity(events.len());
        for event in events {
            let (stamped, byte_size) = buffer.stamp_event(event);
            buffer.append_entry(
                BufferEntry::Event {
                    byte_size,
                    event: Box::new(stamped.clone()),
                },
                max_bytes,
            );
            stamped_events.push(stamped);
        }
        buffer.has_live_data = true;
        for stamped in &stamped_events {
            let rendered = buffer.ansi_renderer.render_event(stamped);
            if buffer.event_subscribers > 0 {
                let _ = buffer.event_tx.send(stamped.clone());
            }
            if buffer.bytes_subscribers > 0 && !rendered.is_empty() {
                let _ = buffer.bytes_tx.send(rendered);
            }
        }
        stamped_events
    }

    pub fn seed_events_if_empty(
        &self,
        session_id: &str,
        events: Vec<TerminalActivityEvent>,
    ) -> bool {
        if events.is_empty() {
            return false;
        }
        let Ok(mut inner) = self.inner.lock() else {
            return false;
        };
        let max_bytes = inner.max_session_bytes;
        let Some(buffer) = inner.get_or_create(session_id) else {
            return false;
        };
        if !buffer.entries.is_empty() || buffer.has_live_data {
            return false;
        }
        for event in events {
            let (stamped, byte_size) = buffer.stamp_event(event);
            buffer.append_entry(
                BufferEntry::Event {
                    byte_size,
                    event: Box::new(stamped),
                },
                max_bytes,
            );
        }
        if buffer.entries.is_empty() {
            return false;
        }
        buffer.ansi_renderer = AnsiEventStreamRenderer::new();
        let SessionBuffer {
            entries,
            ansi_renderer,
            event_subscribers,
            bytes_subscribers,
            event_tx,
            bytes_tx,
            ..
        } = buffer;
        for entry in entries.iter() {
            if let BufferEntry::Event { event, .. } = entry {
                let rendered = ansi_renderer.render_event(event);
                if *event_subscribers > 0 {
                    let _ = event_tx.send(event.as_ref().clone());
                }
                if *bytes_subscribers > 0 && !rendered.is_empty() {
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
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };
        let max_bytes = inner.max_session_bytes;
        let slice = if data.len() > max_bytes {
            &data[data.len() - max_bytes..]
        } else {
            data
        };
        let Some(buffer) = inner.get_or_create(session_id) else {
            return;
        };
        let owned = slice.to_vec();
        buffer.append_entry(
            BufferEntry::RawBytes {
                bytes: owned.clone(),
            },
            max_bytes,
        );
        buffer.has_live_data = true;
        if buffer.bytes_subscribers > 0 {
            let _ = buffer.bytes_tx.send(owned);
        }
    }

    pub fn seed_if_empty(&self, session_id: &str, data: &[u8]) -> bool {
        if data.is_empty() {
            return false;
        }
        let Ok(mut inner) = self.inner.lock() else {
            return false;
        };
        let max_bytes = inner.max_session_bytes;
        let slice = if data.len() > max_bytes {
            &data[data.len() - max_bytes..]
        } else {
            data
        };
        let Some(buffer) = inner.get_or_create(session_id) else {
            return false;
        };
        if !buffer.entries.is_empty() || buffer.has_live_data {
            return false;
        }
        let owned = slice.to_vec();
        buffer.append_entry(
            BufferEntry::RawBytes {
                bytes: owned.clone(),
            },
            max_bytes,
        );
        if buffer.bytes_subscribers > 0 {
            let _ = buffer.bytes_tx.send(owned);
        }
        true
    }

    pub fn has_buffer(&self, session_id: &str) -> bool {
        let Ok(mut inner) = self.inner.lock() else {
            return false;
        };
        if !inner.buffers.contains_key(session_id) {
            return false;
        }
        inner.touch(session_id);
        inner
            .buffers
            .get(session_id)
            .is_some_and(|b| !b.entries.is_empty())
    }

    pub fn buffer_byte_count(&self, session_id: &str) -> usize {
        self.inner
            .lock()
            .ok()
            .and_then(|inner| inner.buffers.get(session_id).map(|b| b.byte_count))
            .unwrap_or(0)
    }

    pub fn subscriber_count(&self, session_id: &str) -> usize {
        self.inner
            .lock()
            .ok()
            .and_then(|inner| {
                inner
                    .buffers
                    .get(session_id)
                    .map(|b| b.bytes_subscribers + b.event_subscribers)
            })
            .unwrap_or(0)
    }

    /// Return whether `subscribe` / `subscribe_events` currently has capacity for `session_id`
    /// without mutating hub state or evicting any session buffer.
    pub fn has_subscriber_capacity(&self, session_id: &str) -> bool {
        let Ok(inner) = self.inner.lock() else {
            return false;
        };
        if inner.closed || inner.reserved_subscriptions >= inner.max_subscriptions {
            return false;
        }
        inner.has_session_slot(session_id)
    }

    /// Atomically reserve a global subscription slot (and check session slot + closed state)
    /// before running stream preparation. Dropping the returned guard releases the slot.
    pub fn reserve_subscription(
        &self,
        session_id: &str,
    ) -> Result<SubscriptionReservation, TerminalSubscribeError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| TerminalSubscribeError::Unavailable)?;
        if inner.closed {
            return Err(TerminalSubscribeError::Unavailable);
        }
        if inner.reserved_subscriptions >= inner.max_subscriptions
            || !inner.has_session_slot(session_id)
        {
            return Err(TerminalSubscribeError::CapacityExceeded);
        }
        inner.reserved_subscriptions += 1;
        Ok(SubscriptionReservation {
            inner: Arc::clone(&self.inner),
            active: true,
        })
    }

    pub fn subscribe_with_reservation(
        &self,
        session_id: &str,
        reservation: SubscriptionReservation,
    ) -> Result<TerminalSubscription, TerminalSubscribeError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| TerminalSubscribeError::Unavailable)?;
        if inner.closed {
            return Err(TerminalSubscribeError::Unavailable);
        }
        let buffer = inner
            .get_or_create(session_id)
            .ok_or(TerminalSubscribeError::CapacityExceeded)?;
        let mut renderer = AnsiEventStreamRenderer::new();
        let mut initial_bytes = Vec::new();
        for entry in &buffer.entries {
            match entry {
                BufferEntry::Event { event, .. } => {
                    let rendered = renderer.render_event(event);
                    if !rendered.is_empty() {
                        initial_bytes.extend_from_slice(&rendered);
                    }
                }
                BufferEntry::RawBytes { bytes } => initial_bytes.extend_from_slice(bytes),
            }
        }
        let rx = buffer.bytes_tx.subscribe();
        buffer.bytes_subscribers += 1;
        Ok(TerminalSubscription {
            initial_bytes,
            session_id: session_id.to_string(),
            inner: Arc::clone(&self.inner),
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
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| TerminalSubscribeError::Unavailable)?;
        if inner.closed {
            return Err(TerminalSubscribeError::Unavailable);
        }
        let buffer = inner
            .get_or_create(session_id)
            .ok_or(TerminalSubscribeError::CapacityExceeded)?;
        let initial_events = buffer
            .entries
            .iter()
            .filter_map(|entry| match entry {
                BufferEntry::Event { event, .. } => Some((**event).clone()),
                BufferEntry::RawBytes { .. } => None,
            })
            .collect();
        let rx = buffer.event_tx.subscribe();
        buffer.event_subscribers += 1;
        Ok(TerminalEventSubscription {
            initial_events,
            session_id: session_id.to_string(),
            inner: Arc::clone(&self.inner),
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
        let Ok(mut inner) = self.inner.lock() else {
            return false;
        };
        let Some(buffer) = inner.buffers.get_mut(session_id) else {
            return false;
        };
        buffer.clear();
        true
    }

    /// Remove a session buffer completely, resetting its ANSI renderer state and closing subscribers.
    pub fn remove(&self, session_id: &str) -> bool {
        let Ok(mut inner) = self.inner.lock() else {
            return false;
        };
        let removed = inner.buffers.remove(session_id).is_some();
        if let Some(pos) = inner.order.iter().position(|id| id == session_id) {
            inner.order.remove(pos);
        }
        removed
    }

    pub fn close_all(&self) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.closed = true;
            inner.buffers.clear();
            inner.order.clear();
        }
    }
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
}
