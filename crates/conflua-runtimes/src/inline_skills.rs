//! Shared inline skill parsing, delivery rendering, and canonical skill ID helpers.
//!
//! Mirrors Python `conflua.domain.rooms.inline_skills`, `conflua.domain.rooms.markdown`,
//! `conflua.infrastructure.runtimes.skills._make_skill_option`, and Web `inlineSkills.ts`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;
use sha2::{Digest, Sha256};

use crate::traits::CapabilityRef;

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

fn skill_link_regex() -> &'static Regex {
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

/// Compute a deterministic `skill-<sha256>` ID for a disk/plugin skill,
/// matching the `CapabilityReference.id` contract used by Python `skills._make_skill_option`.
pub fn make_local_skill_id(
    scope: &str,
    source: &str,
    plugin_id: Option<&str>,
    name: &str,
    path: Option<&Path>,
) -> String {
    let identity = serde_json::json!([
        "local",
        scope,
        source,
        plugin_id,
        name,
        path.map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
    ])
    .to_string();
    format!("skill-{}", hex::encode(Sha256::digest(identity.as_bytes())))
}

/// Compute a deterministic `skill-<sha256>` ID for a Codex live skill,
/// guaranteeing `CapabilityReference.id` contract compliance.
pub fn make_codex_skill_id(
    scope: &str,
    plugin_id: Option<&str>,
    name: &str,
    path: Option<&Path>,
    raw_id: Option<&str>,
) -> String {
    let identity = serde_json::json!([
        "codex",
        scope,
        plugin_id,
        name,
        path.map(|p| p.to_string_lossy().into_owned())
            .or_else(|| raw_id.map(ToOwned::to_owned))
            .unwrap_or_default(),
    ])
    .to_string();
    format!("skill-{}", hex::encode(Sha256::digest(identity.as_bytes())))
}

/// Compute a deterministic `mcp-<sha256>` ID for an MCP server option,
/// guaranteeing `CapabilityReference.id` contract compliance (no colons or unsafe characters).
pub fn make_mcp_server_id(runtime: &str, name: &str) -> String {
    let identity = serde_json::json!(["mcp", runtime, name]).to_string();
    format!("mcp-{}", hex::encode(Sha256::digest(identity.as_bytes())))
}

/// Find inline `[label](skill:<id>)` references in `content`, leaving fenced code blocks,
/// indented code blocks, inline code spans, backslash escapes, and image syntax literal.
pub fn inline_skills(content: &str) -> Vec<InlineSkill> {
    let bytes = content.as_bytes();
    let len = content.len();
    let mut fence: Option<(u8, usize)> = None;
    let mut out = Vec::new();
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

        if b == b'[' && (index == 0 || bytes[index - 1] != b'!') {
            if let Some(caps) = skill_link_regex().captures(&content[index..]) {
                let whole = caps.get(0).expect("group 0");
                let id = caps.get(2).expect("group 2").as_str().to_string();
                let end = index + whole.end();
                out.push(InlineSkill {
                    start: index,
                    end,
                    id,
                });
                index = end;
                continue;
            }
        }

        let step = content[index..].chars().next().map_or(1, char::len_utf8);
        index += step;
    }

    out
}

