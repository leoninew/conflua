use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

use crate::claude::ClaudeError;
use crate::traits::{
    apply_allowed_models_to_catalog, filter_allowed_models, AgentRuntimeAdapter, ModelInfo,
    RuntimeError, RuntimeKind, RuntimeResult, SessionInfo, SessionModelCatalog, SessionModelOption,
    SessionStatus,
};

use super::*;

impl RuntimeManager {
    pub(super) async fn find_session_in_runtime(
        &self,
        cached: &CachedAdapters,
        kind: RuntimeKind,
        session_id: &str,
    ) -> RuntimeResult<Option<SessionInfo>> {
        match kind {
            RuntimeKind::Codex => match cached.codex.read_thread(session_id).await {
                Ok(info) => Ok(Some(info)),
                Err(err) if Self::is_codex_session_missing_error(&err) => {
                    let sessions = cached.codex.list_sessions(None).await?;
                    Ok(sessions
                        .into_iter()
                        .find(|s| Self::same_session_id(&s.id, session_id)))
                }
                Err(err) => Err(err),
            },
            RuntimeKind::Antigravity => {
                if let Some(snap) = cached.agy.live_session_snapshot(session_id) {
                    return Ok(Some(snap));
                }
                let sessions = cached.agy.list_sessions(None).await?;
                Ok(sessions
                    .into_iter()
                    .find(|s| Self::same_session_id(&s.id, session_id)))
            }
            RuntimeKind::Grok => {
                if let Some(snap) = cached.grok.live_session_snapshot(session_id) {
                    return Ok(Some(snap));
                }
                let sessions = cached.grok.list_sessions(None).await?;
                Ok(sessions
                    .into_iter()
                    .find(|s| Self::same_session_id(&s.id, session_id)))
            }
            RuntimeKind::Claude => {
                Ok(cached
                    .claude
                    .find_session_async(session_id)
                    .await
                    .map(|c| SessionInfo {
                        id: c.id,
                        runtime: RuntimeKind::Claude,
                        provider: if c.provider.trim().is_empty() {
                            "claude".into()
                        } else {
                            c.provider
                        },
                        name: c.name,
                        status: match c.status.as_str() {
                            "active" | "busy" => SessionStatus::Active,
                            "idle" => SessionStatus::Idle,
                            "offline" => SessionStatus::Offline,
                            "error" => SessionStatus::Error,
                            _ => SessionStatus::Unavailable,
                        },
                        archived: false,
                        model: c.model,
                        reasoning_effort: c.reasoning_effort,
                        cwd: c.cwd,
                        updated_at: None,
                        extra: Value::Null,
                    }))
            }
        }
    }

    pub async fn find_session(
        &self,
        session_id: &str,
        runtime: Option<RuntimeKind>,
    ) -> RuntimeResult<Option<SessionInfo>> {
        let cached = self.snapshot_adapters();
        if let Some(kind) = runtime {
            let found = self
                .find_session_in_runtime(&cached, kind, session_id)
                .await?;
            if let Some(ref info) = found {
                self.remember_session_runtime(&info.id, kind);
            }
            return Ok(found);
        }

        let primary = self.runtime_for_session(session_id);
        let mut candidates = Vec::with_capacity(4);
        candidates.push(primary);
        for kind in [
            RuntimeKind::Codex,
            RuntimeKind::Antigravity,
            RuntimeKind::Grok,
            RuntimeKind::Claude,
        ] {
            if !candidates.contains(&kind) {
                candidates.push(kind);
            }
        }

        let mut last_error: Option<RuntimeError> = None;
        for kind in candidates {
            match self
                .find_session_in_runtime(&cached, kind, session_id)
                .await
            {
                Ok(Some(info)) => {
                    self.remember_session_runtime(&info.id, kind);
                    return Ok(Some(info));
                }
                Ok(None) => {}
                Err(err) => {
                    last_error = Some(err);
                }
            }
        }

        if let Some(err) = last_error {
            return Err(err);
        }
        Ok(None)
    }

