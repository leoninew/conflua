use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::OnceLock;

use conflua_domain::markdown::{inline_images, rewrite_managed_images};
use conflua_runtimes::traits::DeliveryImage;
use conflua_storage::files::DEFAULT_MAX_IMAGE_BYTES;
use conflua_storage::LocalImageStore;
use regex::Regex;

fn markdown_image_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"!\[(?:\\[^\r\n]|[^\]\\\r\n])*\]\(([^)\r\n]+)\)").expect("valid md image regex")
    })
}

fn uri_scheme_or_drive_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z][A-Za-z0-9+.-]*:").expect("valid scheme regex"))
}

fn to_clean_posix_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    #[cfg(windows)]
    {
        let stripped = if let Some(rest) = raw.strip_prefix(r"\\?\") {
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
        };
        stripped.replace('\\', "/")
    }
    #[cfg(not(windows))]
    {
        raw.into_owned()
    }
}

fn extract_relative_image_destination(raw_inner: &str) -> Option<String> {
    let inner = raw_inner.trim();
    if inner.is_empty() {
        return None;
    }
    let dest = if let Some(rest) = inner.strip_prefix('<') {
        let close = rest.find('>')?;
        rest[..close].trim()
    } else {
        inner.split_whitespace().next()?
    };
    if dest.is_empty()
        || dest.starts_with('/')
        || dest.starts_with('\\')
        || uri_scheme_or_drive_regex().is_match(dest)
    {
        return None;
    }
    let cleaned = dest
        .split('#')
        .next()
        .unwrap_or("")
        .split('?')
        .next()
        .unwrap_or("");
    if cleaned.is_empty() {
        return None;
    }
    let decoded = percent_decode_utf8(cleaned);
    if decoded.is_empty()
        || decoded.starts_with('/')
        || decoded.starts_with('\\')
        || uri_scheme_or_drive_regex().is_match(&decoded)
    {
        return None;
    }
    Some(decoded)
}

fn percent_decode_utf8(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

/// Project managed `/api/channel/{cid}/image/{id}` URLs to clean local file paths and collect
/// deduplicated multimodal image attachments (managed uploads + sandboxed workspace raster images),
/// matching Python `ImageMessageText.text()` + `ImageMessageText.delivery_images()`.
pub(super) fn project_delivery_content_and_images(
    images_root: Option<&Path>,
    room_id: &str,
    channel_id: &str,
    content: &str,
    workspace_path: &str,
) -> (String, Vec<DeliveryImage>) {
    let mut local_paths: BTreeMap<String, String> = BTreeMap::new();
    let mut resolved: Vec<DeliveryImage> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut seen_paths: HashSet<String> = HashSet::new();

    if let Some(root) = images_root {
        if let Ok(store) =
            LocalImageStore::new(root, Some(channel_id.to_string()), DEFAULT_MAX_IMAGE_BYTES)
        {
            for reference in inline_images(content, channel_id) {
                if !seen_ids.insert(reference.id.clone()) {
                    continue;
                }
                if let Ok(image) = store.read(room_id, &reference.id) {
                    let posix = to_clean_posix_path(Path::new(&image.path));
                    let dedup_key = if cfg!(windows) {
                        posix.to_ascii_lowercase()
                    } else {
                        posix.clone()
                    };
                    local_paths.insert(reference.id, posix.clone());
                    if seen_paths.insert(dedup_key) {
                        resolved.push(DeliveryImage {
                            path: posix,
                            media_type: image.media_type,
                        });
                    }
                }
            }
        }
    }

    let ws_trimmed = workspace_path.trim();
    if !ws_trimmed.is_empty() {
        let spans = conflua_domain::markdown::code_spans(content);
        for caps in markdown_image_regex().captures_iter(content) {
            let Some(full) = caps.get(0) else {
                continue;
            };
            if spans
                .iter()
                .any(|&(s, e)| full.start() >= s && full.start() < e)
            {
                continue;
            }
            let Some(dest_match) = caps.get(1) else {
                continue;
            };
            let Some(relative) = extract_relative_image_destination(dest_match.as_str()) else {
                continue;
            };
            if conflua_workspace::path_policy::delivery_raster_image_media_type(&relative).is_none()
            {
                continue;
            }
            let Ok((_, target, _)) = conflua_workspace::path_policy::resolve_sandboxed_path(
                ws_trimmed, &relative, false, false,
            ) else {
                continue;
            };
            let Some(media_type) = target
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(conflua_workspace::path_policy::delivery_raster_image_media_type)
            else {
                continue;
            };
            let Ok(meta) = std::fs::metadata(&target) else {
                continue;
            };
            if !meta.is_file() || meta.len() > DEFAULT_MAX_IMAGE_BYTES as u64 {
                continue;
            }
            let posix = to_clean_posix_path(&target);
            let dedup_key = if cfg!(windows) {
                posix.to_ascii_lowercase()
            } else {
                posix.clone()
            };
            if seen_paths.insert(dedup_key) {
                resolved.push(DeliveryImage {
                    path: posix,
                    media_type: media_type.to_string(),
                });
            }
        }
    }

    let projected = if local_paths.is_empty() {
        content.to_string()
    } else {
        rewrite_managed_images(content, channel_id, &local_paths)
    };
    (projected, resolved)
}
