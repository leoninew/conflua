mod bounds;
mod debouncer;

use std::time::Duration;

pub const DEFAULT_WINDOW_WIDTH: u32 = 1200;
pub const DEFAULT_WINDOW_HEIGHT: u32 = 800;
pub const MIN_WINDOW_WIDTH: u32 = 900;
pub const MIN_WINDOW_HEIGHT: u32 = 600;
pub const MIN_VALID_COORDINATE: i32 = -10_000;
pub const MAX_VALID_COORDINATE: i32 = 30_000;
pub const GEOMETRY_DEBOUNCE: Duration = Duration::from_millis(300);

pub use bounds::{resolve_restored_geometry, ScreenRect, StoredGeometryInput};
pub use debouncer::{GeometrySnapshot, GeometryTracker};