/// Replace known inline `[label](skill:<id>)` tokens with `{skill_prefix}{name}`.
/// References not present in `capabilities` remain literal, matching Python `inline_skills.message_text`.
pub fn render_inline_skills(
    content: &str,
    capabilities: &[CapabilityRef],
    skill_prefix: &str,
) -> String {
    let skills: HashMap<&str, &str> = capabilities
        .iter()
        .filter(|cap| cap.kind == "skill")
        .map(|cap| (cap.id.as_str(), cap.name.as_str()))
        .collect();
    if skills.is_empty() {
        return content.to_string();
    }

    let refs = inline_skills(content);
    if refs.is_empty() {
        return content.to_string();
    }

    let mut result = String::with_capacity(content.len());
    let mut cursor = 0usize;
    for reference in refs {
        result.push_str(&content[cursor..reference.start]);
        if let Some(name) = skills.get(reference.id.as_str()) {
            result.push_str(skill_prefix);
            result.push_str(name);
        } else {
            result.push_str(&content[reference.start..reference.end]);
        }
        cursor = reference.end;
    }
    result.push_str(&content[cursor..]);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill_cap(id: &str, name: &str) -> CapabilityRef {
        CapabilityRef {
            kind: "skill".into(),
            id: id.into(),
            name: name.into(),
        }
    }

    #[test]
    fn generated_skill_ids_satisfy_capability_id_contract() {
        let local_id = make_local_skill_id(
            "user",
            "plugin",
            Some("dbtalk"),
            "dbtalk:dbtalk",
            Some(Path::new(
                "/home/u/.gemini/plugins/dbtalk/skills/dbtalk/SKILL.md",
            )),
        );
        assert!(local_id.starts_with("skill-"));
        assert_eq!(local_id.len(), 6 + 64);
        assert!(!local_id.contains(':'));
        assert!(is_valid_capability_id(&local_id));

        let codex_id = make_codex_skill_id(
            "user",
            Some("conflua@local"),
            "conflua:lead",
            Some(Path::new("/home/u/.codex/skills/lead/SKILL.md")),
            Some("codex:skill:lead"),
        );
        assert!(codex_id.starts_with("skill-"));
        assert_eq!(codex_id.len(), 6 + 64);
        assert!(!codex_id.contains(':'));
        assert!(is_valid_capability_id(&codex_id));

        assert!(!is_valid_capability_id("skill:user:plugin:dbtalk:dbtalk"));
        assert!(!is_valid_capability_id("codex:skill:lead"));
        assert!(!is_valid_capability_id("mcp:conflua"));
        assert!(!is_valid_capability_id(""));
        assert!(!is_valid_capability_id("-leading-dash"));

        let mcp_id = make_mcp_server_id("codex", "plugin:conflua:conflua");
        assert!(mcp_id.starts_with("mcp-"));
        assert_eq!(mcp_id.len(), 4 + 64);
        assert!(!mcp_id.contains(':'));
        assert!(is_valid_capability_id(&mcp_id));
    }

    #[test]
    fn render_inline_skills_expands_known_references_and_skips_code_and_escapes() {
        let id = make_local_skill_id("user", "plugin", Some("dbtalk"), "dbtalk:dbtalk", None);
        let caps = vec![
            skill_cap(&id, "dbtalk:dbtalk"),
            CapabilityRef {
                kind: "mcp_server".into(),
                id: "conflua".into(),
                name: "conflua".into(),
            },
        ];

        let content = format!(
            "请用 [dbtalk:dbtalk](skill:{id}) 检查，跳过 `[dbtalk:dbtalk](skill:{id})`、\\[dbtalk:dbtalk](skill:{id})、![img](skill:{id}) 和 [unknown](skill:skill-0000)。\n```md\n[dbtalk:dbtalk](skill:{id})\n```\n    [dbtalk:dbtalk](skill:{id})\n中文后 [dbtalk:dbtalk](skill:{id})"
        );

        let slash = render_inline_skills(&content, &caps, "/");
        assert!(slash.starts_with("请用 /dbtalk:dbtalk 检查，"));
        assert!(slash.contains(&format!("`[dbtalk:dbtalk](skill:{id})`")));
        assert!(slash.contains(&format!("\\[dbtalk:dbtalk](skill:{id})")));
        assert!(slash.contains(&format!("![img](skill:{id})")));
        assert!(slash.contains("[unknown](skill:skill-0000)"));
        assert!(slash.contains(&format!("```md\n[dbtalk:dbtalk](skill:{id})\n```")));
        assert!(slash.contains(&format!("\n    [dbtalk:dbtalk](skill:{id})\n")));
        assert!(slash.ends_with("中文后 /dbtalk:dbtalk"));

        let dollar =
            render_inline_skills(&format!("Run [dbtalk:dbtalk](skill:{id}) now"), &caps, "$");
        assert_eq!(dollar, "Run $dbtalk:dbtalk now");

        // Edge cases: UTF-8 after backslash, trailing backslash, tilde & blockquote fences,
        // multi-backtick inline spans, and escaped brackets/backslashes inside labels.
        let edge = format!(
            "\\中[dbtalk:dbtalk](skill:{id}) ``[dbtalk:dbtalk](skill:{id})`` [a\\[b\\]\\\\c](skill:{id})\n~~~txt\n[dbtalk:dbtalk](skill:{id})\n~~~\n> ```\n> [dbtalk:dbtalk](skill:{id})\n> ```\nend\\"
        );
        let rendered_edge = render_inline_skills(&edge, &caps, "/");
        assert!(rendered_edge.starts_with(&format!(
            "\\中/dbtalk:dbtalk ``[dbtalk:dbtalk](skill:{id})`` /dbtalk:dbtalk\n"
        )));
        assert!(rendered_edge.contains(&format!("~~~txt\n[dbtalk:dbtalk](skill:{id})\n~~~")));
        assert!(rendered_edge.contains(&format!("> ```\n> [dbtalk:dbtalk](skill:{id})\n> ```")));
        assert!(rendered_edge.ends_with("end\\"));
    }
}
