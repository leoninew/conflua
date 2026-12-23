use super::{
    DEFAULT_WINDOW_HEIGHT, DEFAULT_WINDOW_WIDTH, MAX_VALID_COORDINATE, MIN_VALID_COORDINATE,
    MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH,
};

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

#[cfg(test)]
mod tests {
    use super::*;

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
