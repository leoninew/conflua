use std::collections::BTreeMap;
use std::process::Stdio;
use std::time::Duration;

use serde_json::{json, Value};

use crate::acp::dialect::{AcpDialect, AcpOpenState};
use crate::acp::models::{parse_config_options, AcpModelOption};
use crate::acp::rpc::AcpRpcClient;
use crate::process::{
    apply_clean_tokio_env, child_environment, configure_tokio_process_group,
    resolve_executable_in_env,
};
use crate::traits::{BoxFuture, RuntimeError, RuntimeKind, RuntimeResult};

/// Grok Build ACP dialect implementation.
#[derive(Debug, Default, Clone, Copy)]
pub struct GrokDialect;

impl GrokDialect {
    /// Parse Grok CLI `grok --no-auto-update models` stdout listing.
    pub fn parse_cli_models_output(stdout: &str) -> RuntimeResult<Vec<String>> {
        let Some((_, listing)) = stdout.split_once("Available models:") else {
            return Err(RuntimeError::Disconnected {
                runtime: "grok".into(),
                message: "Grok Build did not report any available models".into(),
            });
        };
        let mut models = Vec::new();
        for line in listing.lines() {
            let trimmed = line.trim();
            let rest = trimmed
                .strip_prefix("- ")
                .or_else(|| trimmed.strip_prefix("* "));
            if let Some(item) = rest {
                let slug = item.strip_suffix("(default)").unwrap_or(item).trim();
                if !slug.is_empty() && !slug.contains(' ') && !models.iter().any(|m| m == slug) {
                    models.push(slug.to_string());
                }
            }
        }
        if models.is_empty() {
            return Err(RuntimeError::Disconnected {
                runtime: "grok".into(),
                message: "Grok Build did not report any available models".into(),
            });
        }
        Ok(models)
    }

    pub fn is_auth_failure_output(output: &str) -> bool {
        let lower = output.to_ascii_lowercase();
        [
            "unauthenticated",
            "unauthorized",
            "invalid api key",
            "not logged in",
            "sign in",
            "401",
            "authentication",
        ]
        .iter()
        .any(|needle| lower.contains(needle))
    }
}

impl AcpDialect for GrokDialect {
    fn runtime(&self) -> RuntimeKind {
        RuntimeKind::Grok
    }

    fn display_name(&self) -> &'static str {
        "Grok Build"
    }

    fn unavailable_error_code(&self) -> &'static str {
        "grok_unavailable"
    }

    fn transform_worker_command(
        &self,
        base_command: &[String],
        permission: &str,
    ) -> RuntimeResult<Vec<String>> {
        let mut cmd = base_command.to_vec();
        if permission.trim() == "full-access" && !cmd.iter().any(|a| a == "--always-approve") {
            let Some(pos) = cmd.iter().skip(1).position(|a| a == "agent").map(|i| i + 2) else {
                return Err(RuntimeError::Configuration {
                    runtime: "grok".into(),
                    message: "Grok full access requires the agent subcommand".into(),
                });
            };
            cmd.insert(pos, "--always-approve".to_string());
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
            "_meta": { "rules": system_prompt_append }
        })
    }

    fn parse_open_state(&self, _init_result: &Value, resume_result: &Value) -> AcpOpenState {
        let Some(snapshot) =
            parse_config_options(resume_result.get("configOptions"), "reasoning_effort")
        else {
            return AcpOpenState::default();
        };
        let available_models = snapshot
            .models
            .into_iter()
            .map(|mut opt| {
                if Some(opt.model_id.as_str()) == snapshot.current_model_id.as_deref() {
                    opt.default_reasoning_effort = snapshot.current_thought_level.clone();
                    opt.supported_reasoning_efforts = snapshot.thought_levels.clone();
                }
                opt
            })
            .collect::<Vec<_>>();
        let config_model_ids = available_models
            .iter()
            .map(|m| m.model_id.clone())
            .collect();
        AcpOpenState {
            current_model_id: snapshot.current_model_id,
            current_reasoning_effort: snapshot.current_thought_level,
            available_models,
            config_model_ids,
            thought_levels: snapshot.thought_levels,
        }
    }

    fn apply_mode<'a>(
        &'a self,
        _rpc: &'a AcpRpcClient,
        _session_id: &'a str,
        mode: &'a str,
    ) -> BoxFuture<'a, RuntimeResult<()>> {
        let mode = mode.to_string();
        Box::pin(async move {
            Err(RuntimeError::RpcRejected {
                runtime: "grok".into(),
                code: -32602,
                message: format!("Unsupported Grok Build session mode: {mode}"),
                data: None,
            })
        })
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
                if state.current_model_id.as_deref() != Some(target_model) {
                    let resp = rpc
                        .call(
                            "session/set_config_option",
                            json!({
                                "sessionId": session_id,
                                "configId": "model",
                                "value": target_model,
                            }),
                        )
                        .await?;
                    if resp.get("configOptions").is_some() {
                        state = self.parse_open_state(&Value::Null, &resp);
                    } else {
                        state.current_model_id = Some(target_model.to_string());
                    }
                }
            }
            if let Some(effort) = reasoning_effort {
                if state.current_reasoning_effort.as_deref() != Some(effort) {
                    if !state.thought_levels.iter().any(|l| l == effort) {
                        return Err(RuntimeError::RpcRejected {
                            runtime: "grok".into(),
                            code: -32602,
                            message: "Unsupported Grok Build reasoning effort".into(),
                            data: None,
                        });
                    }
                    let resp = rpc
                        .call(
                            "session/set_config_option",
                            json!({
                                "sessionId": session_id,
                                "configId": "reasoning_effort",
                                "value": effort,
                            }),
                        )
                        .await?;
                    if resp.get("configOptions").is_some() {
                        state = self.parse_open_state(&Value::Null, &resp);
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
                    runtime: "grok".into(),
                    message: "Grok ACP command cannot be blank".into(),
                });
            };
            let env = child_environment(env_overrides);
            let resolved = resolve_executable_in_env(
                program,
                Some(conflua_domain::models::AgentRuntime::Grok),
                &env,
            );
            let mut cmd = tokio::process::Command::new(&resolved);
            cmd.args(["--no-auto-update", "models"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            apply_clean_tokio_env(&mut cmd, &env);
            configure_tokio_process_group(&mut cmd);
            let output = tokio::time::timeout(timeout, cmd.output())
                .await
                .map_err(|_| RuntimeError::Timeout {
                    runtime: "grok".into(),
                    operation: "models".into(),
                })?
                .map_err(|err| RuntimeError::Process {
                    runtime: "grok".into(),
                    message: format!("failed to spawn Grok models command {resolved:?}: {err}"),
                })?;
            if !output.status.success() {
                let combined = format!(
                    "{}\n{}",
                    String::from_utf8_lossy(&output.stderr),
                    String::from_utf8_lossy(&output.stdout)
                );
                let msg = if Self::is_auth_failure_output(&combined) {
                    "Grok Build 认证失败，请检查 CLI 登录状态".to_string()
                } else {
                    "Unable to list Grok Build models".to_string()
                };
                return Err(RuntimeError::Disconnected {
                    runtime: "grok".into(),
                    message: msg,
                });
            }
            let stdout = String::from_utf8_lossy(&output.stdout);
            let slugs = Self::parse_cli_models_output(&stdout)?;
            Ok(slugs
                .into_iter()
                .map(|slug| AcpModelOption {
                    name: slug.clone(),
                    model_id: slug,
                    default_reasoning_effort: None,
                    supported_reasoning_efforts: Vec::new(),
                })
                .collect())
        })
    }
}
