use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::traits::BoxFuture;

pub trait PresenceRefresher: Send + Sync {
    fn refresh_all<'a>(&'a self, full: bool) -> BoxFuture<'a, ()>;
    fn refresh_session<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, ()>;
}

struct PresenceState {
    stop: bool,
    full_requested: bool,
    pending_sessions: HashSet<String>,
}

/// Background runner periodically refreshing agent session presence with on-demand wakeups.
pub struct PresenceRunner {
    state: Arc<Mutex<PresenceState>>,
    notify: Arc<Notify>,
    interval: Duration,
    handle: Option<JoinHandle<()>>,
}

const DEFAULT_INITIAL_PRESENCE_DELAY: Duration = Duration::from_millis(1_500);

impl PresenceRunner {
    pub fn start(refresher: Arc<dyn PresenceRefresher>, interval: Duration) -> Self {
        Self::start_with_initial_delay(refresher, interval, DEFAULT_INITIAL_PRESENCE_DELAY)
    }

    pub fn start_with_initial_delay(
        refresher: Arc<dyn PresenceRefresher>,
        interval: Duration,
        initial_delay: Duration,
    ) -> Self {
        let state = Arc::new(Mutex::new(PresenceState {
            stop: false,
            full_requested: false,
            pending_sessions: HashSet::new(),
        }));
        let notify = Arc::new(Notify::new());
        let state_bg = Arc::clone(&state);
        let notify_bg = Arc::clone(&notify);
        let handle = tokio::spawn(async move {
            let mut next_scan = Instant::now() + initial_delay;
            let mut initial_full_done = false;
            loop {
                let (stop, action) = {
                    let mut guard = match state_bg.lock() {
                        Ok(g) => g,
                        Err(_) => return,
                    };
                    if guard.stop {
                        (true, None)
                    } else if guard.full_requested || Instant::now() >= next_scan {
                        let full = guard.full_requested || !initial_full_done;
                        guard.full_requested = false;
                        guard.pending_sessions.clear();
                        (false, Some((None, full)))
                    } else if let Some(sid) = guard.pending_sessions.iter().next().cloned() {
                        guard.pending_sessions.remove(&sid);
                        (false, Some((Some(sid), false)))
                    } else {
                        (false, None)
                    }
                };
                if stop {
                    return;
                }
                if let Some((session_opt, full)) = action {
                    match session_opt {
                        None => {
                            refresher.refresh_all(full).await;
                            if full {
                                initial_full_done = true;
                            }
                            next_scan = Instant::now() + interval;
                        }
                        Some(sid) => {
                            refresher.refresh_session(&sid).await;
                        }
                    }
                    continue;
                }
                let wait = next_scan.saturating_duration_since(Instant::now());
                let _ = tokio::time::timeout(wait, notify_bg.notified()).await;
            }
        });

        Self {
            state,
            notify,
            interval,
            handle: Some(handle),
        }
    }

    pub fn interval(&self) -> Duration {
        self.interval
    }

    pub fn request_session_refresh(&self, session_id: impl Into<String>) {
        if let Ok(mut guard) = self.state.lock() {
            if !guard.stop {
                guard.pending_sessions.insert(session_id.into());
                self.notify.notify_one();
            }
        }
    }

    pub fn request_full_refresh(&self) {
        if let Ok(mut guard) = self.state.lock() {
            if !guard.stop {
                guard.full_requested = true;
                self.notify.notify_one();
            }
        }
    }

    pub async fn close(mut self) {
        if let Ok(mut guard) = self.state.lock() {
            guard.stop = true;
        }
        self.notify.notify_one();
        if let Some(handle) = self.handle.take() {
            let _ = tokio::time::timeout(Duration::from_secs(5), handle).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct FakeRefresher {
        full_calls: AtomicUsize,
        sessions: Mutex<Vec<String>>,
    }

    impl PresenceRefresher for FakeRefresher {
        fn refresh_all<'a>(&'a self, _full: bool) -> BoxFuture<'a, ()> {
            Box::pin(async move {
                self.full_calls.fetch_add(1, Ordering::SeqCst);
            })
        }

        fn refresh_session<'a>(&'a self, session_id: &'a str) -> BoxFuture<'a, ()> {
            Box::pin(async move {
                self.sessions.lock().unwrap().push(session_id.to_string());
            })
        }
    }

    #[tokio::test]
    async fn presence_runner_performs_initial_and_targeted_refresh() {
        let refresher = Arc::new(FakeRefresher {
            full_calls: AtomicUsize::new(0),
            sessions: Mutex::new(Vec::new()),
        });
        let runner = PresenceRunner::start_with_initial_delay(
            refresher.clone(),
            Duration::from_secs(60),
            Duration::ZERO,
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(refresher.full_calls.load(Ordering::SeqCst) >= 1);

        runner.request_session_refresh("sess-1");
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(refresher.sessions.lock().unwrap().as_slice(), &["sess-1"]);

        runner.close().await;
    }

    #[tokio::test]
    async fn presence_runner_defers_initial_full_scan_while_serving_targeted_refresh() {
        let refresher = Arc::new(FakeRefresher {
            full_calls: AtomicUsize::new(0),
            sessions: Mutex::new(Vec::new()),
        });
        let runner = PresenceRunner::start_with_initial_delay(
            refresher.clone(),
            Duration::from_secs(60),
            Duration::from_secs(10),
        );
        tokio::time::sleep(Duration::from_millis(40)).await;
        assert_eq!(
            refresher.full_calls.load(Ordering::SeqCst),
            0,
            "deferred initial full scan must not fire immediately on startup"
        );

        runner.request_session_refresh("sess-urgent");
        tokio::time::sleep(Duration::from_millis(40)).await;
        assert_eq!(
            refresher.sessions.lock().unwrap().as_slice(),
            &["sess-urgent"]
        );
        runner.close().await;
    }
}
