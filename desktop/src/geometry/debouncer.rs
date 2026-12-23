use super::MIN_VALID_COORDINATE;
use serde::Serialize;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GeometrySnapshot {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<i32>,
    pub maximized: bool,
}

#[derive(Debug)]
pub struct GeometryDebouncer {
    debounce: Duration,
    dirty: bool,
    deadline: Option<Instant>,
    minimized: bool,
    maximized: bool,
    pending_width: Option<u32>,
    pending_height: Option<u32>,
    pending_x: Option<i32>,
    pending_y: Option<i32>,
}

impl GeometryDebouncer {
    pub fn new(initial_maximized: bool, debounce: Duration) -> Self {
        Self {
            debounce,
            dirty: false,
            deadline: None,
            minimized: false,
            maximized: initial_maximized,
            pending_width: None,
            pending_height: None,
            pending_x: None,
            pending_y: None,
        }
    }

    pub fn record_resize(&mut self, width: u32, height: u32, now: Instant) -> bool {
        if width == 0 || height == 0 || self.minimized || self.maximized {
            return false;
        }
        self.pending_width = Some(width);
        self.pending_height = Some(height);
        self.dirty = true;
        self.deadline = Some(now + self.debounce);
        true
    }

    pub fn record_move(&mut self, x: i32, y: i32, now: Instant) -> bool {
        if x <= MIN_VALID_COORDINATE
            || y <= MIN_VALID_COORDINATE
            || self.minimized
            || self.maximized
        {
            return false;
        }
        self.pending_x = Some(x);
        self.pending_y = Some(y);
        self.dirty = true;
        self.deadline = Some(now + self.debounce);
        true
    }

    pub fn record_minimized(&mut self, minimized: bool) {
        self.minimized = minimized;
    }

    pub fn record_maximized(&mut self, maximized: bool, now: Instant) -> bool {
        if self.minimized || self.maximized == maximized {
            return false;
        }
        self.maximized = maximized;
        self.dirty = true;
        self.deadline = Some(now + self.debounce);
        true
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        if self.dirty {
            self.deadline
        } else {
            None
        }
    }

    pub fn take_due(&mut self, now: Instant) -> Option<GeometrySnapshot> {
        if !self.dirty {
            return None;
        }
        let deadline = self.deadline?;
        if now < deadline {
            return None;
        }
        self.flush_now()
    }

    pub fn flush_now(&mut self) -> Option<GeometrySnapshot> {
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        self.deadline = None;
        if self.maximized {
            return Some(GeometrySnapshot {
                width: None,
                height: None,
                x: None,
                y: None,
                maximized: true,
            });
        }
        Some(GeometrySnapshot {
            width: self.pending_width,
            height: self.pending_height,
            x: self.pending_x,
            y: self.pending_y,
            maximized: false,
        })
    }
}

struct TrackerInner {
    debouncer: GeometryDebouncer,
    stopped: bool,
}

/// Thread-safe debounced window geometry tracker that flushes via a background worker.
pub struct GeometryTracker {
    state: Arc<(Mutex<TrackerInner>, Condvar)>,
    sink: Arc<dyn Fn(GeometrySnapshot) + Send + Sync>,
    worker: Mutex<Option<thread::JoinHandle<()>>>,
}

impl GeometryTracker {
    pub fn new<F>(initial_maximized: bool, debounce: Duration, sink: F) -> Self
    where
        F: Fn(GeometrySnapshot) + Send + Sync + 'static,
    {
        let state = Arc::new((
            Mutex::new(TrackerInner {
                debouncer: GeometryDebouncer::new(initial_maximized, debounce),
                stopped: false,
            }),
            Condvar::new(),
        ));
        let sink: Arc<dyn Fn(GeometrySnapshot) + Send + Sync> = Arc::new(sink);

        let worker_state = Arc::clone(&state);
        let worker_sink = Arc::clone(&sink);
        let handle = thread::Builder::new()
            .name("conflua-geometry-debounce".to_string())
            .spawn(move || {
                let (lock, cvar) = &*worker_state;
                loop {
                    let snapshot = {
                        let mut guard = match lock.lock() {
                            Ok(g) => g,
                            Err(poisoned) => poisoned.into_inner(),
                        };
                        loop {
                            if guard.stopped {
                                return;
                            }
                            let now = Instant::now();
                            if let Some(snap) = guard.debouncer.take_due(now) {
                                break snap;
                            }
                            match guard.debouncer.next_deadline() {
                                Some(deadline) => {
                                    let wait = deadline.saturating_duration_since(now);
                                    let (next, _) = match cvar.wait_timeout(guard, wait) {
                                        Ok(pair) => pair,
                                        Err(poisoned) => poisoned.into_inner(),
                                    };
                                    guard = next;
                                }
                                None => {
                                    guard = match cvar.wait(guard) {
                                        Ok(g) => g,
                                        Err(poisoned) => poisoned.into_inner(),
                                    };
                                }
                            }
                        }
                    };
                    worker_sink(snapshot);
                }
            })
            .ok();

        Self {
            state,
            sink,
            worker: Mutex::new(handle),
        }
    }

    pub fn record_resize(&self, width: u32, height: u32) {
        let (lock, cvar) = &*self.state;
        let mut guard = lock.lock().unwrap_or_else(|p| p.into_inner());
        if guard.debouncer.record_resize(width, height, Instant::now()) {
            cvar.notify_one();
        }
    }

