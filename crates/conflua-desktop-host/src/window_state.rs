use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use thiserror::Error;

pub const WINDOW_STATE_FILENAME: &str = "desktop-window.json";
pub const DEFAULT_WINDOW_WIDTH: i64 = 1200;
pub const DEFAULT_WINDOW_HEIGHT: i64 = 800;
pub const MIN_WINDOW_WIDTH: i64 = 900;
pub const MIN_WINDOW_HEIGHT: i64 = 600;
const MIN_VALID_COORDINATE: i64 = -10_000;
const MAX_VALID_COORDINATE: i64 = 30_000;
const TITLEBAR_PROBE_HEIGHT: i64 = 80;
const MIN_HORIZONTAL_OVERLAP: i64 = 120;
const MIN_VERTICAL_OVERLAP: i64 = 40;
const TITLEBAR_TOP_TOLERANCE: i64 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseBehavior {
    #[default]
    Ask,
    MinimizeToTray,
    Exit,
}

impl CloseBehavior {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::MinimizeToTray => "minimize_to_tray",
            Self::Exit => "exit",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "ask" => Some(Self::Ask),
            "minimize_to_tray" => Some(Self::MinimizeToTray),
            "exit" => Some(Self::Exit),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopWindowState {
    pub width: i64,
    pub height: i64,
    pub x: Option<i64>,
    pub y: Option<i64>,
    pub maximized: bool,
    pub close_behavior: CloseBehavior,
}

impl Default for DesktopWindowState {
    fn default() -> Self {
        Self {
            width: DEFAULT_WINDOW_WIDTH,
            height: DEFAULT_WINDOW_HEIGHT,
            x: None,
            y: None,
            maximized: false,
            close_behavior: CloseBehavior::Ask,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenRect {
    pub x: i64,
    pub y: i64,
    pub width: i64,
    pub height: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoredWindowGeometry {
    pub width: i64,
    pub height: i64,
    pub x: Option<i64>,
    pub y: Option<i64>,
    pub maximized: bool,
}

#[derive(Debug, Error)]
pub enum WindowStateError {
    #[error("Invalid desktop close behavior: {0:?}")]
    InvalidCloseBehavior(String),
    #[error("Failed to persist desktop window state: {0}")]
    Io(#[from] std::io::Error),
    #[error("Failed to serialize desktop window state: {0}")]
    Serde(#[from] serde_json::Error),
}

fn coerce_int(value: &Value) -> Option<i64> {
    if let Some(i) = value.as_i64() {
        return Some(i);
    }
    if let Some(u) = value.as_u64() {
        return i64::try_from(u).ok();
    }
    if let Some(f) = value.as_f64() {
        if f.is_finite() {
            return Some(f.round() as i64);
        }
    }
    None
}

fn coerce_positive_int(value: Option<&Value>, default: i64) -> i64 {
    match value.and_then(coerce_int) {
        Some(v) if v > 0 => v,
        _ => default,
    }
}

fn coerce_coordinate(value: Option<&Value>) -> Option<i64> {
    match value.and_then(coerce_int) {
        Some(v) if v > MIN_VALID_COORDINATE => Some(v),
        _ => None,
    }
}

fn coerce_close_behavior(value: Option<&Value>) -> CloseBehavior {
    value
        .and_then(Value::as_str)
        .and_then(CloseBehavior::parse)
        .unwrap_or(CloseBehavior::Ask)
}

fn clamp_dimension(value: i64, minimum: i64, maximum: Option<i64>) -> i64 {
    match maximum {
        Some(max_val) if max_val > 0 => {
            let effective_min = minimum.min(max_val);
            value.clamp(effective_min, max_val)
        }
        _ => value.max(minimum),
    }
}

fn match_visible_screen(
    x: i64,
    y: i64,
    width: i64,
    height: i64,
    screens: &[ScreenRect],
) -> Option<ScreenRect> {
    let titlebar_height = height.min(TITLEBAR_PROBE_HEIGHT);
    let tb_left = x;
    let tb_right = x + width;
    let tb_top = y;
    let tb_bottom = y + titlebar_height;

    let mut best_screen = None;
    let mut best_area = -1i64;
    for &screen in screens {
        if y < screen.y - TITLEBAR_TOP_TOLERANCE {
            continue;
        }
        let overlap_x = tb_right.min(screen.x + screen.width) - tb_left.max(screen.x);
        let overlap_y = tb_bottom.min(screen.y + screen.height) - tb_top.max(screen.y);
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

/// Resolve safe startup window geometry against available display bounds.
pub fn resolve_restored_window_geometry(
    state: &DesktopWindowState,
    screens: &[ScreenRect],
) -> RestoredWindowGeometry {
    resolve_restored_window_geometry_with_limits(
        state,
        screens,
        DEFAULT_WINDOW_WIDTH,
        DEFAULT_WINDOW_HEIGHT,
        MIN_WINDOW_WIDTH,
        MIN_WINDOW_HEIGHT,
    )
}

pub fn resolve_restored_window_geometry_with_limits(
    state: &DesktopWindowState,
    screens: &[ScreenRect],
    default_width: i64,
    default_height: i64,
    min_width: i64,
    min_height: i64,
) -> RestoredWindowGeometry {
    let base_width = if state.width > 0 {
        state.width
    } else {
        default_width
    };
    let base_height = if state.height > 0 {
        state.height
    } else {
        default_height
    };
    let width = base_width.max(min_width);
    let height = base_height.max(min_height);

    if let Some(&primary) = screens.first() {
        if let (Some(x), Some(y)) = (state.x, state.y) {
            if let Some(matched) = match_visible_screen(x, y, width, height, screens) {
                return RestoredWindowGeometry {
                    width: clamp_dimension(width, min_width, Some(matched.width)),
                    height: clamp_dimension(height, min_height, Some(matched.height)),
                    x: Some(x),
                    y: Some(y),
                    maximized: state.maximized,
                };
            }
            let clamped_w = clamp_dimension(width, min_width, Some(primary.width));
            let clamped_h = clamp_dimension(height, min_height, Some(primary.height));
            let centered_x = primary.x + ((primary.width - clamped_w) / 2).max(0);
            let centered_y = primary.y + ((primary.height - clamped_h) / 2).max(0);
            return RestoredWindowGeometry {
                width: clamped_w,
                height: clamped_h,
                x: Some(centered_x),
                y: Some(centered_y),
                maximized: false,
            };
        }
        return RestoredWindowGeometry {
            width: clamp_dimension(width, min_width, Some(primary.width)),
            height: clamp_dimension(height, min_height, Some(primary.height)),
            x: None,
            y: None,
            maximized: state.maximized,
        };
    }

    if let (Some(x), Some(y)) = (state.x, state.y) {
        if x > MIN_VALID_COORDINATE
            && x < MAX_VALID_COORDINATE
            && y > MIN_VALID_COORDINATE
            && y < MAX_VALID_COORDINATE
        {
            return RestoredWindowGeometry {
                width,
                height,
                x: Some(x),
                y: Some(y),
                maximized: state.maximized,
            };
        }
    }

    let has_partial_or_invalid_coords = state.x.is_some() || state.y.is_some();
    RestoredWindowGeometry {
        width,
        height,
        x: None,
        y: None,
        maximized: if has_partial_or_invalid_coords {
            false
        } else {
            state.maximized
        },
    }
}

/// Thread-safe atomic JSON persistence for desktop window geometry and close behavior.
pub struct DesktopWindowStateStore {
    path: PathBuf,
    lock: Mutex<()>,
}

impl DesktopWindowStateStore {
    pub fn new(user_root: impl AsRef<Path>) -> Self {
        Self {
            path: user_root.as_ref().join(WINDOW_STATE_FILENAME),
            lock: Mutex::new(()),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> DesktopWindowState {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.load_unlocked()
    }

    pub fn save(&self, state: &DesktopWindowState) -> Result<DesktopWindowState, WindowStateError> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        self.save_unlocked(state)?;
        Ok(state.clone())
    }

    pub fn update_geometry(
        &self,
        width: Option<i64>,
        height: Option<i64>,
        x: Option<i64>,
        y: Option<i64>,
        maximized: Option<bool>,
    ) -> Result<DesktopWindowState, WindowStateError> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let current = self.load_unlocked();
        let next_maximized = maximized.unwrap_or(current.maximized);
        if next_maximized {
            let updated = DesktopWindowState {
                width: current.width,
                height: current.height,
                x: current.x,
                y: current.y,
                maximized: true,
                close_behavior: current.close_behavior,
            };
            self.save_unlocked(&updated)?;
            return Ok(updated);
        }

        if x.is_some_and(|v| v <= MIN_VALID_COORDINATE)
            || y.is_some_and(|v| v <= MIN_VALID_COORDINATE)
        {
            // Ignore Windows/desktop minimized offscreen geometry updates.
            return Ok(current);
        }

        let next_width = width.filter(|&v| v > 0).unwrap_or(current.width);
        let next_height = height.filter(|&v| v > 0).unwrap_or(current.height);
        let next_x = x.or(current.x);
        let next_y = y.or(current.y);

        let updated = DesktopWindowState {
            width: next_width,
            height: next_height,
            x: next_x,
            y: next_y,
            maximized: false,
            close_behavior: current.close_behavior,
        };
        self.save_unlocked(&updated)?;
        Ok(updated)
    }

    pub fn set_close_behavior(
        &self,
        behavior: &str,
    ) -> Result<DesktopWindowState, WindowStateError> {
        let validated = CloseBehavior::parse(behavior)
            .ok_or_else(|| WindowStateError::InvalidCloseBehavior(behavior.to_string()))?;
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let current = self.load_unlocked();
        let updated = DesktopWindowState {
            close_behavior: validated,
            ..current
        };
        self.save_unlocked(&updated)?;
        Ok(updated)
    }

    fn load_unlocked(&self) -> DesktopWindowState {
        let Ok(raw) = fs::read_to_string(&self.path) else {
            return DesktopWindowState::default();
        };
        let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&raw) else {
            return DesktopWindowState::default();
        };

        let width = coerce_positive_int(map.get("width"), DEFAULT_WINDOW_WIDTH);
        let height = coerce_positive_int(map.get("height"), DEFAULT_WINDOW_HEIGHT);
        let mut raw_x = coerce_coordinate(map.get("x"));
        let mut raw_y = coerce_coordinate(map.get("y"));
        if raw_x.is_none() || raw_y.is_none() {
            raw_x = None;
            raw_y = None;
        }
        let maximized = map
            .get("maximized")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let close_behavior = coerce_close_behavior(
            map.get("closeBehavior")
                .or_else(|| map.get("close_behavior")),
        );

        DesktopWindowState {
            width,
            height,
            x: raw_x,
            y: raw_y,
            maximized,
            close_behavior,
        }
    }

    fn save_unlocked(&self, state: &DesktopWindowState) -> Result<(), WindowStateError> {
        write_json_atomic(&self.path, ".desktop-window-", state)?;
        Ok(())
    }
}

pub(crate) fn write_json_atomic<T: Serialize>(
    target: &Path,
    temp_prefix: &str,
    value: &T,
) -> Result<(), std::io::Error> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let mut nonce = [0u8; 8];
    let _ = getrandom::getrandom(&mut nonce);
    let temp_path = parent.join(format!("{temp_prefix}{}.tmp", hex::encode(nonce)));

    let mut content = serde_json::to_vec_pretty(value)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    content.push(b'\n');

    let write_res = (|| -> std::io::Result<()> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&temp_path)?;
        file.write_all(&content)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp_path, target)?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    write_res
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn resolve_restored_window_geometry_preserves_visible_multi_monitor_bounds() {
        let screens = [
            ScreenRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            ScreenRect {
                x: 1920,
                y: 0,
                width: 1600,
                height: 900,
            },
        ];
        let state = DesktopWindowState {
            width: 1800,
            height: 1000,
            x: Some(2000),
            y: Some(-15),
            maximized: true,
            close_behavior: CloseBehavior::Ask,
        };
        assert_eq!(
            resolve_restored_window_geometry(&state, &screens),
            RestoredWindowGeometry {
                width: 1600,
                height: 900,
                x: Some(2000),
                y: Some(-15),
                maximized: true,
            }
        );
    }

    #[test]
    fn resolve_restored_window_geometry_falls_back_to_primary_when_offscreen() {
        let screens = [ScreenRect {
            x: 100,
            y: 50,
            width: 1440,
            height: 900,
        }];
        let disconnected = DesktopWindowState {
            width: 1200,
            height: 800,
            x: Some(2500),
            y: Some(100),
            maximized: true,
            close_behavior: CloseBehavior::Ask,
        };
        assert_eq!(
            resolve_restored_window_geometry(&disconnected, &screens),
            RestoredWindowGeometry {
                width: 1200,
                height: 800,
                x: Some(220),
                y: Some(100),
                maximized: false,
            }
        );

        let too_high = DesktopWindowState {
            width: 1000,
            height: 700,
            x: Some(200),
            y: Some(20),
            maximized: false,
            close_behavior: CloseBehavior::Ask,
        };
        let restored = resolve_restored_window_geometry(&too_high, &screens);
        assert!(!restored.maximized);
        assert_eq!(restored.x, Some(320));
    }

    #[test]
    fn resolve_restored_window_geometry_enforces_minimum_and_no_screen_limits() {
        let screens = [ScreenRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        }];
        let tiny = DesktopWindowState {
            width: 500,
            height: 400,
            x: None,
            y: None,
            maximized: false,
            close_behavior: CloseBehavior::Ask,
        };
        assert_eq!(
            resolve_restored_window_geometry(&tiny, &screens),
            RestoredWindowGeometry {
                width: MIN_WINDOW_WIDTH,
                height: MIN_WINDOW_HEIGHT,
                x: None,
                y: None,
                maximized: false,
            }
        );

        assert_eq!(
            resolve_restored_window_geometry(
                &DesktopWindowState {
                    width: 1100,
                    height: 720,
                    x: Some(150),
                    y: Some(120),
                    maximized: true,
                    close_behavior: CloseBehavior::Ask,
                },
                &[],
            ),
            RestoredWindowGeometry {
                width: 1100,
                height: 720,
                x: Some(150),
                y: Some(120),
                maximized: true,
            }
        );

        assert_eq!(
            resolve_restored_window_geometry(
                &DesktopWindowState {
                    width: 1100,
                    height: 720,
                    x: Some(-15_000),
                    y: Some(120),
                    maximized: true,
                    close_behavior: CloseBehavior::Ask,
                },
                &[],
            ),
            RestoredWindowGeometry {
                width: 1100,
                height: 720,
                x: None,
                y: None,
                maximized: false,
            }
        );
    }

    #[test]
    fn window_state_store_round_trips_and_recovers_from_corrupt_json() {
        let tmp = TempDir::new().expect("tempdir");
        let store = DesktopWindowStateStore::new(tmp.path());
        assert_eq!(store.path(), tmp.path().join(WINDOW_STATE_FILENAME));
        assert_eq!(store.load(), DesktopWindowState::default());

        fs::write(store.path(), "{corrupt").expect("write");
        assert_eq!(store.load(), DesktopWindowState::default());

        fs::write(store.path(), r#"["not-a-dict"]"#).expect("write");
        assert_eq!(store.load(), DesktopWindowState::default());

        fs::write(
            store.path(),
            r#"{"width":true,"height":-10,"x":-32000,"y":50,"maximized":"yes","closeBehavior":"invalid"}"#,
        )
        .expect("write");
        assert_eq!(store.load(), DesktopWindowState::default());

        store
            .update_geometry(Some(1360), Some(840), Some(180), Some(90), Some(false))
            .expect("save normal");
        let maximized = store
            .update_geometry(Some(1920), Some(1080), Some(0), Some(0), Some(true))
            .expect("save max");
        assert_eq!(
            maximized,
            DesktopWindowState {
                width: 1360,
                height: 840,
                x: Some(180),
                y: Some(90),
                maximized: true,
                close_behavior: CloseBehavior::Ask,
            }
        );

        store
            .update_geometry(None, None, None, None, Some(false))
            .expect("restore");
        let after_min = store
            .update_geometry(Some(160), Some(28), Some(-32_000), Some(-32_000), None)
            .expect("minimize");
        assert_eq!(after_min.width, 1360);
        assert_eq!(after_min.height, 840);
        assert_eq!(after_min.x, Some(180));
        assert_eq!(after_min.y, Some(90));

        let behavior = store
            .set_close_behavior("minimize_to_tray")
            .expect("set behavior");
        assert_eq!(behavior.close_behavior, CloseBehavior::MinimizeToTray);
        assert_eq!(store.load(), behavior);

        assert!(matches!(
            store.set_close_behavior("hide_forever"),
            Err(WindowStateError::InvalidCloseBehavior(_))
        ));
    }
}
