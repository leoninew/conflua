use std::io::Cursor;
use std::path::{Path, PathBuf};

use conflua_domain::domain_error::DomainError;
use conflua_domain::models::StoredImage;
use conflua_domain::tsid::is_tsid;
use image::{ImageFormat, ImageReader, Limits};

use super::random_hex_16;

pub const DEFAULT_MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;
const MAX_IMAGE_DIMENSION: u32 = 16_384;
const MAX_DECODED_BYTES: u64 = 128 * 1024 * 1024;

const FORMAT_TABLE: &[(ImageFormat, &str, &str)] = &[
    (ImageFormat::Png, "png", "image/png"),
    (ImageFormat::Jpeg, "jpg", "image/jpeg"),
    (ImageFormat::WebP, "webp", "image/webp"),
];

/// Detect APNG by scanning PNG chunks for an `acTL` (animation control) chunk.
fn is_animated_png(content: &[u8]) -> bool {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if content.len() < 8 || &content[..8] != PNG_SIG {
        return false;
    }
    let mut offset = 8usize;
    while offset + 12 <= content.len() {
        let len = u32::from_be_bytes([
            content[offset],
            content[offset + 1],
            content[offset + 2],
            content[offset + 3],
        ]) as usize;
        let chunk_type = &content[offset + 4..offset + 8];
        if chunk_type == b"acTL" {
            return true;
        }
        if chunk_type == b"IEND" {
            break;
        }
        let Some(next) = offset.checked_add(12).and_then(|v| v.checked_add(len)) else {
            break;
        };
        offset = next;
    }
    false
}

/// Detect animated WebP by inspecting RIFF/WEBP chunks for `VP8X` animation bit (`0x02`) or `ANIM`/`ANMF`.
fn is_animated_webp(content: &[u8]) -> bool {
    if content.len() < 12 || &content[..4] != b"RIFF" || &content[8..12] != b"WEBP" {
        return false;
    }
    let mut offset = 12usize;
    while offset + 8 <= content.len() {
        let fourcc = &content[offset..offset + 4];
        let chunk_size = u32::from_le_bytes([
            content[offset + 4],
            content[offset + 5],
            content[offset + 6],
            content[offset + 7],
        ]) as usize;
        let payload_start = offset + 8;
        if fourcc == b"ANIM" || fourcc == b"ANMF" {
            return true;
        }
        if fourcc == b"VP8X" && chunk_size >= 4 && payload_start < content.len() {
            // Bit 1 (0x02) of VP8X flags marks an animated WebP container.
            if (content[payload_start] & 0x02) != 0 {
                return true;
            }
        }
        let padded = chunk_size.saturating_add(chunk_size & 1);
        let Some(next) = payload_start.checked_add(padded) else {
            break;
        };
        offset = next;
    }
    false
}