    /// Return the subset of `session_ids` currently connected/live on their respective runtimes.
    pub async fn connected_sessions(
        &self,
        session_ids: &[String],
    ) -> RuntimeResult<HashSet<String>> {
        if session_ids.is_empty() {
            return Ok(HashSet::new());
        }
        let cached = self.snapshot_adapters();
        let mut by_rt: HashMap<RuntimeKind, Vec<String>> = HashMap::new();
        for sid in session_ids {
            by_rt
                .entry(self.runtime_for_session(sid))
                .or_default()
                .push(sid.clone());
        }
        let mut connected = HashSet::new();
        for (kind, ids) in by_rt {
            match kind {
                RuntimeKind::Codex => {
                    let found = cached.codex.connected_thread_ids(&ids).await?;
                    connected.extend(found);
                }
                RuntimeKind::Antigravity => {
                    let active = cached.agy.active_worker_session_ids();
                    for sid in ids {
                        if active.iter().any(|a| Self::same_session_id(a, &sid)) {
                            connected.insert(sid);
                        }
                    }
                }
                RuntimeKind::Grok => {
                    let active = cached.grok.active_worker_session_ids();
                    for sid in ids {
                        if active.iter().any(|a| Self::same_session_id(a, &sid)) {
                            connected.insert(sid);
                        }
                    }
                }
                RuntimeKind::Claude => {
                    let active = cached.claude.active_worker_session_ids();
                    for sid in ids {
                        if active.iter().any(|a| Self::same_session_id(a, &sid)) {
                            connected.insert(sid);
                        }
                    }
                }
            }
        }
        Ok(connected)
    }

    /// Return all currently active hosted/managed session IDs across Codex, ACP, and Claude workers.
    pub fn active_managed_session_ids(&self) -> Vec<String> {
        let cached = self.snapshot_adapters();
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for (kind, ids) in [
            (
                RuntimeKind::Codex,
                cached.codex.active_managed_session_ids(),
            ),
            (
                RuntimeKind::Antigravity,
                cached.agy.active_worker_session_ids(),
            ),
            (RuntimeKind::Grok, cached.grok.active_worker_session_ids()),
            (
                RuntimeKind::Claude,
                cached.claude.active_worker_session_ids(),
            ),
        ] {
            for sid in ids {
                self.remember_session_runtime(&sid, kind);
                let key = sid.to_ascii_lowercase();
                if seen.insert(key) {
                    out.push(sid);
                }
            }
        }
        out
    }

    pub async fn list_sessions(
        &self,
        kind: RuntimeKind,
        cwd: Option<&str>,
    ) -> RuntimeResult<Vec<SessionInfo>> {
        let cached = self.snapshot_adapters();
        let sessions = match kind {
            RuntimeKind::Codex => cached.codex.list_sessions(cwd).await?,
            RuntimeKind::Antigravity => cached.agy.list_sessions(cwd).await?,
            RuntimeKind::Grok => cached.grok.list_sessions(cwd).await?,
            RuntimeKind::Claude => cached
                .claude
                .list_sessions_async(cwd)
                .await
                .into_iter()
                .map(|c| SessionInfo {
                    id: c.id,
                    runtime: RuntimeKind::Claude,
                    provider: "claude".into(),
                    name: c.name,
                    status: match c.status.as_str() {
                        "active" | "busy" => SessionStatus::Active,
                        "idle" => SessionStatus::Idle,
                        "offline" => SessionStatus::Offline,
                        "error" => SessionStatus::Error,
                        _ => SessionStatus::Unavailable,
                    },
                    archived: false,
                    model: c.model,
                    reasoning_effort: None,
                    cwd: c.cwd,
                    updated_at: None,
                    extra: Value::Null,
                })
                .collect(),
        };
        for s in &sessions {
            self.remember_session_runtime(&s.id, kind);
        }
        Ok(sessions)
    }

