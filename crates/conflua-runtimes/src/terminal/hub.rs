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

#[derive(Debug, Clone, Error, PartialEq, Eq)]
#[error("terminal buffer capacity exceeded")]
pub struct TerminalCapacityExceededError;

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
            bytes_subscribers: 0,
            event_subscribers: 0,
            bytes_tx,
            event_tx,
        }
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
    buffers: HashMap<String, SessionBuffer>,
    /// LRU order: front = least recently used, back = most recently used.
    order: VecDeque<String>,
}

impl HubInner {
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

/// Real-time ANSI byte subscription backed by `tokio::sync::broadcast`.
pub struct TerminalSubscription {
    pub initial_bytes: Vec<u8>,
    session_id: String,
    inner: Arc<Mutex<HubInner>>,
    rx: broadcast::Receiver<Vec<u8>>,
    renderer: AnsiEventStreamRenderer,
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
        if let Ok(mut inner) = self.inner.lock() {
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
        if let Ok(mut inner) = self.inner.lock() {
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
        Self {
            inner: Arc::new(Mutex::new(HubInner {
                max_session_bytes: max_session_bytes.max(1),
                max_sessions: max_sessions.max(1),
                subscriber_queue_size: subscriber_queue_size.max(1),
                buffers: HashMap::new(),
                order: VecDeque::new(),
            })),
        }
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
        if buffer.event_subscribers > 0 {
            let _ = buffer.event_tx.send(stamped.clone());
        }
        if buffer.bytes_subscribers > 0 {
            let mut renderer = AnsiEventStreamRenderer::new();
            let rendered = renderer.render_event(&stamped);
            if !rendered.is_empty() {
                let _ = buffer.bytes_tx.send(rendered);
            }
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
        let mut renderer = AnsiEventStreamRenderer::new();
        for stamped in &stamped_events {
            if buffer.event_subscribers > 0 {
                let _ = buffer.event_tx.send(stamped.clone());
            }
            if buffer.bytes_subscribers > 0 {
                let rendered = renderer.render_event(stamped);
                if !rendered.is_empty() {
                    let _ = buffer.bytes_tx.send(rendered);
                }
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
        let mut renderer = AnsiEventStreamRenderer::new();
        for entry in &buffer.entries {
            if let BufferEntry::Event { event, .. } = entry {
                if buffer.event_subscribers > 0 {
                    let _ = buffer.event_tx.send(event.as_ref().clone());
                }
                if buffer.bytes_subscribers > 0 {
                    let rendered = renderer.render_event(event);
                    if !rendered.is_empty() {
                        let _ = buffer.bytes_tx.send(rendered);
                    }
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

    pub fn subscribe(
        &self,
        session_id: &str,
    ) -> Result<TerminalSubscription, TerminalCapacityExceededError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| TerminalCapacityExceededError)?;
        let buffer = inner
            .get_or_create(session_id)
            .ok_or(TerminalCapacityExceededError)?;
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
            active: true,
        })
    }

    pub fn subscribe_events(
        &self,
        session_id: &str,
    ) -> Result<TerminalEventSubscription, TerminalCapacityExceededError> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| TerminalCapacityExceededError)?;
        let buffer = inner
            .get_or_create(session_id)
            .ok_or(TerminalCapacityExceededError)?;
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
            active: true,
        })
    }

    pub fn close_all(&self) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.buffers.clear();
            inner.order.clear();
        }
    }
}