fn is_valid_image_id(image_id: &str) -> bool {
    let Some(hex) = image_id.strip_prefix("img-") else {
        return false;
    };
    hex.len() == 32
        && hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn strip_windows_verbatim_prefix(path: &Path) -> String {
    let raw = path.to_string_lossy();
    #[cfg(windows)]
    {
        if let Some(rest) = raw.strip_prefix(r"\\?\") {
            if rest
                .as_bytes()
                .get(..4)
                .is_some_and(|p| p.eq_ignore_ascii_case(br"UNC\"))
            {
                format!(r"\\{}", &rest[4..])
            } else {
                rest.to_string()
            }
        } else {
            raw.into_owned()
        }
    }
    #[cfg(not(windows))]
    {
        raw.into_owned()
    }
}

fn format_clean_path(path: &Path) -> String {
    let resolved = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    strip_windows_verbatim_prefix(&resolved)
}

fn format_meta(format: ImageFormat) -> Option<(&'static str, &'static str)> {
    FORMAT_TABLE
        .iter()
        .find(|(f, _, _)| *f == format)
        .map(|(_, ext, mime)| (*ext, *mime))
}

/// Safe local image store scoped to `<root>/<room_id>/channels/<channel_id>/images/`.
/// Validates real PNG/JPEG/GIF/WebP magic & decoding via the `image` crate,
/// enforces byte and dimension limits, and blocks path traversal.
#[derive(Debug, Clone)]
pub struct LocalImageStore {
    root: PathBuf,
    channel_id: Option<String>,
    max_bytes: usize,
}

impl LocalImageStore {
    pub fn new(
        root: impl Into<PathBuf>,
        channel_id: Option<String>,
        max_bytes: usize,
    ) -> Result<Self, DomainError> {
        if let Some(cid) = &channel_id {
            if !is_tsid(cid) {
                return Err(DomainError::not_found("channel_not_found", "频道不存在"));
            }
        }
        Ok(Self {
            root: root.into(),
            channel_id,
            max_bytes,
        })
    }

    pub fn for_channel(&self, channel_id: impl Into<String>) -> Result<Self, DomainError> {
        Self::new(self.root.clone(), Some(channel_id.into()), self.max_bytes)
    }

    fn channel_dir(&self, room_id: &str) -> Result<PathBuf, DomainError> {
        if !is_tsid(room_id) {
            return Err(DomainError::not_found("room_not_found", "Room not found"));
        }
        let cid = self.channel_id.as_deref().ok_or_else(|| {
            DomainError::internal(
                "image_store_misconfigured",
                "Image storage requires an explicit channel",
            )
        })?;
        if !is_tsid(cid) {
            return Err(DomainError::not_found("channel_not_found", "频道不存在"));
        }
        Ok(self
            .root
            .join(room_id)
            .join("channels")
            .join(cid)
            .join("images"))
    }

    pub fn validate_image_bytes(
        &self,
        content: &[u8],
    ) -> Result<(&'static str, &'static str), DomainError> {
        if content.is_empty() {
            return Err(DomainError::invalid_input(
                "image_invalid",
                "Empty image content",
            ));
        }
        if content.len() > self.max_bytes {
            return Err(DomainError::invalid_input(
                "image_too_large",
                "Image exceeds the size limit",
            ));
        }

        let guessed = ImageReader::new(Cursor::new(content))
            .with_guessed_format()
            .map_err(|_| DomainError::invalid_input("image_invalid", "Invalid image content"))?;
        let Some(format) = guessed.format() else {
            return Err(DomainError::invalid_input(
                "image_invalid",
                "Use a PNG, JPEG or WebP image",
            ));
        };
        let Some((ext, mime)) = format_meta(format) else {
            return Err(DomainError::invalid_input(
                "image_invalid",
                "Use a PNG, JPEG or WebP image",
            ));
        };
        if (format == ImageFormat::Png && is_animated_png(content))
            || (format == ImageFormat::WebP && is_animated_webp(content))
        {
            return Err(DomainError::invalid_input(
                "image_invalid",
                "Use a PNG, JPEG or WebP image",
            ));
        }

        let mut limits = Limits::default();
        limits.max_image_width = Some(MAX_IMAGE_DIMENSION);
        limits.max_image_height = Some(MAX_IMAGE_DIMENSION);
        limits.max_alloc = Some(MAX_DECODED_BYTES);

        let mut reader = ImageReader::new(Cursor::new(content));
        reader.set_format(format);
        reader.limits(limits);
        let decoded = reader
            .decode()
            .map_err(|_| DomainError::invalid_input("image_invalid", "Invalid image content"))?;
        if decoded.width() == 0 || decoded.height() == 0 {
            return Err(DomainError::invalid_input(
                "image_invalid",
                "Invalid image dimensions",
            ));
        }
        Ok((ext, mime))
    }

    pub fn save(&self, room_id: &str, content: &[u8]) -> Result<StoredImage, DomainError> {
        let (ext, media_type) = self.validate_image_bytes(content)?;
        let dir = self.channel_dir(room_id)?;
        std::fs::create_dir_all(&dir).map_err(|err| {
            DomainError::unavailable(
                "image_save_failed",
                format!("Unable to create image directory: {err}"),
            )
        })?;
        let image_id = format!("img-{}", random_hex_16());
        let path = dir.join(format!("{image_id}.{ext}"));
        std::fs::write(&path, content).map_err(|err| {
            DomainError::unavailable("image_save_failed", format!("Unable to save image: {err}"))
        })?;
        Ok(StoredImage {
            id: image_id,
            path: format_clean_path(&path),
            media_type: media_type.to_string(),
            size_bytes: content.len(),
        })
    }

    pub fn read(&self, room_id: &str, image_id: &str) -> Result<StoredImage, DomainError> {
        let dir = self.channel_dir(room_id)?;
        if !is_valid_image_id(image_id) {
            return Err(DomainError::not_found("image_not_found", "Image not found"));
        }
        let canonical_dir = std::fs::canonicalize(&dir)
            .map_err(|_| DomainError::not_found("image_not_found", "Image not found"))?;
        for (_, ext, media_type) in FORMAT_TABLE {
            let candidate = dir.join(format!("{image_id}.{ext}"));
            if candidate.is_file() {
                let canonical = std::fs::canonicalize(&candidate)
                    .map_err(|_| DomainError::not_found("image_not_found", "Image not found"))?;
                if !canonical.starts_with(&canonical_dir) {
                    return Err(DomainError::not_found("image_not_found", "Image not found"));
                }
                let size_bytes = std::fs::metadata(&canonical)
                    .map(|m| m.len() as usize)
                    .unwrap_or(0);
                let clean_path = strip_windows_verbatim_prefix(&canonical);
                return Ok(StoredImage {
                    id: image_id.to_string(),
                    path: clean_path,
                    media_type: (*media_type).to_string(),
                    size_bytes,
                });
            }
        }
        Err(DomainError::not_found("image_not_found", "Image not found"))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgba};

    fn make_png(w: u32, h: u32) -> Vec<u8> {
        let img: ImageBuffer<Rgba<u8>, Vec<u8>> =
            ImageBuffer::from_pixel(w, h, Rgba([10, 20, 30, 255]));
        let mut buf = Cursor::new(Vec::new());
        img.write_to(&mut buf, ImageFormat::Png).unwrap();
        buf.into_inner()
    }

    #[test]
    fn saves_reads_and_validates_images_and_blocks_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let room_id = "0SNR3A7P40EW8";
        let chan_id = "0SNR3A7P40EW9";
        let store = LocalImageStore::new(dir.path(), Some(chan_id.into()), 1024 * 1024).unwrap();

        let png = make_png(4, 4);
        let saved = store.save(room_id, &png).unwrap();
        assert_eq!(saved.media_type, "image/png");
        assert_eq!(saved.size_bytes, png.len());

        let loaded = store.read(room_id, &saved.id).unwrap();
        assert_eq!(loaded.id, saved.id);
        assert_eq!(loaded.path, saved.path);
        assert_eq!(loaded.media_type, "image/png");

        // Non-canonical root (e.g. `..`, Windows 8.3 short paths, macOS `/var` symlink)
        // must still produce identical clean paths from save() and read().
        let sub = dir.path().join("nested");
        std::fs::create_dir_all(&sub).unwrap();
        let non_canonical_root = sub.join("..");
        let non_canonical_store =
            LocalImageStore::new(non_canonical_root, Some(chan_id.into()), 1024 * 1024).unwrap();
        let saved_nc = non_canonical_store.save(room_id, &png).unwrap();
        let loaded_nc = non_canonical_store.read(room_id, &saved_nc.id).unwrap();
        assert_eq!(loaded_nc.path, saved_nc.path);
        assert!(!saved_nc.path.contains(".."));
        assert!(!saved_nc.path.starts_with(r"\\?\"));

        // Reject invalid payloads
        assert_eq!(store.save(room_id, b"").unwrap_err().code, "image_invalid");
        assert_eq!(
            store
                .save(room_id, b"not an image at all")
                .unwrap_err()
                .code,
            "image_invalid"
        );

        // Enforce byte limit
        let tiny = LocalImageStore::new(dir.path(), Some(chan_id.into()), 10).unwrap();
        assert_eq!(
            tiny.save(room_id, &png).unwrap_err().code,
            "image_too_large"
        );

        // Block path traversal on room_id, channel_id, and image_id
        assert_eq!(
            store.save("../escape", &png).unwrap_err().code,
            "room_not_found"
        );
        assert_eq!(
            LocalImageStore::new(dir.path(), Some("../escape".into()), 1024)
                .unwrap_err()
                .code,
            "channel_not_found"
        );
        assert_eq!(
            store.read(room_id, "../../etc/passwd").unwrap_err().code,
            "image_not_found"
        );
    }

    #[test]
    fn rejects_gif_apng_and_animated_webp_images() {
        let dir = tempfile::tempdir().unwrap();
        let room_id = "0SNR3A7P40EW8";
        let chan_id = "0SNR3A7P40EW9";
        let store = LocalImageStore::new(dir.path(), Some(chan_id.into()), 1024 * 1024).unwrap();

        // 1. Valid 1x1 GIF must be rejected (only static PNG/JPEG/WebP allowed).
        let img: ImageBuffer<Rgba<u8>, Vec<u8>> =
            ImageBuffer::from_pixel(2, 2, Rgba([10, 20, 30, 255]));
        let mut gif_buf = Cursor::new(Vec::new());
        img.write_to(&mut gif_buf, ImageFormat::Gif).unwrap();
        assert_eq!(
            store.save(room_id, &gif_buf.into_inner()).unwrap_err().code,
            "image_invalid"
        );

        // 2. APNG with `acTL` chunk must be rejected.
        let png = make_png(2, 2);
        // Insert an 8-byte `acTL` chunk right after IHDR (offset 8 + 4+4+13+4 = 33).
        let mut apng = Vec::new();
        apng.extend_from_slice(&png[..33]);
        apng.extend_from_slice(&8u32.to_be_bytes());
        apng.extend_from_slice(b"acTL");
        apng.extend_from_slice(&2u32.to_be_bytes()); // num_frames
        apng.extend_from_slice(&0u32.to_be_bytes()); // num_plays
        apng.extend_from_slice(&0u32.to_be_bytes()); // dummy crc (rejected before full decode)
        apng.extend_from_slice(&png[33..]);
        assert!(is_animated_png(&apng));
        assert_eq!(
            store.save(room_id, &apng).unwrap_err().code,
            "image_invalid"
        );

        // 3. Static WebP accepted; animated WebP (VP8X animation bit / ANIM chunk) rejected.
        let mut webp_buf = Cursor::new(Vec::new());
        img.write_to(&mut webp_buf, ImageFormat::WebP).unwrap();
        let static_webp = webp_buf.into_inner();
        assert!(!is_animated_webp(&static_webp));
        let saved_webp = store.save(room_id, &static_webp).unwrap();
        assert_eq!(saved_webp.media_type, "image/webp");

        let mut anim_webp = Vec::new();
        anim_webp.extend_from_slice(b"RIFF");
        anim_webp.extend_from_slice(&30u32.to_le_bytes());
        anim_webp.extend_from_slice(b"WEBP");
        anim_webp.extend_from_slice(b"VP8X");
        anim_webp.extend_from_slice(&10u32.to_le_bytes());
        anim_webp.extend_from_slice(&[0x02, 0, 0, 0, 1, 0, 0, 1, 0, 0]);
        assert!(is_animated_webp(&anim_webp));
        assert_eq!(
            store.save(room_id, &anim_webp).unwrap_err().code,
            "image_invalid"
        );
    }
}
