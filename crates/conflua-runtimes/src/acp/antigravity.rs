use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::acp::dialect::{apply_config_option_mode, AcpDialect, AcpOpenState};
use crate::acp::models::{merge_model_options, parse_config_options, AcpModelOption};
use crate::acp::rpc::AcpRpcClient;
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

fn parse_grouped_models(raw_models: Option<&Value>) -> (Option<String>, Vec<AcpModelOption>) {
    let Some(obj) = raw_models.and_then(Value::as_object) else {
        return (None, Vec::new());
    };
    let current = obj
        .get("currentModelId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let mut out = Vec::new();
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
            let supported_efforts = item
                .get("supportedReasoningEfforts")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(|e| e.as_str().map(ToOwned::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            out.push(AcpModelOption {
                model_id: id.to_string(),
                name: name.to_string(),
                default_reasoning_effort: default_effort,
                supported_reasoning_efforts: supported_efforts,
            });
        }
    }
    (current, out)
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
        let (parsed_model, grouped) = parse_grouped_models(resume_result.get("models"));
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
        let current_reasoning_effort = snapshot
            .as_ref()
            .and_then(|s| s.current_thought_level.clone());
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
                if in_config && state.current_model_id.as_deref() != Some(target_model) {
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
                    state.current_model_id = Some(target_model.to_string());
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
}
