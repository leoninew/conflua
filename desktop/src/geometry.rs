use serde::Serialize;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub const DEFAULT_WINDOW_WIDTH: u32 = 1200;
pub const DEFAULT_WINDOW_HEIGHT: u32 = 800;
pub const MIN_WINDOW_WIDTH: u32 = 900;
pub const MIN_WINDOW_HEIGHT: u32 = 600;
pub const MIN_VALID_COORDINATE: i32 = -10_000;
pub const MAX_VALID_COORDINATE: i32 = 30_000;
pub const GEOMETRY_DEBOUNCE: Duration = Duration::from_millis(300);

const TITLEBAR_PROBE_HEIGHT: u32 = 80;
const MIN_HORIZONTAL_OVERLAP: i64 = 120;
const MIN_VERTICAL_OVERLAP: i64 = 40;
const TITLEBAR_TOP_TOLERANCE: i64 = 20;

/// Display rectangle in logical coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoredGeometryInput {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub maximized: bool,
    pub min_width: u32,
    pub min_height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestoredGeometry {
    pub width: u32,
    pub height: u32,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub center: bool,
    pub maximized: bool,
}

fn clamp_dimension(value: u32, minimum: u32, maximum: u32) -> u32 {
    if maximum > 0 {
        let effective_min = minimum.min(maximum);
        value.clamp(effective_min, maximum)
    } else {
        value.max(minimum)
    }
}

fn match_visible_screen(
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    screens: &[ScreenRect],
) -> Option<ScreenRect> {
    let tb_height = i64::from(height.min(TITLEBAR_PROBE_HEIGHT));
    let tb_left = i64::from(x);
    let tb_right = tb_left + i64::from(width);
    let tb_top = i64::from(y);
    let tb_bottom = tb_top + tb_height;

    let mut best_screen: Option<ScreenRect> = None;
    let mut best_area: i64 = -1;

    for &screen in screens {
        let scr_left = i64::from(screen.x);
        let scr_top = i64::from(screen.y);
        let scr_right = scr_left + i64::from(screen.width);
        let scr_bottom = scr_top + i64::from(screen.height);

        if tb_top < scr_top - TITLEBAR_TOP_TOLERANCE {
            continue;
        }
        let overlap_x = tb_right.min(scr_right) - tb_left.max(scr_left);
        let overlap_y = tb_bottom.min(scr_bottom) - tb_top.max(scr_top);
        if overlap_x >= MIN_HORIZONTAL_OVERLAP && overlap_y >= MIN_VERTICAL_OVERLAP {
            let area = overlap_x * overlap_y;
            if area > best_area {
                best_area = area;
                best_screen = Some(screen);
            }
        }
    }

    best_screen
}