    pub fn record_move(&self, x: i32, y: i32) {
        let (lock, cvar) = &*self.state;
        let mut guard = lock.lock().unwrap_or_else(|p| p.into_inner());
        if guard.debouncer.record_move(x, y, Instant::now()) {
            cvar.notify_one();
        }
    }

    pub fn record_minimized(&self, minimized: bool) {
        let (lock, _cvar) = &*self.state;
        let mut guard = lock.lock().unwrap_or_else(|p| p.into_inner());
        guard.debouncer.record_minimized(minimized);
    }

    pub fn record_maximized(&self, maximized: bool) {
        let (lock, cvar) = &*self.state;
        let mut guard = lock.lock().unwrap_or_else(|p| p.into_inner());
        if guard.debouncer.record_maximized(maximized, Instant::now()) {
            cvar.notify_one();
        }
    }

    pub fn flush(&self) {
        let snapshot = {
            let (lock, cvar) = &*self.state;
            let mut guard = lock.lock().unwrap_or_else(|p| p.into_inner());
            let snap = guard.debouncer.flush_now();
            cvar.notify_one();
            snap
        };
        if let Some(snap) = snapshot {
            (self.sink)(snap);
        }
    }

    pub fn stop_and_flush(&self) {
        let snapshot = {
            let (lock, cvar) = &*self.state;
            let mut guard = lock.lock().unwrap_or_else(|p| p.into_inner());
            guard.stopped = true;
            let snap = guard.debouncer.flush_now();
            cvar.notify_all();
            snap
        };
        if let Some(handle) = self.worker.lock().unwrap_or_else(|p| p.into_inner()).take() {
            let _ = handle.join();
        }
        if let Some(snap) = snapshot {
            (self.sink)(snap);
        }
    }
}

impl Drop for GeometryTracker {
    fn drop(&mut self) {
        self.stop_and_flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesces_moves_and_resizes_until_debounce_elapses() {
        let base = Instant::now();
        let mut d = GeometryDebouncer::new(false, Duration::from_millis(300));
        assert!(d.record_move(100, 120, base));
        assert!(d.record_resize(1024, 700, base + Duration::from_millis(100)));
        assert!(d.record_move(140, 160, base + Duration::from_millis(200)));

        // Still within 300ms of last event.
        assert!(d.take_due(base + Duration::from_millis(450)).is_none());

        let snap = d.take_due(base + Duration::from_millis(500)).unwrap();
        assert_eq!(
            snap,
            GeometrySnapshot {
                width: Some(1024),
                height: Some(700),
                x: Some(140),
                y: Some(160),
                maximized: false,
            }
        );
        assert!(d.take_due(base + Duration::from_millis(1000)).is_none());
    }

    #[test]
    fn ignores_minimized_and_offscreen_coordinates() {
        let base = Instant::now();
        let mut d = GeometryDebouncer::new(false, Duration::from_millis(300));
        assert!(!d.record_move(-32000, -32000, base));
        assert!(!d.record_move(-10000, 20, base));
        assert!(!d.record_resize(0, 600, base));
        assert!(d.flush_now().is_none());

        d.record_minimized(true);
        assert!(!d.record_move(50, 50, base));
        assert!(!d.record_resize(1100, 720, base));
        assert!(d.flush_now().is_none());
    }

    #[test]
    fn maximized_omits_normal_dimensions() {
        let base = Instant::now();
        let mut d = GeometryDebouncer::new(false, Duration::from_millis(300));
        assert!(d.record_resize(1300, 820, base));
        assert!(d.record_maximized(true, base + Duration::from_millis(50)));
        assert!(!d.record_move(10, 10, base + Duration::from_millis(60)));
        let snap = d.flush_now().unwrap();
        assert_eq!(
            snap,
            GeometrySnapshot {
                width: None,
                height: None,
                x: None,
                y: None,
                maximized: true,
            }
        );
    }

    #[test]
    fn minimizing_maximized_window_preserves_maximized_and_stays_clean() {
        let base = Instant::now();
        let mut d = GeometryDebouncer::new(true, Duration::from_millis(300));

        // Windows emits Resized(0, 0) while minimized; record_maximized(false) must be ignored.
        d.record_minimized(true);
        assert!(!d.record_maximized(false, base));
        assert!(!d.record_resize(0, 0, base));
        assert!(d.flush_now().is_none());

        // Restoring back to maximized state keeps maximized=true without spurious dirty writes.
        d.record_minimized(false);
        assert!(!d.record_maximized(true, base + Duration::from_millis(100)));
        assert!(d.flush_now().is_none());

        // Explicitly unmaximizing once visible marks dirty and persists maximized=false.
        assert!(d.record_maximized(false, base + Duration::from_millis(200)));
        let snap = d.flush_now().unwrap();
        assert!(!snap.maximized);
    }

    #[test]
    fn tracker_flushes_on_debounce_and_explicit_flush() {
        let captured: Arc<Mutex<Vec<GeometrySnapshot>>> = Arc::new(Mutex::new(Vec::new()));
        let captured_ref = Arc::clone(&captured);
        let tracker = GeometryTracker::new(false, Duration::from_millis(40), move |snap| {
            captured_ref
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .push(snap);
        });
        tracker.record_resize(1280, 760);
        tracker.record_move(80, 90);
        let wait_deadline = Instant::now() + Duration::from_secs(2);
        while captured.lock().unwrap().is_empty() && Instant::now() < wait_deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(captured.lock().unwrap().len(), 1);

        tracker.record_move(200, 210);
        tracker.flush();
        assert_eq!(captured.lock().unwrap().len(), 2);
        assert_eq!(captured.lock().unwrap()[1].x, Some(200));
    }
}
