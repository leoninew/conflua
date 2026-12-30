use std::collections::BTreeMap;
use std::sync::OnceLock;

use regex::Regex;

/// Located managed inline image reference inside Markdown message content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineImage {
    pub start: usize,
    pub end: usize,
    pub id: String,
}

/// Located inline `[label](skill:<id>)` reference inside Markdown message content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineSkill {
    pub start: usize,
    pub end: usize,
    pub id: String,
}

fn fence_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^ {0,3}(?:> ?)*(`{3,}|~{3,})([^\r\n]*)").expect("valid fence regex")
    })
}

fn managed_image_at_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^!\[(?:\\[^\r\n]|[^\]\\\r\n])*\]\((/api/channel/([0-7][0-9A-HJKMNP-TV-Z]{12})/image/(img-[a-f0-9]{32}))\)",
        )
        .expect("valid managed image regex")
    })
}

fn external_image_at_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^!\[(?:\\[^\r\n]|[^\]\\\r\n])*\]\((https?://[^)\s\r\n]+)\)")
            .expect("valid ext regex")
    })
}

fn skill_link_at_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^\[((?:\\[^\r\n]|[^\]\\\r\n])*)\]\(skill:([A-Za-z0-9_][A-Za-z0-9_.@-]{0,255})\)",
        )
        .expect("valid skill link regex")
    })
}

/// Return whether `id` satisfies the shared `CapabilityReference.id` contract:
/// `^[A-Za-z0-9_][A-Za-z0-9_.@-]{0,255}$` (no colons or whitespace).
pub fn is_valid_capability_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.is_empty() || bytes.len() > 256 {
        return false;
    }
    let first = bytes[0];
    if !(first.is_ascii_alphanumeric() || first == b'_') {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'@' | b'-'))
}

/// Walk Markdown text skipping fenced code blocks (0-3 space indent, optional blockquote `> `,
/// 3+ `` ` `` or `~`, valid closing fence), 4-space/tab indented code blocks, backslash escapes,
/// and exact-length inline backtick spans, invoking `visitor` at each non-code byte offset.
///
/// Mirrors `src/conflua/domain/rooms/markdown.py::inline_matches`.
/// If `visitor(index)` returns `Some(next_index)`, scanning advances directly to `next_index`.
pub fn scan_inline_markdown<F>(content: &str, mut visitor: F)
where
    F: FnMut(usize) -> Option<usize>,
{
    let bytes = content.as_bytes();
    let len = content.len();
    let mut fence: Option<(u8, usize)> = None;
    let mut index = 0usize;

    while index < len {
        if index == 0 || bytes[index - 1] == b'\n' {
            let line_end = content[index..]
                .find('\n')
                .map(|rel| index + rel + 1)
                .unwrap_or(len);
            let line = &content[index..line_end];
            let marker = fence_regex().captures(line);
            if let Some((fence_char, fence_len)) = fence {
                if let Some(caps) = marker {
                    let run = caps.get(1).map_or("", |m| m.as_str());
                    let rest = caps.get(2).map_or("", |m| m.as_str());
                    if run.as_bytes().first().copied() == Some(fence_char)
                        && run.len() >= fence_len
                        && rest.trim().is_empty()
                    {
                        fence = None;
                    }
                }
                index = line_end;
                continue;
            }
            if let Some(caps) = marker {
                let run = caps.get(1).map_or("", |m| m.as_str());
                let rest = caps.get(2).map_or("", |m| m.as_str());
                let marker_char = run.as_bytes()[0];
                if marker_char != b'`' || !rest.contains('`') {
                    fence = Some((marker_char, run.len()));
                    index = line_end;
                    continue;
                }
            }
            if line.starts_with("    ") || line.starts_with('\t') {
                index = line_end;
                continue;
            }
        }

        let b = bytes[index];
        if b == b'\\' {
            let next_len = content[index + 1..]
                .chars()
                .next()
                .map_or(0, char::len_utf8);
            index += 1 + next_len;
            continue;
        }
        if b == b'`' {
            let mut run_end = index + 1;
            while run_end < len && bytes[run_end] == b'`' {
                run_end += 1;
            }
            let run = &content[index..run_end];
            let mut search_from = run_end;
            let mut closed_at = None;
            while let Some(rel) = content[search_from..].find(run) {
                let close = search_from + rel;
                let after = close + run.len();
                let preceded_by_tick = close > 0 && bytes[close - 1] == b'`';
                let followed_by_tick = after < len && bytes[after] == b'`';
                if !preceded_by_tick && !followed_by_tick {
                    closed_at = Some(after);
                    break;
                }
                search_from = after;
            }
            index = closed_at.unwrap_or(run_end);
            continue;
        }

        if let Some(next_idx) = visitor(index) {
            debug_assert!(next_idx > index);
            index = next_idx;
            continue;
        }

        let step = content[index..].chars().next().map_or(1, char::len_utf8);
        index += step;
    }
}

