//! Per-stream bounded inbox, window flow control, and early-response signaling.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use conflua_protocol::{ErrorCode, FrameType, ProtocolError, StreamResetPayload, FLAG_FIN};
use thiserror::Error;
use tokio::sync::Notify;

use crate::registry::session::TunnelSession;

pub const DEFAULT_MAX_STREAM_INBOX: usize = 1024;
pub const MAX_RETAINED_INBOX_CAP: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum StreamError {
    #[error("instance offline")]
    InstanceOffline,
    #[error("maximum concurrent streams reached")]
    MaxStreamsReached,
    #[error("stream closed")]
    StreamClosed,
    #[error("early response received")]
    EarlyResponse,
    #[error("operation timed out")]
    Timeout,
    #[error(transparent)]
    Protocol(#[from] ProtocolError),
}

#[derive(Debug, Clone)]
pub struct StreamMessage {
    pub frame_type: FrameType,
    pub flags: u16,
    pub payload: Vec<u8>,
    pub reset: Option<StreamResetPayload>,
}

struct StreamInner {
    closed: bool,
    inbox: VecDeque<StreamMessage>,
    max_inbox: usize,
    win_avail: usize,
    grant_id: String,
}

pub struct StreamHandle {
    pub id: u32,
    session: Option<Weak<TunnelSession>>,
    inner: Mutex<StreamInner>,
    inbox_notify: Notify,
    window_notify: Notify,
}

impl StreamHandle {
    pub(crate) fn new(
        id: u32,
        session: Option<Weak<TunnelSession>>,
        initial_window: usize,
    ) -> Arc<Self> {
        Arc::new(Self {
            id,
            session,
            inner: Mutex::new(StreamInner {
                closed: false,
                inbox: VecDeque::new(),
                max_inbox: DEFAULT_MAX_STREAM_INBOX,
                win_avail: initial_window,
                grant_id: String::new(),
            }),
            inbox_notify: Notify::new(),
            window_notify: Notify::new(),
        })
    }

    pub fn set_grant_id(&self, grant_id: &str) {
        if grant_id.is_empty() {
            return;
        }
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        inner.grant_id = grant_id.to_string();
    }

    pub fn grant_id(&self) -> String {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .grant_id
            .clone()
    }

    #[cfg(test)]
    pub(crate) fn set_max_inbox_for_test(&self, limit: usize) {
        self.inner
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .max_inbox = limit;
    }

    #[cfg(test)]
    pub(crate) fn inbox_stats_for_test(&self) -> (usize, usize) {
        let inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        (inner.inbox.len(), inner.inbox.capacity())
    }

    fn pop_locked(inner: &mut StreamInner) -> Option<StreamMessage> {
        let msg = inner.inbox.pop_front()?;
        if inner.inbox.is_empty() && inner.inbox.capacity() > MAX_RETAINED_INBOX_CAP {
            inner.inbox = VecDeque::new();
        }
        Some(msg)
    }

    /// Enqueue an inbound stream frame. Returns `false` if the inbox overflowed and the stream was
    /// aborted with `upstream_timeout`.
    pub(crate) fn push(&self, msg: StreamMessage) -> bool {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if inner.closed {
            return true;
        }
        let limit = if inner.max_inbox == 0 {
            DEFAULT_MAX_STREAM_INBOX
        } else {
            inner.max_inbox
        };
        if inner.inbox.len() >= limit {
            inner.inbox.clear();
            inner.inbox.push_back(StreamMessage {
                frame_type: FrameType::StreamReset,
                flags: FLAG_FIN,
                payload: Vec::new(),
                reset: Some(StreamResetPayload {
                    code: ErrorCode::UpstreamTimeout.as_str().to_string(),
                    reason: Some("Stream inbox overflow".to_string()),
                }),
            });
            inner.closed = true;
            drop(inner);
            self.inbox_notify.notify_waiters();
            self.window_notify.notify_waiters();
            return false;
        }
        inner.inbox.push_back(msg);
        drop(inner);
        self.inbox_notify.notify_one();
        self.window_notify.notify_waiters();
        true
    }

    pub(crate) fn abort(&self, code: &str, reason: &str) {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if !inner.closed {
            inner.inbox.push_back(StreamMessage {
                frame_type: FrameType::StreamReset,
                flags: FLAG_FIN,
                payload: Vec::new(),
                reset: Some(StreamResetPayload {
                    code: code.to_string(),
                    reason: (!reason.is_empty()).then(|| reason.to_string()),
                }),
            });
        }
        inner.closed = true;
        drop(inner);
        self.inbox_notify.notify_waiters();
        self.window_notify.notify_waiters();
    }

    pub fn close(&self) {
        if let Some(session) = self.session.as_ref().and_then(Weak::upgrade) {
            session.remove_stream(self.id);
        }
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        inner.closed = true;
        inner.inbox.clear();
        inner.inbox = VecDeque::new();
        drop(inner);
        self.inbox_notify.notify_waiters();
        self.window_notify.notify_waiters();
    }

    pub async fn next(&self) -> Result<StreamMessage, StreamError> {
        loop {
            let notified = self.inbox_notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();

            {
                let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(msg) = Self::pop_locked(&mut inner) {
                    return Ok(msg);
                }
                if inner.closed {
                    return Err(StreamError::StreamClosed);
                }
            }

            notified.await;
        }
    }

    pub async fn next_timeout(&self, timeout: Duration) -> Result<StreamMessage, StreamError> {
        match tokio::time::timeout(timeout, self.next()).await {
            Ok(res) => res,
            Err(_) => Err(StreamError::Timeout),
        }
    }

    pub fn try_next(&self) -> Option<StreamMessage> {
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        Self::pop_locked(&mut inner)
    }

    pub fn replenish_window(&self, delta: usize) {
        if delta == 0 {
            return;
        }
        let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if !inner.closed {
            inner.win_avail = inner.win_avail.saturating_add(delta);
            drop(inner);
            self.window_notify.notify_waiters();
        }
    }

    pub async fn acquire_window(&self, amount: usize) -> Result<(), StreamError> {
        if amount == 0 {
            return Ok(());
        }
        loop {
            let notified = self.window_notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();

            {
                let mut inner = self.inner.lock().unwrap_or_else(|p| p.into_inner());
                if inner.closed {
                    return Err(StreamError::StreamClosed);
                }
                if !inner.inbox.is_empty() {
                    return Err(StreamError::EarlyResponse);
                }
                if inner.win_avail >= amount {
                    inner.win_avail -= amount;
                    return Ok(());
                }
            }

            notified.await;
        }
    }

    pub async fn acquire_window_timeout(
        &self,
        amount: usize,
        timeout: Duration,
    ) -> Result<(), StreamError> {
        match tokio::time::timeout(timeout, self.acquire_window(amount)).await {
            Ok(res) => res,
            Err(_) => Err(StreamError::Timeout),
        }
    }

    pub async fn send_data(&self, frame_bytes: Vec<u8>) -> Result<(), StreamError> {
        let Some(session) = self.session.as_ref().and_then(Weak::upgrade) else {
            return Err(StreamError::InstanceOffline);
        };
        session.send_data(frame_bytes).await
    }

    pub async fn send_data_timeout(
        &self,
        frame_bytes: Vec<u8>,
        timeout: Duration,
    ) -> Result<(), StreamError> {
        let Some(session) = self.session.as_ref().and_then(Weak::upgrade) else {
            return Err(StreamError::InstanceOffline);
        };
        session.send_data_timeout(frame_bytes, timeout).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conflua_protocol::{FLAG_NONE, STREAM_WINDOW_BYTES};

    #[tokio::test]
    async fn stream_handle_inbox_reset_and_oversized_buffer_release() {
        let h = StreamHandle::new(1, None, STREAM_WINDOW_BYTES);

        for i in 0..5u8 {
            let payload = vec![b'a' + i; 1024];
            assert!(h.push(StreamMessage {
                frame_type: FrameType::HttpRespBody,
                flags: FLAG_NONE,
                payload,
                reset: Some(StreamResetPayload {
                    code: "test".into(),
                    reason: None,
                }),
            }));
        }

        for i in 0..3u8 {
            let msg = h.next().await.expect("next");
            assert_eq!(msg.payload.len(), 1024);
            assert_eq!(msg.payload[0], b'a' + i);
        }
        for i in 3..5u8 {
            let msg = h.try_next().expect("try_next");
            assert_eq!(msg.payload.len(), 1024);
            assert_eq!(msg.payload[0], b'a' + i);
        }
        assert_eq!(h.inbox_stats_for_test().0, 0);

        // Sustained push/pop cycles stay bounded.
        for _ in 0..1000 {
            assert!(h.push(StreamMessage {
                frame_type: FrameType::WsMsg,
                flags: FLAG_NONE,
                payload: b"tick".to_vec(),
                reset: None,
            }));
            assert!(h.try_next().is_some());
        }
        assert!(h.inbox_stats_for_test().1 <= MAX_RETAINED_INBOX_CAP);

        // Burst exceeding MAX_RETAINED_INBOX_CAP releases oversized backing buffer on drain.
        let burst = MAX_RETAINED_INBOX_CAP + 64;
        for _ in 0..burst {
            assert!(h.push(StreamMessage {
                frame_type: FrameType::WsMsg,
                flags: FLAG_NONE,
                payload: b"burst".to_vec(),
                reset: None,
            }));
        }
        for _ in 0..burst {
            assert!(h.try_next().is_some());
        }
        assert_eq!(h.inbox_stats_for_test(), (0, 0));
    }

    #[tokio::test]
    async fn stream_handle_inbox_overflow_aborts_stream() {
        let h = StreamHandle::new(7, None, STREAM_WINDOW_BYTES);
        h.set_max_inbox_for_test(4);

        for _ in 0..4 {
            assert!(h.push(StreamMessage {
                frame_type: FrameType::HttpRespBody,
                flags: FLAG_NONE,
                payload: b"chunk".to_vec(),
                reset: None,
            }));
        }
        assert!(!h.push(StreamMessage {
            frame_type: FrameType::HttpRespBody,
            flags: FLAG_NONE,
            payload: b"overflow".to_vec(),
            reset: None,
        }));

        let msg = h.next().await.expect("overflow reset message");
        assert_eq!(msg.frame_type, FrameType::StreamReset);
        assert_eq!(
            msg.reset.as_ref().map(|r| r.code.as_str()),
            Some(ErrorCode::UpstreamTimeout.as_str())
        );
        assert_eq!(h.next().await.unwrap_err(), StreamError::StreamClosed);
    }

    #[tokio::test]
    async fn acquire_window_wakes_on_replenish_early_response_and_close() {
        let h = StreamHandle::new(2, None, 100);
        h.acquire_window(100).await.expect("initial window");

        // Early response interrupts blocked AcquireWindow.
        let h_early = Arc::clone(&h);
        let waiter = tokio::spawn(async move { h_early.acquire_window(50).await });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(h.push(StreamMessage {
            frame_type: FrameType::HttpRespHead,
            flags: FLAG_NONE,
            payload: b"{}".to_vec(),
            reset: None,
        }));
        assert_eq!(waiter.await.unwrap(), Err(StreamError::EarlyResponse));

        // Drain inbox, then replenish window wakes waiter.
        let _ = h.try_next();
        let h_rep = Arc::clone(&h);
        let waiter2 = tokio::spawn(async move { h_rep.acquire_window(64).await });
        tokio::time::sleep(Duration::from_millis(20)).await;
        h.replenish_window(64);
        assert_eq!(waiter2.await.unwrap(), Ok(()));

        // Closing wakes waiter with StreamClosed.
        let h_close = Arc::clone(&h);
        let waiter3 = tokio::spawn(async move { h_close.acquire_window(10).await });
        tokio::time::sleep(Duration::from_millis(20)).await;
        h.close();
        assert_eq!(waiter3.await.unwrap(), Err(StreamError::StreamClosed));
    }
}
