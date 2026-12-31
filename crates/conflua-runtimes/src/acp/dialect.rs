use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};

use crate::acp::models::AcpModelOption;
use crate::acp::rpc::AcpRpcClient;
use crate::traits::{BoxFuture, RuntimeKind, RuntimeResult};

#[derive(Debug, Clone, Default)]
pub struct AcpOpenState {
    pub current_model_id: Option<String>,
    pub current_reasoning_effort: Option<String>,
    pub available_models: Vec<AcpModelOption>,
    pub config_model_ids: Vec<String>,
    pub thought_levels: Vec<String>,
}

/// Runtime-specific ACP dialect hooks plugged into `AcpRuntimeAdapter`.
pub trait AcpDialect: Send + Sync {
    fn runtime(&self) -> RuntimeKind;
    fn display_name(&self) -> &'static str;
    fn unavailable_error_code(&self) -> &'static str;

    fn child_env_defaults(&self) -> BTreeMap<String, String> {
        BTreeMap::new()
    }

    fn transform_worker_command(
        &self,
        base_command: &[String],
        _permission: &str,
    ) -> RuntimeResult<Vec<String>> {
        Ok(base_command.to_vec())
    }

    fn session_mode(&self, _permission: &str) -> Option<&'static str> {
        None
    }

    fn build_resume_params(
        &self,
        session_id: &str,
        cwd: &str,
        mcp_server: &Value,
        system_prompt_append: &str,
    ) -> Value;

    fn parse_open_state(&self, init_result: &Value, resume_result: &Value) -> AcpOpenState;

    fn apply_mode<'a>(
        &'a self,
        rpc: &'a AcpRpcClient,
        session_id: &'a str,
        mode: &'a str,
    ) -> BoxFuture<'a, RuntimeResult<()>>;

    fn apply_model_and_effort<'a>(
        &'a self,
        rpc: &'a AcpRpcClient,
        session_id: &'a str,
        state: AcpOpenState,
        model: Option<&'a str>,
        reasoning_effort: Option<&'a str>,
    ) -> BoxFuture<'a, RuntimeResult<AcpOpenState>>;

    fn load_cli_models<'a>(
        &'a self,
        _command: &'a [String],
        _timeout: Duration,
        _env_overrides: Option<&'a BTreeMap<String, String>>,
    ) -> BoxFuture<'a, RuntimeResult<Vec<AcpModelOption>>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

pub async fn apply_config_option_mode(
    rpc: &AcpRpcClient,
    session_id: &str,
    mode: &str,
) -> RuntimeResult<()> {
    let _ = rpc
        .call(
            "session/set_config_option",
            json!({
                "sessionId": session_id,
                "configId": "mode",
                "value": mode,
            }),
        )
        .await?;
    Ok(())
}