/// Find fenced/indented code-block and inline-code byte ranges inside Markdown text.
pub fn code_spans(content: &str) -> Vec<(usize, usize)> {
    let bytes = content.as_bytes();
    let len = content.len();
    let mut spans = Vec::new();
    let mut fence: Option<(u8, usize, usize)> = None;
    let mut index = 0usize;

    while index < len {
        if index == 0 || bytes[index - 1] == b'\n' {
            let line_end = content[index..]
                .find('\n')
                .map(|rel| index + rel + 1)
                .unwrap_or(len);
            let line = &content[index..line_end];
            let marker = fence_regex().captures(line);
            if let Some((fence_char, fence_len, start)) = fence {
                if let Some(caps) = marker {
                    let run = caps.get(1).map_or("", |m| m.as_str());
                    let rest = caps.get(2).map_or("", |m| m.as_str());
                    if run.as_bytes().first().copied() == Some(fence_char)
                        && run.len() >= fence_len
                        && rest.trim().is_empty()
                    {
                        spans.push((start, line_end));
                        fence = None;
                    }
                }
                index = line_end;
                continue;
            }
            if let Some(caps) = marker {
                let run = caps.get(1).map_or("", |m| m.as_str());
                let rest = caps.get(2).map_or("", |m| m.as_str());
                let marker_char = run.as_bytes()[0];
                if marker_char != b'`' || !rest.contains('`') {
                    fence = Some((marker_char, run.len(), index));
                    index = line_end;
                    continue;
                }
            }
            if line.starts_with("    ") || line.starts_with('\t') {
                spans.push((index, line_end));
                index = line_end;
                continue;
            }
        }

        let b = bytes[index];
        if b == b'\\' {
            let next_len = content[index + 1..]
                .chars()
                .next()
                .map_or(0, char::len_utf8);
            index += 1 + next_len;
            continue;
        }
        if b == b'`' {
            let start = index;
            let mut run_end = index + 1;
            while run_end < len && bytes[run_end] == b'`' {
                run_end += 1;
            }
            let run = &content[index..run_end];
            let mut search_from = run_end;
            let mut closed_at = None;
            while let Some(rel) = content[search_from..].find(run) {
                let close = search_from + rel;
                let after = close + run.len();
                let preceded_by_tick = close > 0 && bytes[close - 1] == b'`';
                let followed_by_tick = after < len && bytes[after] == b'`';
                if !preceded_by_tick && !followed_by_tick {
                    closed_at = Some(after);
                    break;
                }
                search_from = after;
            }
            if let Some(end) = closed_at {
                spans.push((start, end));
                index = end;
            } else {
                index = run_end;
            }
            continue;
        }

        let step = content[index..].chars().next().map_or(1, char::len_utf8);
        index += step;
    }

    if let Some((_, _, start)) = fence {
        spans.push((start, len));
    }

    spans
}

/// Find inline `[label](skill:<id>)` references in `content`, leaving fenced code blocks,
/// indented code blocks, inline code spans, backslash escapes, and image syntax literal.
pub fn inline_skills(content: &str) -> Vec<InlineSkill> {
    let bytes = content.as_bytes();
    let mut out = Vec::new();
    scan_inline_markdown(content, |index| {
        if bytes[index] == b'[' && (index == 0 || bytes[index - 1] != b'!') {
            if let Some(caps) = skill_link_at_regex().captures(&content[index..]) {
                let whole = caps.get(0).expect("group 0");
                let id = caps.get(2).expect("group 2").as_str().to_string();
                let end = index + whole.end();
                out.push(InlineSkill {
                    start: index,
                    end,
                    id,
                });
                return Some(end);
            }
        }
        None
    });
    out
}

/// Locate managed Conflua inline image URLs belonging to `channel_id`, skipping code blocks,
/// inline code spans, and backslash escapes.
pub fn inline_images(content: &str, channel_id: &str) -> Vec<InlineImage> {
    let bytes = content.as_bytes();
    let mut found = Vec::new();
    scan_inline_markdown(content, |index| {
        if bytes[index] == b'!' {
            if let Some(caps) = managed_image_at_regex().captures(&content[index..]) {
                let whole = caps.get(0).expect("group 0");
                let url_match = caps.get(1).expect("group 1");
                let chan_match = caps.get(2).expect("group 2");
                let id_match = caps.get(3).expect("group 3");
                if chan_match.as_str() == channel_id {
                    found.push(InlineImage {
                        start: index + url_match.start(),
                        end: index + url_match.end(),
                        id: id_match.as_str().to_string(),
                    });
                }
                return Some(index + whole.end());
            }
        }
        None
    });
    found
}

