use crate::messages::{native_message, ResolvedLanguage};
use image::codecs::png::PngEncoder;
use image::imageops::FilterType;
use image::{ColorType, ImageEncoder, Rgba, RgbaImage};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;
use tracing::warn;

pub const TRAY_TOOLTIP_MAX_LENGTH: usize = 63;
const TRAY_ICON_SIZE: u32 = 64;
const MAX_TRAY_PNG_CACHE_ENTRIES: usize = 64;
const FALLBACK_BG_RGBA: [u8; 4] = [37, 99, 235, 255];
const FALLBACK_RING_RGBA: [u8; 4] = [255, 255, 255, 235];
const UNREAD_RING_RGBA: [u8; 4] = [255, 255, 255, 255];
const UNREAD_DOT_RGBA: [u8; 4] = [249, 115, 22, 255];

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct TrayIconCacheKey {
    icon_path: Option<PathBuf>,
    mtime_nanos: u128,
    file_len: u64,
    size: u32,
    unread: bool,
}

fn tray_png_cache() -> &'static Mutex<HashMap<TrayIconCacheKey, Vec<u8>>> {
    static CACHE: OnceLock<Mutex<HashMap<TrayIconCacheKey, Vec<u8>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn icon_cache_key(base_icon_path: Option<&Path>, size: u32, unread: bool) -> TrayIconCacheKey {
    let resolved = base_icon_path.filter(|p| p.is_file());
    let (mtime_nanos, file_len) = resolved
        .and_then(|p| std::fs::metadata(p).ok())
        .map(|meta| {
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t: SystemTime| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            (mtime, meta.len())
        })
        .unwrap_or((0, 0));
    TrayIconCacheKey {
        icon_path: resolved.map(Path::to_path_buf),
        mtime_nanos,
        file_len,
        size,
        unread,
    }
}

#[derive(Debug, Error)]
pub enum TrayError {
    #[error("Failed to encode tray icon PNG: {0}")]
    Image(#[from] image::ImageError),
}

pub trait DesktopTrayController: Send + Sync {
    fn available(&self) -> bool;
    fn set_unread(&self, has_unread: bool, unread_channel_count: usize);
    fn stop(&self);
}

#[derive(Debug, Default)]
pub struct NullTrayController;

impl DesktopTrayController for NullTrayController {
    fn available(&self) -> bool {
        false
    }

    fn set_unread(&self, _has_unread: bool, _unread_channel_count: usize) {}