    pub async fn list_models(
        &self,
        kind: RuntimeKind,
        session_id: Option<&str>,
    ) -> RuntimeResult<Vec<ModelInfo>> {
        let cached = self.snapshot_adapters();
        match kind {
            RuntimeKind::Codex => cached.codex.list_models(session_id).await,
            RuntimeKind::Antigravity => cached.agy.list_models(session_id).await,
            RuntimeKind::Grok => cached.grok.list_models(session_id).await,
            RuntimeKind::Claude => {
                let raw_models =
                    if let Some(sid) = session_id {
                        cached
                            .claude
                            .model_catalog(sid)
                            .await
                            .map(|c| c.models)
                            .map_err(|e| RuntimeError::Disconnected {
                                runtime: "claude".into(),
                                message: e.to_string(),
                            })?
                    } else {
                        cached.claude.list_models().await.map_err(|e| {
                            RuntimeError::Disconnected {
                                runtime: "claude".into(),
                                message: e.to_string(),
                            }
                        })?
                    };
                Ok(raw_models
                    .into_iter()
                    .map(|m| ModelInfo {
                        model_id: m.model,
                        name: m.display_name,
                        description: m.description,
                        default_reasoning_effort: m.default_reasoning_effort,
                        supported_reasoning_efforts: m.supported_reasoning_efforts,
                        is_default: false,
                    })
                    .collect())
            }
        }
    }

    pub async fn list_session_model_options(
        &self,
        kind: RuntimeKind,
        include_all: bool,
    ) -> RuntimeResult<Vec<SessionModelOption>> {
        let mut options: Vec<SessionModelOption> = self
            .list_models(kind, None)
            .await?
            .into_iter()
            .map(SessionModelOption::from)
            .collect();
        let allowed = self.allowed_models(kind);
        if include_all {
            let selectable_ids: Vec<String> = if allowed.is_empty() {
                options.iter().map(|o| o.model.clone()).collect()
            } else {
                filter_allowed_models(&options, &allowed)
                    .into_iter()
                    .map(|o| o.model)
                    .collect()
            };
            self.decorate_model_options(kind, &mut options, &selectable_ids);
            Ok(options)
        } else {
            let mut filtered = filter_allowed_models(&options, &allowed);
            let selectable_ids: Vec<String> = filtered.iter().map(|o| o.model.clone()).collect();
            self.decorate_model_options(kind, &mut filtered, &selectable_ids);
            Ok(filtered)
        }
    }

    pub async fn model_catalog(
        &self,
        kind: RuntimeKind,
        session_id: &str,
        cwd: Option<&str>,
        stored_model: Option<&str>,
        stored_provider: Option<&str>,
    ) -> RuntimeResult<SessionModelCatalog> {
        self.model_catalog_with_effort(kind, session_id, cwd, stored_model, stored_provider, None)
            .await
    }

