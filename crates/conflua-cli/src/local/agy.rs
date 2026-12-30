use std::collections::{HashMap, HashSet};

use conflua_domain::VERSION;
use serde_json::{json, Value};
use uuid::Uuid;

use super::{
    canonical_session_id, directory_matches, load_local_agent_config, normalize_workspace_path,
    proxy_env_overrides, run_cli_command_with_timeout, run_local_async, same_session_id,
    validate_existing_dir, LocalAgentConfig, LocalRpcSession,
};
use crate::client::ConfluaClientError;

const EFFORT_ORDER: &[&str] = &[
    "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
];

fn agy_child_env(cfg: &LocalAgentConfig) -> Vec<(String, String)> {
    let mut env = vec![(
        "AGY_CLI_DISABLE_AUTO_UPDATE".to_string(),
        "true".to_string(),
    )];
    env.extend(proxy_env_overrides(&cfg.https_proxy));
    env
}

fn init_params() -> Value {
    json!({
        "protocolVersion": 1,
        "clientCapabilities": {},
        "clientInfo": {
            "name": "conflua",
            "version": VERSION,
        }
    })
}

fn sort_efforts(efforts: Vec<String>) -> Vec<String> {
    let mut unique = Vec::new();
    for effort in efforts {
        if !unique.contains(&effort) {
            unique.push(effort);
        }
    }
    unique.sort_by(|a, b| {
        let rank = |s: &str| {
            EFFORT_ORDER
                .iter()
                .position(|&x| x == s)
                .unwrap_or(EFFORT_ORDER.len())
        };
        (rank(a), a.as_str()).cmp(&(rank(b), b.as_str()))
    });
    unique
}

fn split_effort_variant(slug: &str, display: &str) -> Option<(String, String, String)> {
    let (base_slug, effort) = slug.rsplit_once('-')?;
    if base_slug.is_empty() || !EFFORT_ORDER.contains(&effort) {
        return None;
    }
    let trimmed_display = display.trim();
    if let Some(open_idx) = trimmed_display.rfind('(') {
        if trimmed_display.ends_with(')') {
            let label = trimmed_display[open_idx + 1..trimmed_display.len() - 1]
                .trim()
                .to_ascii_lowercase();
            let matches_effort = match effort {
                "xhigh" => matches!(label.as_str(), "xhigh" | "extra" | "extra high"),
                other => label == other,
            };
            if matches_effort {
                let base_display = trimmed_display[..open_idx].trim();
                return Some((
                    base_slug.to_string(),
                    if base_display.is_empty() {
                        trimmed_display.to_string()
                    } else {
                        base_display.to_string()
                    },
                    effort.to_string(),
                ));
            }
        }
    }
    Some((
        base_slug.to_string(),
        trimmed_display.to_string(),
        effort.to_string(),
    ))
}

