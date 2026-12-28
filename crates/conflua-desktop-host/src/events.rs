use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;

pub const APP_UPDATE_EVENT_NAME: &str = "conflua-app-update-state";
pub const REMOTE_ACCESS_UPDATED_EVENT_NAME: &str = "conflua-remote-access-updated";
pub const DEFAULT_SSE_QUEUE_MAXSIZE: usize = 128;
pub const DEFAULT_SSE_KEEPALIVE_SECONDS: f64 = 15.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesktopUiEvent {
    pub event: String,
    pub detail: Value,
}

pub trait DesktopUiEventSink: Send + Sync {
    fn publish(&self, event_name: &str, detail: Value);
}

#[derive(Debug, Default)]
pub struct NullDesktopEventSink;

impl DesktopUiEventSink for NullDesktopEventSink {
    fn publish(&self, _event_name: &str, _detail: Value) {}
}

pub fn format_desktop_sse_frame(event: &DesktopUiEvent) -> String {
    let payload = serde_json::to_string(&event.detail).unwrap_or_else(|_| "{}".to_string());
    format!("event: {}\ndata: {payload}\n\n", event.event)
}

struct SubscriberInner {
    queue: Mutex<VecDeque<Option<DesktopUiEvent>>>,
    capacity: usize,
    notify: Notify,
}

impl SubscriberInner {
    fn push_drop_oldest(&self, item: Option<DesktopUiEvent>) {
        if let Ok(mut queue) = self.queue.lock() {
            if queue.len() >= self.capacity {
                queue.pop_front();
            }
            queue.push_back(item);
        }
        self.notify.notify_one();
    }
}

struct BusState {
    closed: bool,
    subscribers: Vec<Arc<SubscriberInner>>,
}

/// Thread-safe in-process pub/sub event bus backing `GET /local/desktop/events`.
#[derive(Clone)]
pub struct DesktopEventBus {
    state: Arc<Mutex<BusState>>,
    queue_maxsize: usize,
    keepalive: Duration,
}

impl Default for DesktopEventBus {
    fn default() -> Self {
        Self::new(
            DEFAULT_SSE_QUEUE_MAXSIZE,
            Duration::from_secs_f64(DEFAULT_SSE_KEEPALIVE_SECONDS),
        )
    }
}

impl DesktopEventBus {
    pub fn new(queue_maxsize: usize, keepalive: Duration) -> Self {
        Self {
            state: Arc::new(Mutex::new(BusState {
                closed: false,
                subscribers: Vec::new(),
            })),
            queue_maxsize: queue_maxsize.max(1),
            keepalive: keepalive.max(Duration::from_millis(50)),
        }
    }

    pub fn keepalive(&self) -> Duration {
        self.keepalive
    }

    pub fn is_closed(&self) -> bool {
        self.state.lock().map(|s| s.closed).unwrap_or(true)
    }

    pub fn publish_event(&self, event_name: &str, detail: Value) {
        let event = DesktopUiEvent {
            event: event_name.to_string(),
            detail,
        };
        let subscribers = match self.state.lock() {
            Ok(guard) if !guard.closed => guard.subscribers.clone(),
            _ => return,
        };
        for sub in subscribers {
            sub.push_drop_oldest(Some(event.clone()));
        }
    }

    pub fn close(&self) {
        let subscribers = match self.state.lock() {
            Ok(mut guard) => {
                if guard.closed {
                    return;
                }
                guard.closed = true;
                std::mem::take(&mut guard.subscribers)
            }
            Err(_) => return,
        };
        for sub in subscribers {
            sub.push_drop_oldest(None);
        }
    }

    pub fn subscribe(&self) -> Option<DesktopEventSubscription> {
        let sub = Arc::new(SubscriberInner {
            queue: Mutex::new(VecDeque::with_capacity(self.queue_maxsize.min(16))),
            capacity: self.queue_maxsize,
            notify: Notify::new(),
        });
        let mut guard = self.state.lock().ok()?;
        if guard.closed {
            return None;
        }
        guard.subscribers.push(Arc::clone(&sub));
        Some(DesktopEventSubscription {
            bus_state: Arc::clone(&self.state),
            inner: sub,
            keepalive: self.keepalive,
        })
    }
}

impl DesktopUiEventSink for DesktopEventBus {
    fn publish(&self, event_name: &str, detail: Value) {
        self.publish_event(event_name, detail);
    }
}

pub struct DesktopEventSubscription {
    bus_state: Arc<Mutex<BusState>>,
    inner: Arc<SubscriberInner>,
    keepalive: Duration,
}

impl DesktopEventSubscription {
    /// Initial SSE comment frame emitted when a client connects.
    pub fn connected_frame() -> &'static str {
        ": connected\n\n"
    }

    /// Receive next event, `None` when bus closed, or keepalive ping on timeout.
    pub async fn next_frame(&self) -> Option<String> {
        loop {
            let notified = self.inner.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if let Some(item) = self.inner.queue.lock().ok()?.pop_front() {
                return item.map(|ev| format_desktop_sse_frame(&ev));
            }
            if tokio::time::timeout(self.keepalive, notified)
                .await
                .is_err()
            {
                return Some(": ping\n\n".to_string());
            }
        }
    }
}

impl Drop for DesktopEventSubscription {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.bus_state.lock() {
            guard.subscribers.retain(|s| !Arc::ptr_eq(s, &self.inner));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn event_bus_delivers_drops_oldest_and_closes() {
        let bus = DesktopEventBus::new(2, Duration::from_millis(60));
        let sub = bus.subscribe().expect("subscribe");

        bus.publish_event("e1", serde_json::json!({"n": 1}));
        bus.publish_event("e2", serde_json::json!({"n": 2}));
        bus.publish_event("e3", serde_json::json!({"n": 3}));

        let first = sub.next_frame().await.expect("frame 1");
        let second = sub.next_frame().await.expect("frame 2");
        assert!(first.contains("event: e2"));
        assert!(second.contains("event: e3"));

        let ping = sub.next_frame().await.expect("ping");
        assert_eq!(ping, ": ping\n\n");

        bus.close();
        assert!(sub.next_frame().await.is_none());
        assert!(bus.subscribe().is_none());
    }
}