    fn stop(&self) {}
}

/// Build a localized tray tooltip truncated to the 63-char limit.
pub fn format_tray_tooltip(
    language: ResolvedLanguage,
    has_unread: bool,
    unread_channel_count: usize,
) -> String {
    let text = if !has_unread {
        native_message(language, "trayTooltip").to_string()
    } else if unread_channel_count > 0 {
        native_message(language, "trayTooltipUnreadCount")
            .replace("{count}", &unread_channel_count.to_string())
    } else {
        native_message(language, "trayTooltipUnread").to_string()
    };
    let char_count = text.chars().count();
    if char_count <= TRAY_TOOLTIP_MAX_LENGTH {
        text
    } else {
        let mut truncated: String = text.chars().take(TRAY_TOOLTIP_MAX_LENGTH - 3).collect();
        truncated.push_str("...");
        truncated
    }
}

/// Resolve the preferred platform tray icon file under `<resources>/assets/`.
pub fn resolve_tray_icon_path(resources: &Path, platform: Option<&str>) -> Option<PathBuf> {
    let target = platform.unwrap_or(std::env::consts::OS);
    let candidates: &[&str] = if target == "macos" || target == "darwin" {
        &["conflua-macos.png", "conflua.png", "conflua.ico"]
    } else {
        &["conflua.png", "conflua-macos.png", "conflua.ico"]
    };
    for filename in candidates {
        let candidate = resources.join("assets").join(filename);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn blend_pixel(dst: &mut Rgba<u8>, src: [u8; 4], coverage: f32) {
    let cov = coverage.clamp(0.0, 1.0);
    if cov <= 0.0 {
        return;
    }
    let sa = (src[3] as f32 / 255.0) * cov;
    let da = dst[3] as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    if out_a <= 0.0 {
        *dst = Rgba([0, 0, 0, 0]);
        return;
    }
    for c in 0..3 {
        let sc = src[c] as f32 / 255.0;
        let dc = dst[c] as f32 / 255.0;
        let out_c = (sc * sa + dc * da * (1.0 - sa)) / out_a;
        dst[c] = (out_c.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    dst[3] = (out_a.clamp(0.0, 1.0) * 255.0).round() as u8;
}

/// Signed distance to a rounded rectangle centered at `(cx, cy)` with half-size `(hx, hy)`.
fn rounded_rect_sdf(px: f32, py: f32, left: f32, top: f32, right: f32, bottom: f32, r: f32) -> f32 {
    let cx = (left + right) * 0.5;
    let cy = (top + bottom) * 0.5;
    let hx = (right - left) * 0.5;
    let hy = (bottom - top) * 0.5;
    let qx = (px - cx).abs() - (hx - r);
    let qy = (py - cy).abs() - (hy - r);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let inside = qx.max(qy).min(0.0);
    outside + inside - r
}

fn fill_circle_aa(
    img: &mut RgbaImage,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    color: [u8; 4],
) {
    let cx = (left + right) * 0.5;
    let cy = (top + bottom) * 0.5;
    let rx = (right - left) * 0.5;
    let ry = (bottom - top) * 0.5;
    let radius = rx.min(ry);
    let x0 = (left.floor() as i32 - 1).max(0) as u32;
    let y0 = (top.floor() as i32 - 1).max(0) as u32;
    let x1 = (right.ceil() as i32 + 1).min(img.width() as i32 - 1) as u32;
    let y1 = (bottom.ceil() as i32 + 1).min(img.height() as i32 - 1) as u32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let dist = (dx * dx + dy * dy).sqrt() - radius;
            let coverage = (0.5 - dist).clamp(0.0, 1.0);
            if coverage > 0.0 {
                blend_pixel(img.get_pixel_mut(x, y), color, coverage);
            }
        }
    }
}

fn build_fallback_icon(size: u32) -> RgbaImage {
    let mut img = RgbaImage::from_pixel(size, size, Rgba([0, 0, 0, 0]));
    let margin = (size / 16).max(2) as f32;
    let max_coord = (size - 1) as f32 - margin;
    let radius = (size / 4).max(6) as f32;

    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let sdf = rounded_rect_sdf(
                px,
                py,
                margin,
                margin,
                max_coord + 1.0,
                max_coord + 1.0,
                radius,
            );
            let cov = (0.5 - sdf).clamp(0.0, 1.0);
            if cov > 0.0 {
                blend_pixel(img.get_pixel_mut(x, y), FALLBACK_BG_RGBA, cov);
            }
        }
    }

    let inset = (size / 4) as f32;
    let outer_r = (size as f32 - inset * 2.0) * 0.5;
    let ring_w = (size / 12).max(2) as f32;
    let inner_r = (outer_r - ring_w).max(0.0);
    let cx = size as f32 * 0.5;
    let cy = size as f32 * 0.5;
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let d = (dx * dx + dy * dy).sqrt();
            let cov_outer = (0.5 - (d - outer_r)).clamp(0.0, 1.0);
            let cov_inner = (0.5 - (inner_r - d)).clamp(0.0, 1.0);
            let ring_cov = (cov_outer - cov_inner).clamp(0.0, 1.0);
            if ring_cov > 0.0 {
                blend_pixel(img.get_pixel_mut(x, y), FALLBACK_RING_RGBA, ring_cov);
            }
        }
    }
    img
}