fn parse_cli_models_output(stdout: &str) -> Vec<Value> {
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    for raw_line in stdout.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.to_ascii_lowercase().starts_with("fetching ") {
            continue;
        }
        let Some((raw_slug, raw_display)) = line.split_once('\t') else {
            continue;
        };
        let slug = raw_slug.trim();
        let display = raw_display.trim();
        if slug.is_empty() || slug.contains(' ') || !seen.insert(slug.to_string()) {
            continue;
        }
        entries.push((
            slug.to_string(),
            if display.is_empty() {
                slug.to_string()
            } else {
                display.to_string()
            },
        ));
    }

    let mut order: Vec<(String, bool)> = Vec::new();
    let mut groups: HashMap<String, Vec<(String, String, String, String)>> = HashMap::new();
    let mut seen_bases: HashSet<String> = HashSet::new();

    for (slug, display) in entries {
        if let Some((base_slug, base_display, effort)) = split_effort_variant(&slug, &display) {
            if seen_bases.insert(base_slug.clone()) {
                order.push((base_slug.clone(), true));
            }
            groups
                .entry(base_slug)
                .or_default()
                .push((slug, display, base_display, effort));
        } else {
            let key = format!("raw:{slug}");
            order.push((key.clone(), false));
            groups.insert(key, vec![(slug, display.clone(), display, String::new())]);
        }
    }

    let mut out = Vec::new();
    for (key, is_group) in order {
        let Some(variants) = groups.get(&key) else {
            continue;
        };
        if !is_group {
            let (slug, display, _, _) = &variants[0];
            out.push(json!({
                "id": slug,
                "model": slug,
                "displayName": display,
                "description": "",
                "defaultReasoningEffort": Value::Null,
                "supportedReasoningEfforts": [],
            }));
            continue;
        }
        let mut efforts = Vec::new();
        for (_, _, _, eff) in variants {
            if !eff.is_empty() && !efforts.contains(eff) {
                efforts.push(eff.clone());
            }
        }
        if efforts.len() >= 2 {
            let default_effort = efforts[0].clone();
            let base_display = if variants[0].2.is_empty() {
                key.clone()
            } else {
                variants[0].2.clone()
            };
            out.push(json!({
                "id": key,
                "model": key,
                "displayName": base_display,
                "description": "",
                "defaultReasoningEffort": default_effort,
                "supportedReasoningEfforts": sort_efforts(efforts),
            }));
        } else {
            for (slug, display, _, _) in variants {
                out.push(json!({
                    "id": slug,
                    "model": slug,
                    "displayName": display,
                    "description": "",
                    "defaultReasoningEffort": Value::Null,
                    "supportedReasoningEfforts": [],
                }));
            }
        }
    }
    out
}

async fn call_agy_acp(
    cfg: &LocalAgentConfig,
    method: &str,
    params: Value,
    error_code: &str,
    error_msg: &str,
) -> Result<Value, ConfluaClientError> {
    let env = agy_child_env(cfg);
    let mut session = LocalRpcSession::spawn(&cfg.program, &["acp", "--stdio"], &env, cfg.timeout)
        .await
        .map_err(|_| ConfluaClientError::new(5, error_code, error_msg))?;
    let res = async {
        session.call("initialize", init_params()).await?;
        session.call(method, params).await
    }
    .await;
    session.close().await;
    res.map_err(|_| ConfluaClientError::new(5, error_code, error_msg))
}

