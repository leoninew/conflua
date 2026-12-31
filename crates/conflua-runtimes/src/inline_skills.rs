//! Shared inline skill parsing, delivery rendering, and canonical skill ID helpers.
//!
//! Mirrors Python `conflua.domain.rooms.inline_skills`, `conflua.domain.rooms.markdown`,
//! `conflua.infrastructure.runtimes.skills._make_skill_option`, and Web `inlineSkills.ts`.

use std::collections::HashMap;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::traits::CapabilityRef;

pub use conflua_domain::markdown::{inline_skills, is_valid_capability_id, InlineSkill};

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