/// Resolve safe startup window geometry against available logical display rectangles.
/// Mirrors `resolve_restored_window_geometry` in Python `host/window_state.py`, falling back
/// to centered placement when stored coordinates are out of bounds or no monitors are reported.
pub fn resolve_restored_geometry(
    input: StoredGeometryInput,
    screens: &[ScreenRect],
) -> RestoredGeometry {
    let min_width = if input.min_width > 0 {
        input.min_width
    } else {
        MIN_WINDOW_WIDTH
    };
    let min_height = if input.min_height > 0 {
        input.min_height
    } else {
        MIN_WINDOW_HEIGHT
    };
    let base_width = input
        .width
        .filter(|&w| w > 0)
        .unwrap_or(DEFAULT_WINDOW_WIDTH)
        .max(min_width);
    let base_height = input
        .height
        .filter(|&h| h > 0)
        .unwrap_or(DEFAULT_WINDOW_HEIGHT)
        .max(min_height);

    let valid_screens: Vec<ScreenRect> = screens
        .iter()
        .copied()
        .filter(|s| s.width > 0 && s.height > 0)
        .collect();

    if valid_screens.is_empty() {
        return RestoredGeometry {
            width: base_width,
            height: base_height,
            x: None,
            y: None,
            center: true,
            maximized: if input.x.is_some() || input.y.is_some() {
                false
            } else {
                input.maximized
            },
        };
    }

    let primary = valid_screens[0];
    if let (Some(x), Some(y)) = (input.x, input.y) {
        let coords_sane = x > MIN_VALID_COORDINATE
            && x < MAX_VALID_COORDINATE
            && y > MIN_VALID_COORDINATE
            && y < MAX_VALID_COORDINATE;
        if coords_sane {
            if let Some(matched) =
                match_visible_screen(x, y, base_width, base_height, &valid_screens)
            {
                return RestoredGeometry {
                    width: clamp_dimension(base_width, min_width, matched.width),
                    height: clamp_dimension(base_height, min_height, matched.height),
                    x: Some(x),
                    y: Some(y),
                    center: false,
                    maximized: input.maximized,
                };
            }
        }
        return RestoredGeometry {
            width: clamp_dimension(base_width, min_width, primary.width),
            height: clamp_dimension(base_height, min_height, primary.height),
            x: None,
            y: None,
            center: true,
            maximized: false,
        };
    }

    RestoredGeometry {
        width: clamp_dimension(base_width, min_width, primary.width),
        height: clamp_dimension(base_height, min_height, primary.height),
        x: None,
        y: None,
        center: true,
        maximized: input.maximized,
    }
}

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
            captured_ref.lock().unwrap().push(snap);
        });
        tracker.record_resize(1280, 760);
        tracker.record_move(80, 90);
        thread::sleep(Duration::from_millis(120));
        assert_eq!(captured.lock().unwrap().len(), 1);

        tracker.record_move(200, 210);
        tracker.flush();
        assert_eq!(captured.lock().unwrap().len(), 2);
        assert_eq!(captured.lock().unwrap()[1].x, Some(200));
    }

    #[test]
    fn restores_valid_position_on_primary_monitor() {
        let screens = [ScreenRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        }];
        let restored = resolve_restored_geometry(
            StoredGeometryInput {
                width: Some(1280),
                height: Some(820),
                x: Some(120),
                y: Some(90),
                maximized: false,
                min_width: MIN_WINDOW_WIDTH,
                min_height: MIN_WINDOW_HEIGHT,
            },
            &screens,
        );
        assert_eq!(
            restored,
            RestoredGeometry {
                width: 1280,
                height: 820,
                x: Some(120),
                y: Some(90),
                center: false,
                maximized: false,
            }
        );
    }

    #[test]
    fn restores_negative_coordinates_on_left_secondary_monitor() {
        let screens = [
            ScreenRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            ScreenRect {
                x: -1920,
                y: 0,
                width: 1920,
                height: 1080,
            },
        ];
        let restored = resolve_restored_geometry(
            StoredGeometryInput {
                width: Some(1100),
                height: Some(720),
                x: Some(-1600),
                y: Some(140),
                maximized: true,
                min_width: MIN_WINDOW_WIDTH,
                min_height: MIN_WINDOW_HEIGHT,
            },
            &screens,
        );
        assert_eq!(
            restored,
            RestoredGeometry {
                width: 1100,
                height: 720,
                x: Some(-1600),
                y: Some(140),
                center: false,
                maximized: true,
            }
        );
    }

    #[test]
    fn falls_back_to_centered_when_out_of_bounds() {
        let screens = [ScreenRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        }];
        let restored = resolve_restored_geometry(
            StoredGeometryInput {
                width: Some(1200),
                height: Some(800),
                x: Some(5000),
                y: Some(5000),
                maximized: true,
                min_width: MIN_WINDOW_WIDTH,
                min_height: MIN_WINDOW_HEIGHT,
            },
            &screens,
        );
        assert_eq!(
            restored,
            RestoredGeometry {
                width: 1200,
                height: 800,
                x: None,
                y: None,
                center: true,
                maximized: false,
            }
        );

        let empty_screens = resolve_restored_geometry(
            StoredGeometryInput {
                width: Some(1200),
                height: Some(800),
                x: Some(5000),
                y: Some(5000),
                maximized: true,
                min_width: MIN_WINDOW_WIDTH,
                min_height: MIN_WINDOW_HEIGHT,
            },
            &[],
        );
        assert_eq!(
            empty_screens,
            RestoredGeometry {
                width: 1200,
                height: 800,
                x: None,
                y: None,
                center: true,
                maximized: false,
            }
        );
    }

    #[test]
    fn clamps_oversized_dimensions_to_monitor_bounds() {
        let screens = [ScreenRect {
            x: 0,
            y: 0,
            width: 1440,
            height: 900,
        }];
        let restored = resolve_restored_geometry(
            StoredGeometryInput {
                width: Some(4000),
                height: Some(2500),
                x: Some(100),
                y: Some(60),
                maximized: false,
                min_width: MIN_WINDOW_WIDTH,
                min_height: MIN_WINDOW_HEIGHT,
            },
            &screens,
        );
        assert_eq!(
            restored,
            RestoredGeometry {
                width: 1440,
                height: 900,
                x: Some(100),
                y: Some(60),
                center: false,
                maximized: false,
            }
        );

        let out_of_bounds_oversized = resolve_restored_geometry(
            StoredGeometryInput {
                width: Some(3840),
                height: Some(2160),
                x: Some(5000),
                y: Some(5000),
                maximized: false,
                min_width: MIN_WINDOW_WIDTH,
                min_height: MIN_WINDOW_HEIGHT,
            },
            &screens,
        );
        assert_eq!(
            out_of_bounds_oversized,
            RestoredGeometry {
                width: 1440,
                height: 900,
                x: None,
                y: None,
                center: true,
                maximized: false,
            }
        );
    }
}