pub(crate) fn list_models_with_config(cfg: &LocalAgentConfig) -> Result<Value, ConfluaClientError> {
    let env = agy_child_env(cfg);
    run_local_async(async {
        let output = run_cli_command_with_timeout(&cfg.program, &["models"], &env, cfg.timeout)
            .await
            .map_err(|_| {
                ConfluaClientError::new(5, "agy_models_failed", "无法查询本机 Antigravity 模型列表")
            })?;
        if !output.status.success() {
            return Err(ConfluaClientError::new(
                5,
                "agy_models_failed",
                "无法查询本机 Antigravity 模型列表",
            ));
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        Ok(Value::Array(parse_cli_models_output(&stdout)))
    })
}

pub fn list_models() -> Result<Value, ConfluaClientError> {
    let cfg = load_local_agent_config("antigravity", "agy");
    list_models_with_config(&cfg)
}

pub(crate) fn list_sessions_with_config(
    cwd: &str,
    cfg: &LocalAgentConfig,
) -> Result<Value, ConfluaClientError> {
    let dir = validate_existing_dir(cwd, "agy_directory_invalid")?;
    let working_path = normalize_workspace_path(&dir.to_string_lossy());
    run_local_async(async {
        let result = call_agy_acp(
            cfg,
            "session/list",
            json!({ "cwd": working_path }),
            "agy_session_list_failed",
            "无法查询本机 Antigravity 会话",
        )
        .await?;
        let mut sessions = result
            .get("sessions")
            .or_else(|| result.get("data"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if sessions
            .iter()
            .any(|s| s.get("updatedAt").and_then(Value::as_str).is_some())
        {
            sessions.sort_by(|a, b| {
                let b_ts = b.get("updatedAt").and_then(Value::as_str).unwrap_or("");
                let a_ts = a.get("updatedAt").and_then(Value::as_str).unwrap_or("");
                b_ts.cmp(a_ts)
            });
        }
        let rows: Vec<Value> = sessions
            .into_iter()
            .filter(|s| directory_matches(s.get("cwd").and_then(Value::as_str), &dir))
            .filter_map(|s| {
                let raw_id = s
                    .get("sessionId")
                    .or_else(|| s.get("id"))
                    .and_then(Value::as_str)?
                    .trim();
                if raw_id.is_empty() {
                    return None;
                }
                let name = s
                    .get("title")
                    .or_else(|| s.get("name"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .unwrap_or("未命名会话");
                let cwd_norm = s
                    .get("cwd")
                    .and_then(Value::as_str)
                    .map(normalize_workspace_path);
                let status = s
                    .get("status")
                    .and_then(Value::as_str)
                    .filter(|v| !v.is_empty())
                    .unwrap_or("offline");
                Some(json!({
                    "id": canonical_session_id(raw_id),
                    "name": name,
                    "cwd": cwd_norm,
                    "status": status,
                }))
            })
            .collect();
        Ok(Value::Array(rows))
    })
}

pub fn list_sessions(cwd: &str) -> Result<Value, ConfluaClientError> {
    let cfg = load_local_agent_config("antigravity", "agy");
    list_sessions_with_config(cwd, &cfg)
}

pub(crate) fn get_session_with_config(
    session_id: Uuid,
    cwd: Option<&str>,
    cfg: &LocalAgentConfig,
) -> Result<Value, ConfluaClientError> {
    let dir = match cwd {
        Some(c) => Some(validate_existing_dir(c, "agy_directory_invalid")?),
        None => None,
    };
    run_local_async(async {
        let result = call_agy_acp(
            cfg,
            "session/list",
            json!({}),
            "agy_session_get_failed",
            "无法查询指定的 Antigravity 会话",
        )
        .await?;
        let target = session_id.to_string();
        let found = result
            .get("sessions")
            .or_else(|| result.get("data"))
            .and_then(Value::as_array)
            .and_then(|items| {
                items.iter().find(|s| {
                    s.get("sessionId")
                        .or_else(|| s.get("id"))
                        .and_then(Value::as_str)
                        .is_some_and(|id| same_session_id(id, &target))
                })
            })
            .ok_or_else(|| {
                ConfluaClientError::new(
                    3,
                    "agy_session_not_found",
                    "本机不存在指定的 Antigravity 会话",
                )
            })?;

        let returned_raw = found
            .get("sessionId")
            .or_else(|| found.get("id"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if !same_session_id(returned_raw, &target) {
            return Err(ConfluaClientError::new(
                5,
                "session_identity_mismatch",
                "Antigravity 返回的会话身份不匹配",
            ));
        }
        let session_cwd = found
            .get("cwd")
            .and_then(Value::as_str)
            .map(normalize_workspace_path);
        if let Some(target_dir) = &dir {
            if !directory_matches(session_cwd.as_deref(), target_dir) {
                return Err(ConfluaClientError::new(
                    5,
                    "agy_session_directory_mismatch",
                    "无法确认会话属于指定目录",
                ));
            }
        }
        let name = found
            .get("title")
            .or_else(|| found.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .unwrap_or("未命名会话");
        let status = found
            .get("status")
            .and_then(Value::as_str)
            .filter(|v| !v.is_empty())
            .unwrap_or("offline");
        Ok(json!({
            "id": canonical_session_id(returned_raw),
            "name": name,
            "cwd": session_cwd,
            "runtime": "antigravity",
            "provider": found.get("provider").and_then(Value::as_str).unwrap_or("antigravity"),
            "status": status,
        }))
    })
}

pub fn get_session(session_id: Uuid, cwd: Option<&str>) -> Result<Value, ConfluaClientError> {
    let cfg = load_local_agent_config("antigravity", "agy");
    get_session_with_config(session_id, cwd, &cfg)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::time::Duration;

    #[test]
    fn invalid_directory_returns_exit_code_2() {
        let err = list_sessions("/nonexistent/conflua/agy/xyz").unwrap_err();
        assert_eq!(err.exit_code, 2);
        assert_eq!(err.code(), "agy_directory_invalid");
    }

    #[cfg(unix)]
    fn write_stub_agy_script(dir: &std::path::Path, body: &str) -> String {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("stub-agy");
        std::fs::write(&path, body).unwrap();
        let mut perms = std::fs::metadata(&path).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms).unwrap();
        path.to_string_lossy().into_owned()
    }

    #[cfg(unix)]
    #[test]
    fn agy_local_models_uses_cli_models_subcommand_and_sessions_use_acp() {
        let dir = tempfile::tempdir().unwrap();
        let ws = dir.path().join("workspace");
        let other = dir.path().join("other");
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let ws_canon =
            normalize_workspace_path(&std::fs::canonicalize(&ws).unwrap().to_string_lossy());
        let other_canon =
            normalize_workspace_path(&std::fs::canonicalize(&other).unwrap().to_string_lossy());
        let env_log = dir.path().join("agy_env.json");
        let sid_1 = Uuid::parse_str("33333333-3333-4333-8333-333333333333").unwrap();
        let sid_other = Uuid::parse_str("44444444-4444-4444-8444-444444444444").unwrap();
        let sid_missing = Uuid::parse_str("55555555-5555-4555-8555-555555555555").unwrap();

        let script = write_stub_agy_script(
            dir.path(),
            &format!(
                r#"#!/usr/bin/env python3
import json, os, sys
from pathlib import Path

Path({env_log:?}).write_text(json.dumps({{
    "AGY_CLI_DISABLE_AUTO_UPDATE": os.environ.get("AGY_CLI_DISABLE_AUTO_UPDATE", ""),
    "HTTPS_PROXY": os.environ.get("HTTPS_PROXY", ""),
}}), encoding="utf-8")

if sys.argv[1:] == ["models"]:
    print("Fetching models...")
    print("gemini-4-neon-high\tGemini Neon (High)")
    print("gemini-4-neon-xhigh\tGemini Neon (XHigh)")
    print("gemini-4-neon-low\tGemini Neon (Low)")
    print("claude-opus-5-5\tClaude Opus 5.5")
    raise SystemExit(0)

assert sys.argv[1:] == ["acp", "--stdio"], f"unexpected argv: {{sys.argv[1:]}}"
for raw in sys.stdin:
    line = raw.strip()
    if not line:
        continue
    msg = json.loads(line)
    method = msg.get("method")
    req_id = msg.get("id")
    if method == "initialize":
        result = {{"protocolVersion": 1}}
    elif method == "session/list":
        result = {{
            "sessions": [
                {{
                    "sessionId": "{sid_1}",
                    "title": "Workspace Agy",
                    "cwd": "{ws_canon}",
                    "updatedAt": "2026-12-29T10:00:00Z"
                }},
                {{
                    "sessionId": "{sid_other}",
                    "title": "Other Repo Agy",
                    "cwd": "{other_canon}",
                    "updatedAt": "2026-12-29T11:00:00Z"
                }}
            ]
        }}
    else:
        # Must NEVER call nonexistent models/list RPC.
        sys.stdout.write(json.dumps({{
            "jsonrpc": "2.0",
            "id": req_id,
            "error": {{"code": -32601, "message": f"Unsupported method {{method}}"}}
        }}) + "\n")
        sys.stdout.flush()
        continue
    sys.stdout.write(json.dumps({{"jsonrpc": "2.0", "id": req_id, "result": result}}) + "\n")
    sys.stdout.flush()
"#,
                env_log = env_log.to_string_lossy(),
            ),
        );

        let cfg = LocalAgentConfig {
            program: script,
            https_proxy: "http://127.0.0.1:7891".into(),
            timeout: Duration::from_secs(5),
        };

        let models = list_models_with_config(&cfg).unwrap();
        let m_arr = models.as_array().unwrap();
        assert_eq!(m_arr.len(), 2);
        assert_eq!(m_arr[0]["id"], "gemini-4-neon");
        assert_eq!(m_arr[0]["model"], "gemini-4-neon");
        assert_eq!(m_arr[0]["displayName"], "Gemini Neon");
        assert_eq!(m_arr[0]["defaultReasoningEffort"], "high");
        assert_eq!(
            m_arr[0]["supportedReasoningEfforts"],
            json!(["low", "high", "xhigh"])
        );
        assert_eq!(m_arr[1]["id"], "claude-opus-5-5");
        assert_eq!(m_arr[1]["displayName"], "Claude Opus 5.5");
        assert_eq!(m_arr[1]["supportedReasoningEfforts"], json!([]));

        let captured: Value =
            serde_json::from_str(&std::fs::read_to_string(&env_log).unwrap()).unwrap();
        assert_eq!(captured["AGY_CLI_DISABLE_AUTO_UPDATE"], "true");
        assert_eq!(captured["HTTPS_PROXY"], "http://127.0.0.1:7891");

        // list_sessions filters strictly by workspace directory.
        let sessions = list_sessions_with_config(&ws.to_string_lossy(), &cfg).unwrap();
        let s_arr = sessions.as_array().unwrap();
        assert_eq!(s_arr.len(), 1);
        assert_eq!(s_arr[0]["id"], sid_1.to_string());
        assert_eq!(s_arr[0]["name"], "Workspace Agy");
        assert_eq!(s_arr[0]["cwd"], ws_canon);
        assert_eq!(s_arr[0]["status"], "offline");

        // get_session returns matching session metadata.
        let detail = get_session_with_config(sid_1, Some(&ws.to_string_lossy()), &cfg).unwrap();
        assert_eq!(detail["id"], sid_1.to_string());
        assert_eq!(detail["name"], "Workspace Agy");
        assert_eq!(detail["runtime"], "antigravity");
        assert_eq!(detail["provider"], "antigravity");
        assert_eq!(detail["status"], "offline");

        // Directory mismatch returns exit 5 agy_session_directory_mismatch.
        let mismatch =
            get_session_with_config(sid_1, Some(&other.to_string_lossy()), &cfg).unwrap_err();
        assert_eq!(mismatch.exit_code, 5);
        assert_eq!(mismatch.code(), "agy_session_directory_mismatch");

        // Missing session returns exit 3 agy_session_not_found.
        let not_found = get_session_with_config(sid_missing, None, &cfg).unwrap_err();
        assert_eq!(not_found.exit_code, 3);
        assert_eq!(not_found.code(), "agy_session_not_found");
    }

    #[cfg(unix)]
    #[test]
    fn agy_local_models_non_zero_exit_returns_exit_5() {
        let dir = tempfile::tempdir().unwrap();
        let script = write_stub_agy_script(
            dir.path(),
            "#!/usr/bin/env python3\nimport sys\nsys.stderr.write('network failure\\n')\nraise SystemExit(1)\n",
        );
        let cfg = LocalAgentConfig {
            program: script,
            https_proxy: String::new(),
            timeout: Duration::from_secs(5),
        };
        let err = list_models_with_config(&cfg).unwrap_err();
        assert_eq!(err.exit_code, 5);
        assert_eq!(err.code(), "agy_models_failed");
    }
}
