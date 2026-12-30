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
    (ImageFormat::Gif, "gif", "image/gif"),
    (ImageFormat::WebP, "webp", "image/webp"),
];

fn is_valid_image_id(image_id: &str) -> bool {
    let Some(hex) = image_id.strip_prefix("img-") else {
        return false;
    };
    hex.len() == 32
        && hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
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
                "Use a PNG, JPEG, GIF or WebP image",
            ));
        };
        let Some((ext, mime)) = format_meta(format) else {
            return Err(DomainError::invalid_input(
                "image_invalid",
                "Use a PNG, JPEG, GIF or WebP image",
            ));
        };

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
            path: path.to_string_lossy().into_owned(),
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
                let clean_path = {
                    let raw = canonical.to_string_lossy();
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
                };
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
        assert_eq!(loaded.media_type, "image/png");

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
}
