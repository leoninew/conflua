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

fn managed_image_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"!\[(?:\\[^\r\n]|[^\]\\\r\n])*\]\((/api/channel/([0-7][0-9A-HJKMNP-TV-Z]{12})/image/(img-[a-f0-9]{32}))\)",
        )
        .expect("valid managed image regex")
    })
}

fn external_image_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"!\[(?:\\[^\r\n]|[^\]\\\r\n])*\]\((https?://[^)\s\r\n]+)\)")
            .expect("valid ext regex")
    })
}

/// Find code-block and inline-code byte ranges inside Markdown text (skips fenced ``` / ~~~ and inline ` code).
pub fn code_spans(content: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let bytes = content.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        // Fenced code block ``` or ~~~ at line start
        let at_line_start = i == 0 || bytes[i - 1] == b'\n';
        if at_line_start && (content[i..].starts_with("```") || content[i..].starts_with("~~~")) {
            let fence = &content[i..i + 3];
            let start = i;
            i += 3;
            while i < len {
                if let Some(nl) = content[i..].find('\n') {
                    let line_start = i + nl + 1;
                    if content[line_start..].starts_with(fence) {
                        let end = content[line_start..]
                            .find('\n')
                            .map(|offset| line_start + offset + 1)
                            .unwrap_or(len);
                        spans.push((start, end));
                        i = end;
                        break;
                    }
                    i = line_start;
                } else {
                    spans.push((start, len));
                    i = len;
                    break;
                }
            }
            continue;
        }

        // Inline backtick span
        if bytes[i] == b'`' {
            let start = i;
            let mut ticks = 0;
            while i < len && bytes[i] == b'`' {
                ticks += 1;
                i += 1;
            }
            let close_pat = "`".repeat(ticks);
            if let Some(rel_end) = content[i..].find(&close_pat) {
                let end = i + rel_end + ticks;
                spans.push((start, end));
                i = end;
            }
            continue;
        }

        i += 1;
    }

    spans
}

fn in_code_span(spans: &[(usize, usize)], pos: usize) -> bool {
    spans.iter().any(|&(s, e)| pos >= s && pos < e)
}

/// Locate managed Conflua inline image URLs belonging to `channel_id`, skipping code spans.
pub fn inline_images(content: &str, channel_id: &str) -> Vec<InlineImage> {
    let spans = code_spans(content);
    let mut found = Vec::new();
    for caps in managed_image_regex().captures_iter(content) {
        let Some(full) = caps.get(0) else { continue };
        if in_code_span(&spans, full.start()) {
            continue;
        }
        let Some(url_match) = caps.get(1) else {
            continue;
        };
        let Some(chan_match) = caps.get(2) else {
            continue;
        };
        let Some(id_match) = caps.get(3) else {
            continue;
        };
        if chan_match.as_str() == channel_id {
            found.push(InlineImage {
                start: url_match.start(),
                end: url_match.end(),
                id: id_match.as_str().to_string(),
            });
        }
    }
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
    let spans = code_spans(content);
    let mut out = String::with_capacity(content.len());
    let mut cursor = 0;
    for caps in external_image_regex().captures_iter(content) {
        let Some(full) = caps.get(0) else { continue };
        if in_code_span(&spans, full.start()) {
            continue;
        }
        let Some(url_match) = caps.get(1) else {
            continue;
        };
        let raw_url = url_match.as_str();
        if !raw_url.starts_with("https://") {
            continue;
        }
        if let Some(replacement) = rewrite(raw_url) {
            out.push_str(&content[cursor..url_match.start()]);
            out.push_str(&replacement);
            cursor = url_match.end();
        }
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
        let content =
            format!("Look: ![pic]({url})\n```\n![ignored]({url})\n```\nInline `![ignored]({url})`");
        let refs = inline_images(&content, ch);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].id, id);

        let mut map = BTreeMap::new();
        map.insert(id.to_string(), "/data/images/pic.png".to_string());
        let rewritten = rewrite_managed_images(&content, ch, &map);
        assert!(rewritten.contains("![pic](/data/images/pic.png)"));
        assert!(rewritten.contains(&format!("![ignored]({url})")));
    }

    #[test]
    fn rewrites_external_https_images_only() {
        let content = "![ok](https://cdn.example.com/a.png) ![http](http://insecure.example.com/b.png) `![code](https://cdn.example.com/c.png)`";
        let out = rewrite_external_https_images(content, |u| Some(format!("/proxy?u={u}")));
        assert!(out.contains("![ok](/proxy?u=https://cdn.example.com/a.png)"));
        assert!(out.contains("![http](http://insecure.example.com/b.png)"));
        assert!(out.contains("`![code](https://cdn.example.com/c.png)`"));
    }
}