/// Render a 64x64 RGBA PNG tray icon with an optional unread orange dot indicator.
/// Results are cached in-memory by `(icon_path, mtime, len, size, unread)` to avoid repeated
/// disk I/O, Lanczos3 resizing, and PNG encoding.
pub fn render_tray_icon_png(
    base_icon_path: Option<&Path>,
    unread: bool,
) -> Result<Vec<u8>, TrayError> {
    let cache_key = icon_cache_key(base_icon_path, TRAY_ICON_SIZE, unread);
    if let Ok(cache) = tray_png_cache().lock() {
        if let Some(cached) = cache.get(&cache_key) {
            return Ok(cached.clone());
        }
    }

    let mut canvas = base_icon_path
        .filter(|p| p.is_file())
        .and_then(|path| match image::open(path) {
            Ok(loaded) => Some(
                loaded
                    .resize_exact(TRAY_ICON_SIZE, TRAY_ICON_SIZE, FilterType::Lanczos3)
                    .to_rgba8(),
            ),
            Err(err) => {
                warn!(
                    "Unable to load tray base icon {}: {err}; using fallback",
                    path.display()
                );
                None
            }
        })
        .unwrap_or_else(|| build_fallback_icon(TRAY_ICON_SIZE));

    if unread {
        fill_circle_aa(&mut canvas, 38.0, 38.0, 62.0, 62.0, UNREAD_RING_RGBA);
        fill_circle_aa(&mut canvas, 40.0, 40.0, 60.0, 60.0, UNREAD_DOT_RGBA);
    }

    let mut out = Vec::new();
    let encoder = PngEncoder::new(&mut out);
    encoder.write_image(
        canvas.as_raw(),
        TRAY_ICON_SIZE,
        TRAY_ICON_SIZE,
        ColorType::Rgba8.into(),
    )?;

    if let Ok(mut cache) = tray_png_cache().lock() {
        if cache.len() >= MAX_TRAY_PNG_CACHE_ENTRIES && !cache.contains_key(&cache_key) {
            cache.clear();
        }
        cache.insert(cache_key, out.clone());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn resolves_platform_preferred_tray_icon() {
        let tmp = TempDir::new().expect("tempdir");
        assert!(resolve_tray_icon_path(tmp.path(), Some("darwin")).is_none());

        let assets = tmp.path().join("assets");
        std::fs::create_dir_all(&assets).expect("mkdir");
        let default_icon = assets.join("conflua.png");
        let macos_icon = assets.join("conflua-macos.png");
        std::fs::write(&default_icon, b"default").expect("write");
        std::fs::write(&macos_icon, b"macos").expect("write");

        assert_eq!(
            resolve_tray_icon_path(tmp.path(), Some("darwin")),
            Some(macos_icon)
        );
        assert_eq!(
            resolve_tray_icon_path(tmp.path(), Some("windows")),
            Some(default_icon.clone())
        );
        assert_eq!(
            resolve_tray_icon_path(tmp.path(), Some("linux")),
            Some(default_icon)
        );
    }

    #[test]
    fn renders_valid_png_with_distinct_unread_badge() {
        let normal = render_tray_icon_png(None, false).expect("normal png");
        let unread = render_tray_icon_png(None, true).expect("unread png");

        assert!(normal.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(unread.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_ne!(normal, unread);

        let decoded_normal = image::load_from_memory(&normal)
            .expect("decode normal")
            .to_rgba8();
        let decoded_unread = image::load_from_memory(&unread)
            .expect("decode unread")
            .to_rgba8();
        assert_eq!(decoded_normal.dimensions(), (64, 64));
        assert_eq!(decoded_unread.dimensions(), (64, 64));
        // Center of unread orange dot at (50, 50)
        assert_eq!(decoded_unread.get_pixel(50, 50).0, UNREAD_DOT_RGBA);
    }

    #[test]
    fn tooltip_respects_localization_and_max_length() {
        assert_eq!(
            format_tray_tooltip(ResolvedLanguage::ZhCn, false, 0),
            "Conflua"
        );
        assert_eq!(
            format_tray_tooltip(ResolvedLanguage::En, true, 3),
            "Conflua - 3 channels with unread messages"
        );
        assert!(format_tray_tooltip(ResolvedLanguage::En, true, 0).contains("Unread"));
    }

    #[test]
    fn tray_icon_cache_reuses_encoded_png_and_invalidates_on_file_update() {
        let tmp = TempDir::new().expect("tempdir");
        let icon_path = tmp.path().join("custom-tray.png");

        let img1 = RgbaImage::from_pixel(32, 32, Rgba([10, 20, 30, 255]));
        img1.save(&icon_path).expect("save img1");

        let rendered1 = render_tray_icon_png(Some(&icon_path), false).expect("render 1");
        let rendered1_cached = render_tray_icon_png(Some(&icon_path), false).expect("render 1 hit");
        assert_eq!(rendered1, rendered1_cached);

        // Overwrite with a larger / differently colored image so file_len changes cleanly.
        let mut img2 = RgbaImage::from_pixel(64, 64, Rgba([200, 50, 40, 255]));
        for y in 0..64 {
            for x in 0..64 {
                img2.put_pixel(x, y, Rgba([(x * 4) as u8, (y * 4) as u8, 128, 255]));
            }
        }
        img2.save(&icon_path).expect("save img2");

        let rendered2 = render_tray_icon_png(Some(&icon_path), false).expect("render 2");
        assert_ne!(rendered1, rendered2);
    }
}
