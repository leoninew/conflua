use std::collections::BTreeMap;
use std::process::Stdio;
use std::time::Duration;

use serde_json::{json, Value};

use crate::acp::dialect::{apply_config_option_mode, AcpDialect, AcpOpenState};
use crate::acp::models::{
    merge_model_options, parse_config_options, sort_efforts, AcpModelOption, EFFORT_ORDER,
};
use crate::acp::rpc::AcpRpcClient;
use crate::process::{
    apply_clean_tokio_env, child_environment, configure_tokio_process_group,
    resolve_executable_in_env,
};
use crate::traits::{BoxFuture, RuntimeError, RuntimeKind, RuntimeResult};

/// Default env injected into Antigravity subprocesses to disable detached auto-updaters.
pub const ANTIGRAVITY_CHILD_ENV: &[(&str, &str)] = &[("AGY_CLI_DISABLE_AUTO_UPDATE", "true")];

/// Map Conflua Antigravity permission mode to `(cli_flags, session_mode)`.
pub fn permission_launch_options(permission: &str) -> (Vec<&'static str>, Option<&'static str>) {
    match permission.trim() {
        "full-access" => (vec!["--dangerously-skip-permissions"], None),
        "sandbox-auto" => (vec!["--sandbox"], Some("auto")),
        "accept-edits" => (vec![], Some("accept-edits")),
        _ => (vec![], Some("plan")),
    }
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

/// Collapse flat `(modelId, name)` thinking-level variants into base models.
pub fn group_flat_models(entries: &[(String, String)]) -> Vec<AcpModelOption> {
    let mut order: Vec<(String, bool)> = Vec::new();
    let mut groups: std::collections::HashMap<String, Vec<(String, String, String, String)>> =
        std::collections::HashMap::new();
    let mut seen_bases: std::collections::HashSet<String> = std::collections::HashSet::new();

    for (slug, display) in entries {
        if let Some((base_slug, base_display, effort)) = split_effort_variant(slug, display) {
            if seen_bases.insert(base_slug.clone()) {
                order.push((base_slug.clone(), true));
            }
            groups.entry(base_slug).or_default().push((
                slug.clone(),
                display.clone(),
                base_display,
                effort,
            ));
        } else {
            let key = format!("raw:{slug}");
            order.push((key.clone(), false));
            groups.insert(
                key,
                vec![(
                    slug.clone(),
                    display.clone(),
                    display.clone(),
                    String::new(),
                )],
            );
        }
    }

    let mut out = Vec::new();
    for (key, is_group) in order {
        let Some(variants) = groups.get(&key) else {
            continue;
        };
        if !is_group {
            let (slug, display, _, _) = &variants[0];
            out.push(AcpModelOption {
                model_id: slug.clone(),
                name: display.clone(),
                default_reasoning_effort: None,
                supported_reasoning_efforts: Vec::new(),
            });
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
            let base_display = variants[0].2.clone();
            out.push(AcpModelOption {
                model_id: key.clone(),
                name: if base_display.is_empty() {
                    key
                } else {
                    base_display
                },
                default_reasoning_effort: Some(default_effort),
                supported_reasoning_efforts: sort_efforts(efforts),
            });
        } else {
            for (slug, display, _, _) in variants {
                out.push(AcpModelOption {
                    model_id: slug.clone(),
                    name: display.clone(),
                    default_reasoning_effort: None,
                    supported_reasoning_efforts: Vec::new(),
                });
            }
        }
    }
    out
}

/// Parse `agy models` tab-separated stdout into grouped `AcpModelOption` items.
pub fn parse_cli_models_output(stdout: &str) -> Vec<AcpModelOption> {
    let mut entries = Vec::new();
    let mut seen = std::collections::HashSet::new();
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
    group_flat_models(&entries)
}

fn resolve_flat_model_variant(
    model_id: &str,
    models: &[AcpModelOption],
) -> (String, Option<String>) {
    if models.iter().any(|m| m.model_id == model_id) {
        return (model_id.to_string(), None);
    }
    if let Some((base, _, effort)) = split_effort_variant(model_id, model_id) {
        if models
            .iter()
            .any(|m| m.model_id == base && m.supported_reasoning_efforts.contains(&effort))
        {
            return (base, Some(effort));
        }
    }
    (model_id.to_string(), None)
}

fn parse_grouped_models(
    raw_models: Option<&Value>,
) -> (Option<String>, Option<String>, Vec<AcpModelOption>) {
    let Some(obj) = raw_models.and_then(Value::as_object) else {
        return (None, None, Vec::new());
    };
    let current = obj
        .get("currentModelId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let mut flat_entries = Vec::new();
    let mut has_explicit_efforts = false;
    let mut explicit_out = Vec::new();
    if let Some(arr) = obj.get("availableModels").and_then(Value::as_array) {
        for item in arr {
            let Some(id) = item
                .get("modelId")
                .or_else(|| item.get("id"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(id);
            let default_effort = item
                .get("defaultReasoningEffort")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let supported_efforts: Vec<String> = item
                .get("supportedReasoningEfforts")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|e| e.as_str().map(ToOwned::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            if default_effort.is_some() || !supported_efforts.is_empty() {
                has_explicit_efforts = true;
            }
            flat_entries.push((id.to_string(), name.to_string()));
            explicit_out.push(AcpModelOption {
                model_id: id.to_string(),
                name: name.to_string(),
                default_reasoning_effort: default_effort,
                supported_reasoning_efforts: supported_efforts,
            });
        }
    }
    let grouped = if has_explicit_efforts {
        explicit_out
    } else {
        group_flat_models(&flat_entries)
    };
    let (normalized_current, parsed_effort) = match current {
        Some(cur) => {
            let (norm, eff) = resolve_flat_model_variant(&cur, &grouped);
            (Some(norm), eff)
        }
        None => (None, None),
    };
    (normalized_current, parsed_effort, grouped)
}

/// Antigravity (`agy acp --stdio`) dialect implementation.
#[derive(Debug, Default, Clone, Copy)]
pub struct AntigravityDialect;

impl AcpDialect for AntigravityDialect {
    fn runtime(&self) -> RuntimeKind {
        RuntimeKind::Antigravity
    }

    fn display_name(&self) -> &'static str {
        "Antigravity"
    }

    fn unavailable_error_code(&self) -> &'static str {
        "antigravity_unavailable"
    }

    fn child_env_defaults(&self) -> BTreeMap<String, String> {
        ANTIGRAVITY_CHILD_ENV
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect()
    }

    fn transform_worker_command(
        &self,
        base_command: &[String],
        permission: &str,
    ) -> RuntimeResult<Vec<String>> {
        let mut cmd = base_command.to_vec();
        let (flags, _) = permission_launch_options(permission);
        for flag in flags {
            if !cmd.iter().any(|a| a == flag) {
                cmd.push(flag.to_string());
            }
        }
        Ok(cmd)
    }

    fn session_mode(&self, permission: &str) -> Option<&'static str> {
        permission_launch_options(permission).1
    }

    fn build_resume_params(
        &self,
        session_id: &str,
        cwd: &str,
        mcp_server: &Value,
        system_prompt_append: &str,
    ) -> Value {
        json!({
            "sessionId": session_id,
            "cwd": cwd,
            "mcpServers": [mcp_server],
            "_meta": {
                "antigravity": {
                    "systemPrompt": { "append": system_prompt_append }
                }
            }
        })
    }

    fn parse_open_state(&self, _init_result: &Value, resume_result: &Value) -> AcpOpenState {
        let (parsed_model, parsed_effort, grouped) =
            parse_grouped_models(resume_result.get("models"));
        let snapshot = parse_config_options(resume_result.get("configOptions"), "thought_level");
        let available_models = merge_model_options(&grouped, snapshot.as_ref());
        let config_model_ids = snapshot
            .as_ref()
            .map(|s| s.models.iter().map(|m| m.model_id.clone()).collect())
            .unwrap_or_default();
        let current_model_id = snapshot
            .as_ref()
            .and_then(|s| s.current_model_id.clone())
            .or(parsed_model);
        let current_reasoning_effort = match snapshot.as_ref() {
            Some(s) => s.current_thought_level.clone(),
            None => parsed_effort,
        };
        let thought_levels = snapshot
            .as_ref()
            .map(|s| s.thought_levels.clone())
            .unwrap_or_default();

        AcpOpenState {
            current_model_id,
            current_reasoning_effort,
            available_models,
            config_model_ids,
            thought_levels,
        }
    }

    fn apply_mode<'a>(
        &'a self,
        rpc: &'a AcpRpcClient,
        session_id: &'a str,
        mode: &'a str,
    ) -> BoxFuture<'a, RuntimeResult<()>> {
        Box::pin(apply_config_option_mode(rpc, session_id, mode))
    }

    fn apply_model_and_effort<'a>(
        &'a self,
        rpc: &'a AcpRpcClient,
        session_id: &'a str,
        mut state: AcpOpenState,
        model: Option<&'a str>,
        reasoning_effort: Option<&'a str>,
    ) -> BoxFuture<'a, RuntimeResult<AcpOpenState>> {
        Box::pin(async move {
            if let Some(target_model) = model {
                let in_config = state.config_model_ids.iter().any(|id| id == target_model);
                if in_config {
                    if state.current_model_id.as_deref() != Some(target_model) {
                        let updated = rpc
                            .call(
                                "session/set_config_option",
                                json!({
                                    "sessionId": session_id,
                                    "configId": "model",
                                    "value": target_model,
                                }),
                            )
                            .await?;
                        if let Some(snap) =
                            parse_config_options(updated.get("configOptions"), "thought_level")
                        {
                            state.current_model_id = snap
                                .current_model_id
                                .or_else(|| Some(target_model.to_string()));
                            state.current_reasoning_effort = snap.current_thought_level;
                            state.thought_levels = snap.thought_levels;
                        } else {
                            state.current_model_id = Some(target_model.to_string());
                        }
                    }
                } else if state.current_model_id.as_deref() != Some(target_model) {
                    let _ = rpc
                        .call(
                            "session/set_model",
                            json!({
                                "sessionId": session_id,
                                "modelId": target_model,
                            }),
                        )
                        .await?;
                    let (normalized, effort_from_slug) =
                        resolve_flat_model_variant(target_model, &state.available_models);
                    state.current_model_id = Some(normalized);
                    if let Some(eff) = effort_from_slug {
                        state.current_reasoning_effort = Some(eff);
                    }
                }
            }

            if let Some(effort) = reasoning_effort {
                if !state.config_model_ids.is_empty()
                    && !state.thought_levels.iter().any(|l| l == effort)
                {
                    return Err(RuntimeError::RpcRejected {
                        runtime: "antigravity".into(),
                        code: -32602,
                        message: format!("Unsupported Antigravity reasoning effort: {effort}"),
                        data: None,
                    });
                }
                if state.current_reasoning_effort.as_deref() != Some(effort) {
                    let updated = rpc
                        .call(
                            "session/set_config_option",
                            json!({
                                "sessionId": session_id,
                                "configId": "thought_level",
                                "value": effort,
                            }),
                        )
                        .await?;
                    if let Some(snap) =
                        parse_config_options(updated.get("configOptions"), "thought_level")
                    {
                        state.current_reasoning_effort = snap
                            .current_thought_level
                            .or_else(|| Some(effort.to_string()));
                        state.thought_levels = snap.thought_levels;
                    } else {
                        state.current_reasoning_effort = Some(effort.to_string());
                    }
                }
            }

            Ok(state)
        })
    }

    fn load_cli_models<'a>(
        &'a self,
        command: &'a [String],
        timeout: Duration,
        env_overrides: Option<&'a BTreeMap<String, String>>,
    ) -> BoxFuture<'a, RuntimeResult<Vec<AcpModelOption>>> {
        Box::pin(async move {
            let Some(program) = command.first().map(|s| s.trim()).filter(|s| !s.is_empty()) else {
                return Err(RuntimeError::Configuration {
                    runtime: "antigravity".into(),
                    message: "Antigravity ACP command cannot be blank".into(),
                });
            };
            let mut merged_overrides = self.child_env_defaults();
            if let Some(extra) = env_overrides {
                for (k, v) in extra {
                    merged_overrides.insert(k.clone(), v.clone());
                }
            }
            let env = child_environment(Some(&merged_overrides));
            let resolved = resolve_executable_in_env(
                program,
                Some(conflua_domain::models::AgentRuntime::Antigravity),
                &env,
            );
            let mut cmd = tokio::process::Command::new(&resolved);
            cmd.arg("models")
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            apply_clean_tokio_env(&mut cmd, &env);
            configure_tokio_process_group(&mut cmd);
            let output = tokio::time::timeout(timeout, cmd.output())
                .await
                .map_err(|_| RuntimeError::Timeout {
                    runtime: "antigravity".into(),
                    operation: "models".into(),
                })?
                .map_err(|err| RuntimeError::Process {
                    runtime: "antigravity".into(),
                    message: format!(
                        "failed to spawn Antigravity models command {resolved:?}: {err}"
                    ),
                })?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                return Err(RuntimeError::Disconnected {
                    runtime: "antigravity".into(),
                    message: if stderr.is_empty() {
                        "Failed to query Antigravity models".into()
                    } else {
                        stderr
                    },
                });
            }
            let stdout = String::from_utf8_lossy(&output.stdout);
            Ok(parse_cli_models_output(&stdout))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_cli_models_output_groups_flat_thinking_variants() {
        let sample = "\
Fetching models...
gemini-4-neon-high\tGemini Neon (High)
gemini-4-neon-xhigh\tGemini Neon (XHigh)
gemini-4-neon-medium\tGemini Neon (Medium)
gemini-4-neon-low\tGemini Neon (Low)
claude-opus-5-5\tClaude Opus 5.5
";
        let grouped = parse_cli_models_output(sample);
        assert_eq!(grouped.len(), 2);
        assert_eq!(grouped[0].model_id, "gemini-4-neon");
        assert_eq!(grouped[0].name, "Gemini Neon");
        assert_eq!(grouped[0].default_reasoning_effort.as_deref(), Some("high"));
        assert_eq!(
            grouped[0].supported_reasoning_efforts,
            vec!["low", "medium", "high", "xhigh"]
        );
        assert_eq!(grouped[1].model_id, "claude-opus-5-5");
        assert_eq!(grouped[1].name, "Claude Opus 5.5");
        assert!(grouped[1].supported_reasoning_efforts.is_empty());
    }

    #[test]
    fn parse_open_state_merges_grouped_models_and_config_options() {
        let resume = json!({
            "models": {
                "currentModelId": "gemini-4-neon-xhigh",
                "availableModels": [
                    { "modelId": "gemini-4-neon-high", "name": "Gemini Neon (High)" },
                    { "modelId": "gemini-4-neon-xhigh", "name": "Gemini Neon (XHigh)" },
                    { "modelId": "gemini-4-neon-low", "name": "Gemini Neon (Low)" }
                ]
            },
            "configOptions": [
                {
                    "id": "model",
                    "currentValue": "gemini-4-neon",
                    "options": [
                        { "value": "gemini-4-neon", "name": "Gemini Neon" }
                    ]
                },
                {
                    "id": "thought_level",
                    "currentValue": "xhigh",
                    "options": [
                        { "value": "low" },
                        { "value": "high" },
                        { "value": "xhigh" }
                    ]
                }
            ]
        });
        let st = AntigravityDialect.parse_open_state(&Value::Null, &resume);
        assert_eq!(st.current_model_id.as_deref(), Some("gemini-4-neon"));
        assert_eq!(st.current_reasoning_effort.as_deref(), Some("xhigh"));
        assert_eq!(st.available_models.len(), 1);
        assert_eq!(
            st.available_models[0].supported_reasoning_efforts,
            vec!["low", "high", "xhigh"]
        );
    }
}