/// Project managed Conflua image URLs in Markdown text to local filesystem paths.
pub fn rewrite_managed_images(
    content: &str,
    channel_id: &str,
    local_paths: &BTreeMap<String, String>,
) -> String {
    let refs = inline_images(content, channel_id);
    if refs.is_empty() {
        return content.to_string();
    }
    let mut out = String::with_capacity(content.len());
    let mut cursor = 0;
    for r in refs {
        out.push_str(&content[cursor..r.start]);
        if let Some(local) = local_paths.get(&r.id) {
            out.push_str(local);
        } else {
            out.push_str(&content[r.start..r.end]);
        }
        cursor = r.end;
    }
    out.push_str(&content[cursor..]);
    out
}

/// Rewrite third-party HTTPS Markdown image destinations using a caller-supplied mapper
/// (e.g., to proxy or sanitize remote images). Plain `http://` destinations are never rewritten
/// unless the mapper explicitly returns `Some`.
pub fn rewrite_external_https_images<F>(content: &str, mut rewrite: F) -> String
where
    F: FnMut(&str) -> Option<String>,
{
    let bytes = content.as_bytes();
    let mut replacements: Vec<(usize, usize, String)> = Vec::new();
    scan_inline_markdown(content, |index| {
        if bytes[index] == b'!' {
            if let Some(caps) = external_image_at_regex().captures(&content[index..]) {
                let whole = caps.get(0).expect("group 0");
                let url_match = caps.get(1).expect("group 1");
                let raw_url = url_match.as_str();
                if raw_url.starts_with("https://") {
                    if let Some(replacement) = rewrite(raw_url) {
                        replacements.push((
                            index + url_match.start(),
                            index + url_match.end(),
                            replacement,
                        ));
                    }
                }
                return Some(index + whole.end());
            }
        }
        None
    });

    if replacements.is_empty() {
        return content.to_string();
    }
    let mut out = String::with_capacity(content.len());
    let mut cursor = 0;
    for (start, end, replacement) in replacements {
        out.push_str(&content[cursor..start]);
        out.push_str(&replacement);
        cursor = end;
    }
    out.push_str(&content[cursor..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locates_and_rewrites_managed_images_outside_code_blocks() {
        let ch = "0SNR3A7P40EW8";
        let id = "img-0123456789abcdef0123456789abcdef";
        let url = format!("/api/channel/{ch}/image/{id}");
        let content = [
            format!("Look: ![pic]({url})"),
            format!("\\![escaped]({url})"),
            format!("    ![indented]({url})"),
            "> ```".to_string(),
            format!("> ![quoted_fence]({url})"),
            "> ```".to_string(),
            format!("Inline ``a ` ![ticks]({url}) ``"),
            "```".to_string(),
            format!("![ignored]({url})"),
            "```".to_string(),
            format!("Inline `![ignored]({url})`"),
        ]
        .join("\n");
        let refs = inline_images(&content, ch);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].id, id);

        let mut map = BTreeMap::new();
        map.insert(id.to_string(), "/data/images/pic.png".to_string());
        let rewritten = rewrite_managed_images(&content, ch, &map);
        assert!(rewritten.contains("![pic](/data/images/pic.png)"));
        assert!(rewritten.contains(&format!("\\![escaped]({url})")));
        assert!(rewritten.contains(&format!("    ![indented]({url})")));
        assert!(rewritten.contains(&format!("> ![quoted_fence]({url})")));
        assert!(rewritten.contains(&format!("![ignored]({url})")));
    }

    #[test]
    fn rewrites_external_https_images_only() {
        let content = "![ok](https://cdn.example.com/a.png) ![http](http://insecure.example.com/b.png) `![code](https://cdn.example.com/c.png)` \\![esc](https://cdn.example.com/d.png)";
        let out = rewrite_external_https_images(content, |u| Some(format!("/proxy?u={u}")));
        assert!(out.contains("![ok](/proxy?u=https://cdn.example.com/a.png)"));
        assert!(out.contains("![http](http://insecure.example.com/b.png)"));
        assert!(out.contains("`![code](https://cdn.example.com/c.png)`"));
        assert!(out.contains("\\![esc](https://cdn.example.com/d.png)"));
    }

    #[test]
    fn extracts_inline_skills_respecting_markdown_syntax() {
        let content = "Use [Deploy](skill:deploy_v1) not `a [No](skill:no1)` or \\[No](skill:no2) or ![img](skill:no3)";
        let refs = inline_skills(content);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].id, "deploy_v1");
    }
}