    pub async fn model_catalog_with_effort(
        &self,
        kind: RuntimeKind,
        session_id: &str,
        cwd: Option<&str>,
        stored_model: Option<&str>,
        stored_provider: Option<&str>,
        stored_reasoning_effort: Option<&str>,
    ) -> RuntimeResult<SessionModelCatalog> {
        self.remember_session_runtime(session_id, kind);
        let cached = self.snapshot_adapters();
        self.sync_prompt_mode_to_adapters(&cached, session_id);
        let catalog = match kind {
            RuntimeKind::Antigravity => {
                let (current_model, current_effort, models) = cached
                    .agy
                    .session_model_state_with_effort(session_id, cwd, stored_reasoning_effort)
                    .await?;
                SessionModelCatalog {
                    session_id: session_id.to_string(),
                    provider: "antigravity".to_string(),
                    current_model: current_model.or_else(|| stored_model.map(ToOwned::to_owned)),
                    current_model_display_name: None,
                    current_reasoning_effort: current_effort,
                    current_model_reasoning_efforts: Vec::new(),
                    models: models.into_iter().map(SessionModelOption::from).collect(),
                }
            }
            RuntimeKind::Grok => {
                let (current_model, current_effort, models) = cached
                    .grok
                    .session_model_state_with_effort(session_id, cwd, stored_reasoning_effort)
                    .await?;
                SessionModelCatalog {
                    session_id: session_id.to_string(),
                    provider: "grok".to_string(),
                    current_model: current_model.or_else(|| stored_model.map(ToOwned::to_owned)),
                    current_model_display_name: None,
                    current_reasoning_effort: current_effort,
                    current_model_reasoning_efforts: Vec::new(),
                    models: models.into_iter().map(SessionModelOption::from).collect(),
                }
            }
            RuntimeKind::Codex => {
                let thread_info =
                    cached
                        .codex
                        .read_thread(session_id)
                        .await
                        .map_err(|err| match err {
                            RuntimeError::SessionUnavailable { .. }
                            | RuntimeError::RpcRejected { .. } => RuntimeError::RpcRejected {
                                runtime: "codex".into(),
                                code: -32000,
                                message: "会话当前不可用".into(),
                                data: Some(
                                    json!({ "confluaCode": "session_model_target_unavailable" }),
                                ),
                            },
                            other => other,
                        })?;
                if !thread_info.is_usable() {
                    return Err(RuntimeError::RpcRejected {
                        runtime: "codex".into(),
                        code: -32000,
                        message: "会话当前不可用".into(),
                        data: Some(json!({ "confluaCode": "session_model_target_unavailable" })),
                    });
                }
                let provider = if !thread_info.provider.trim().is_empty() {
                    thread_info.provider.clone()
                } else {
                    stored_provider
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned)
                        .unwrap_or_else(|| "openai".to_string())
                };
                let mut models = cached
                    .codex
                    .list_models_for_provider(Some(&provider))
                    .await?;
                if models.is_empty() {
                    models = cached.codex.list_models_for_provider(None).await?;
                }
                let current_model = thread_info
                    .model
                    .clone()
                    .or_else(|| stored_model.map(ToOwned::to_owned));
                let current_effort = thread_info.reasoning_effort.clone();
                SessionModelCatalog {
                    session_id: session_id.to_string(),
                    provider,
                    current_model,
                    current_model_display_name: None,
                    current_reasoning_effort: current_effort,
                    current_model_reasoning_efforts: Vec::new(),
                    models: models.into_iter().map(SessionModelOption::from).collect(),
                }
            }
            RuntimeKind::Claude => {
                let c = cached
                    .claude
                    .model_catalog_with_cwd_and_effort(
                        session_id,
                        cwd,
                        stored_reasoning_effort.map(ToOwned::to_owned),
                    )
                    .await
                    .map_err(|e| RuntimeError::Disconnected {
                        runtime: "claude".into(),
                        message: e.to_string(),
                    })?;
                SessionModelCatalog {
                    session_id: c.session_id,
                    provider: c.provider,
                    current_model: c
                        .current_model
                        .or_else(|| stored_model.map(ToOwned::to_owned)),
                    current_model_display_name: None,
                    current_reasoning_effort: c.current_reasoning_effort,
                    current_model_reasoning_efforts: Vec::new(),
                    models: c
                        .models
                        .into_iter()
                        .map(|m| SessionModelOption {
                            id: m.id,
                            model: m.model,
                            display_name: m.display_name,
                            description: m.description,
                            default_reasoning_effort: m.default_reasoning_effort,
                            supported_reasoning_efforts: m.supported_reasoning_efforts,
                            is_default: false,
                            configured_reasoning_effort: None,
                            effective_reasoning_effort: None,
                        })
                        .collect(),
                }
            }
        };
        let mut filtered = apply_allowed_models_to_catalog(catalog, &self.allowed_models(kind));
        let selectable_ids: Vec<String> = filtered.models.iter().map(|o| o.model.clone()).collect();
        self.decorate_model_options(kind, &mut filtered.models, &selectable_ids);
        Ok(filtered)
    }

    pub async fn update_member_model_catalog(
        &self,
        kind: RuntimeKind,
        session_id: &str,
        cwd: Option<&str>,
        model: Option<&str>,
        reasoning_effort: Option<&str>,
    ) -> RuntimeResult<SessionModelCatalog> {
        self.remember_session_runtime(session_id, kind);
        let cached = self.snapshot_adapters();
        self.sync_prompt_mode_to_adapters(&cached, session_id);
        let catalog = match kind {
            RuntimeKind::Antigravity => {
                let (current_model, current_effort, models) = cached
                    .agy
                    .update_session_model_state(session_id, cwd, model, reasoning_effort)
                    .await?;
                SessionModelCatalog {
                    session_id: session_id.to_string(),
                    provider: "antigravity".to_string(),
                    current_model,
                    current_model_display_name: None,
                    current_reasoning_effort: current_effort,
                    current_model_reasoning_efforts: Vec::new(),
                    models: models.into_iter().map(SessionModelOption::from).collect(),
                }
            }
            RuntimeKind::Grok => {
                let (current_model, current_effort, models) = cached
                    .grok
                    .update_session_model_state(session_id, cwd, model, reasoning_effort)
                    .await?;
                SessionModelCatalog {
                    session_id: session_id.to_string(),
                    provider: "grok".to_string(),
                    current_model,
                    current_model_display_name: None,
                    current_reasoning_effort: current_effort,
                    current_model_reasoning_efforts: Vec::new(),
                    models: models.into_iter().map(SessionModelOption::from).collect(),
                }
            }
            RuntimeKind::Codex => {
                let updated = cached
                    .codex
                    .update_session_model_with_cwd(session_id, cwd, model, reasoning_effort)
                    .await?;
                let mut models = cached
                    .codex
                    .list_models_for_provider(Some(&updated.provider))
                    .await?;
                if models.is_empty() {
                    models = cached.codex.list_models_for_provider(None).await?;
                }
                SessionModelCatalog {
                    session_id: session_id.to_string(),
                    provider: updated.provider,
                    current_model: updated.model.or_else(|| model.map(ToOwned::to_owned)),
                    current_model_display_name: None,
                    current_reasoning_effort: updated
                        .reasoning_effort
                        .or_else(|| reasoning_effort.map(ToOwned::to_owned)),
                    current_model_reasoning_efforts: Vec::new(),
                    models: models.into_iter().map(SessionModelOption::from).collect(),
                }
            }
            RuntimeKind::Claude => {
                let target_model = model.ok_or_else(|| RuntimeError::Configuration {
                    runtime: "claude".into(),
                    message: "Model is required for Claude session update".into(),
                })?;
                let c = cached
                    .claude
                    .update_model(session_id, cwd, target_model, reasoning_effort)
                    .await
                    .map_err(|e| match e {
                        ClaudeError::Rejected(msg) => {
                            let code = if msg.contains("session_model_not_available") {
                                "session_model_not_available"
                            } else {
                                "session_model_update_rejected"
                            };
                            RuntimeError::RpcRejected {
                                runtime: "claude".into(),
                                code: -32602,
                                message: msg,
                                data: Some(json!({ "confluaCode": code })),
                            }
                        }
                        ClaudeError::Timeout(msg) => RuntimeError::SubmissionUnknown {
                            runtime: "claude".into(),
                            method: "model_update".into(),
                            message: msg,
                        },
                        other => RuntimeError::Disconnected {
                            runtime: "claude".into(),
                            message: other.to_string(),
                        },
                    })?;
                SessionModelCatalog {
                    session_id: c.session_id,
                    provider: c.provider,
                    current_model: c.current_model,
                    current_model_display_name: None,
                    current_reasoning_effort: c.current_reasoning_effort,
                    current_model_reasoning_efforts: Vec::new(),
                    models: c
                        .models
                        .into_iter()
                        .map(|m| SessionModelOption {
                            id: m.id,
                            model: m.model,
                            display_name: m.display_name,
                            description: m.description,
                            default_reasoning_effort: m.default_reasoning_effort,
                            supported_reasoning_efforts: m.supported_reasoning_efforts,
                            is_default: false,
                            configured_reasoning_effort: None,
                            effective_reasoning_effort: None,
                        })
                        .collect(),
                }
            }
        };
        let mut filtered = apply_allowed_models_to_catalog(catalog, &self.allowed_models(kind));
        let selectable_ids: Vec<String> = filtered.models.iter().map(|o| o.model.clone()).collect();
        self.decorate_model_options(kind, &mut filtered.models, &selectable_ids);
        Ok(filtered)
    }
}
