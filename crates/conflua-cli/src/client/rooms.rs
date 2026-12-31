use std::collections::BTreeMap;

use reqwest::Method;
use serde_json::{json, Map, Value};
use url::form_urlencoded;

use super::{
    agent_preferences_patch, format_params, nonempty_string, segment, ClientResult, ConfluaClient,
    ConfluaClientError, HttpTimeoutProfile,
};

fn room_path(room_id: &str) -> String {
    format!("/api/room/{}", segment(room_id))
}

#[derive(Debug, Default, Clone)]
pub struct PreferencesUpdate {
    pub language: Option<String>,
    pub theme: Option<String>,
    pub user_name: Option<String>,
    pub codex_path: Option<String>,
    pub codex_permission: Option<String>,
    pub codex_models: Option<Vec<String>>,
    pub codex_default_model: Option<String>,
    pub codex_model_reasoning_efforts: Option<BTreeMap<String, String>>,
    pub codex_https_proxy: Option<String>,
    pub antigravity_path: Option<String>,
    pub antigravity_permission: Option<String>,
    pub antigravity_models: Option<Vec<String>>,
    pub antigravity_default_model: Option<String>,
    pub antigravity_model_reasoning_efforts: Option<BTreeMap<String, String>>,
    pub antigravity_https_proxy: Option<String>,
    pub grok_path: Option<String>,
    pub grok_permission: Option<String>,
    pub grok_models: Option<Vec<String>>,
    pub grok_default_model: Option<String>,
    pub grok_model_reasoning_efforts: Option<BTreeMap<String, String>>,
    pub grok_https_proxy: Option<String>,
    pub claude_path: Option<String>,
    pub claude_permission: Option<String>,
    pub claude_models: Option<Vec<String>>,
    pub claude_default_model: Option<String>,
    pub claude_model_reasoning_efforts: Option<BTreeMap<String, String>>,
    pub claude_https_proxy: Option<String>,
}

impl ConfluaClient {
    pub async fn preferences_get(&self) -> ClientResult {
        self.request(
            Method::GET,
            "/api/preferences",
            None,
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn preferences_update(&self, update: PreferencesUpdate) -> ClientResult {
        let mut body = Map::new();
        if let Some(v) = update.language {
            body.insert("language".into(), json!(v));
        }
        if let Some(v) = update.theme {
            body.insert("theme".into(), json!(v));
        }
        if let Some(v) = update.user_name {
            body.insert("userName".into(), json!(v));
        }

        let mut agents = Map::new();
        for (name, patch) in [
            (
                "codex",
                agent_preferences_patch(
                    update.codex_path.as_deref(),
                    update.codex_permission.as_deref(),
                    update.codex_models.as_deref(),
                    update.codex_default_model.as_deref(),
                    update.codex_model_reasoning_efforts.as_ref(),
                    update.codex_https_proxy.as_deref(),
                ),
            ),
            (
                "antigravity",
                agent_preferences_patch(
                    update.antigravity_path.as_deref(),
                    update.antigravity_permission.as_deref(),
                    update.antigravity_models.as_deref(),
                    update.antigravity_default_model.as_deref(),
                    update.antigravity_model_reasoning_efforts.as_ref(),
                    update.antigravity_https_proxy.as_deref(),
                ),
            ),
            (
                "grok",
                agent_preferences_patch(
                    update.grok_path.as_deref(),
                    update.grok_permission.as_deref(),
                    update.grok_models.as_deref(),
                    update.grok_default_model.as_deref(),
                    update.grok_model_reasoning_efforts.as_ref(),
                    update.grok_https_proxy.as_deref(),
                ),
            ),
            (
                "claude",
                agent_preferences_patch(
                    update.claude_path.as_deref(),
                    update.claude_permission.as_deref(),
                    update.claude_models.as_deref(),
                    update.claude_default_model.as_deref(),
                    update.claude_model_reasoning_efforts.as_ref(),
                    update.claude_https_proxy.as_deref(),
                ),
            ),
        ] {
            if let Some(val) = patch {
                agents.insert(name.into(), val);
            }
        }
        if !agents.is_empty() {
            body.insert("agents".into(), Value::Object(agents));
        }
        if body.is_empty() {
            return Err(ConfluaClientError::new(
                2,
                "update_fields_required",
                "请指定要更新的偏好设置",
            ));
        }

        self.request(
            Method::PATCH,
            "/api/preferences",
            None,
            Some(&Value::Object(body)),
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn preferences_apply_codex_proxy(&self, confirmed: bool) -> ClientResult {
        if !confirmed {
            return Err(ConfluaClientError::new(
                2,
                "confirmation_required",
                "重启共享 Codex daemon 可能中断运行中会话，请先向用户确认后再执行",
            ));
        }
        self.request(
            Method::POST,
            "/api/preferences/codex-proxy/apply",
            None,
            Some(&json!({ "confirmed": true })),
            HttpTimeoutProfile::Runtime,
            None,
        )
        .await
    }

    pub async fn channel_skills(
        &self,
        force_reload: bool,
        runtime: Option<&str>,
        runtimes: Option<&[String]>,
    ) -> ClientResult {
        let mut selected: Vec<String> = Vec::new();
        if let Some(items) = runtimes {
            for item in items {
                if !selected.contains(item) {
                    selected.push(item.clone());
                }
            }
        }
        if let Some(item) = runtime {
            if !selected.iter().any(|s| s == item) {
                selected.push(item.to_string());
            }
        }
        let path = format!("{}/skills", self.channel_path()?);
        if selected.len() <= 1 {
            let params = format_params(vec![
                (
                    "force_reload",
                    if force_reload {
                        Some("true".to_string())
                    } else {
                        None
                    },
                ),
                ("runtime", selected.into_iter().next()),
            ]);
            let params_opt = if params.is_empty() {
                None
            } else {
                Some(params.as_slice())
            };
            return self
                .request(
                    Method::GET,
                    &path,
                    params_opt,
                    None,
                    HttpTimeoutProfile::Runtime,
                    None,
                )
                .await;
        }

        let mut serializer = form_urlencoded::Serializer::new(String::new());
        if force_reload {
            serializer.append_pair("force_reload", "true");
        }
        for item in &selected {
            serializer.append_pair("runtime", item);
        }
        let query_path = format!("{path}?{}", serializer.finish());
        self.request(
            Method::GET,
            &query_path,
            None,
            None,
            HttpTimeoutProfile::Runtime,
            None,
        )
        .await
    }

    pub async fn room_list(&self) -> ClientResult {
        self.request(
            Method::GET,
            "/api/room",
            None,
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn room_worktree_context(&self, room_id: &str) -> ClientResult {
        self.request(
            Method::GET,
            &format!("{}/worktree-context", room_path(room_id)),
            None,
            None,
            HttpTimeoutProfile::Runtime,
            None,
        )
        .await
    }

    pub async fn channel_list(
        &self,
        room_id: &str,
        status: &str,
        keyword: Option<&str>,
        limit: Option<i64>,
        offset: Option<i64>,
    ) -> ClientResult {
        let params = format_params(vec![
            (
                "status",
                if status != "active" {
                    Some(status.to_string())
                } else {
                    None
                },
            ),
            ("keyword", keyword.map(ToOwned::to_owned)),
            ("limit", limit.map(|v| v.to_string())),
            ("offset", offset.map(|v| v.to_string())),
        ]);
        let params_opt = if params.is_empty() {
            None
        } else {
            Some(params.as_slice())
        };
        self.request(
            Method::GET,
            &format!("{}/channel", room_path(room_id)),
            params_opt,
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn channel_get(&self, channel_id: &str) -> ClientResult {
        self.request(
            Method::GET,
            &format!("/api/channel/{}", segment(channel_id)),
            None,
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn channel_worktree_removal_preview(&self, channel_id: &str) -> ClientResult {
        self.request(
            Method::GET,
            &format!(
                "/api/channel/{}/worktree-removal-preview",
                segment(channel_id)
            ),
            None,
            None,
            HttpTimeoutProfile::Runtime,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn channel_create(
        &self,
        room_id: &str,
        name: &str,
        use_worktree: bool,
        description: &str,
        channel_id: Option<&str>,
        worktree_name: Option<&str>,
        base_branch: Option<&str>,
    ) -> ClientResult {
        let path = format!("{}/channel", room_path(room_id));
        let resolved_id = match channel_id {
            Some(id) => id.to_string(),
            None => {
                let issued = self
                    .request(
                        Method::POST,
                        &format!("{path}/issue-id"),
                        None,
                        None,
                        HttpTimeoutProfile::Fast,
                        None,
                    )
                    .await?;
                nonempty_string(issued.data.get("channelId")).ok_or_else(|| {
                    ConfluaClientError::new(4, "invalid_response", "Conflua 未返回频道编号")
                        .with_request_id(issued.request_id)
                })?
            }
        };

        let mut body = Map::new();
        body.insert("name".into(), json!(name));
        body.insert("description".into(), json!(description));
        body.insert("useWorktree".into(), json!(use_worktree));
        body.insert("channelId".into(), json!(resolved_id));
        if let Some(wt_name) = worktree_name {
            body.insert("worktreeName".into(), json!(wt_name));
        }
        if let Some(base) = base_branch {
            body.insert("baseBranch".into(), json!(base));
        }

        let profile = if use_worktree {
            HttpTimeoutProfile::Runtime
        } else {
            HttpTimeoutProfile::Fast
        };
        match self
            .request(
                Method::POST,
                &path,
                None,
                Some(&Value::Object(body)),
                profile,
                None,
            )
            .await
        {
            Ok(res) => Ok(res),
            Err(mut exc) => {
                exc.error.insert("channelId".into(), json!(resolved_id));
                Err(exc)
            }
        }
    }

    pub async fn channel_archive(&self, channel_id: &str, close_session: bool) -> ClientResult {
        let body = if !close_session {
            Some(json!({ "closeSession": false }))
        } else {
            None
        };
        let profile = if close_session {
            HttpTimeoutProfile::BatchRuntime
        } else {
            HttpTimeoutProfile::Fast
        };
        self.request(
            Method::POST,
            &format!("/api/channel/{}/archive", segment(channel_id)),
            None,
            body.as_ref(),
            profile,
            None,
        )
        .await
    }

    pub async fn channel_unarchive(&self, channel_id: &str, name: Option<&str>) -> ClientResult {
        let body = name.map(|n| json!({ "name": n }));
        self.request(
            Method::POST,
            &format!("/api/channel/{}/unarchive", segment(channel_id)),
            None,
            body.as_ref(),
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn channel_update(
        &self,
        channel_id: &str,
        name: &str,
        description: &str,
    ) -> ClientResult {
        self.request(
            Method::PATCH,
            &format!("/api/channel/{}", segment(channel_id)),
            None,
            Some(&json!({ "name": name, "description": description })),
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn channel_delete(
        &self,
        channel_id: &str,
        close_session: bool,
        remove_worktree: bool,
        delete_branch: bool,
        force_delete_branch: bool,
    ) -> ClientResult {
        let params = format_params(vec![
            (
                "close_session",
                if !close_session {
                    Some("false".into())
                } else {
                    None
                },
            ),
            (
                "remove_worktree",
                if remove_worktree {
                    Some("true".into())
                } else {
                    None
                },
            ),
            (
                "delete_branch",
                if delete_branch {
                    Some("true".into())
                } else {
                    None
                },
            ),
            (
                "force_delete_branch",
                if force_delete_branch {
                    Some("true".into())
                } else {
                    None
                },
            ),
        ]);
        let params_opt = if params.is_empty() {
            None
        } else {
            Some(params.as_slice())
        };
        let profile = if close_session || remove_worktree {
            HttpTimeoutProfile::BatchRuntime
        } else {
            HttpTimeoutProfile::Fast
        };
        self.request(
            Method::DELETE,
            &format!("/api/channel/{}", segment(channel_id)),
            params_opt,
            None,
            profile,
            None,
        )
        .await
    }

    pub async fn room_create(&self, name: &str, workspace_path: &str) -> ClientResult {
        self.request(
            Method::POST,
            "/api/room",
            None,
            Some(&json!({ "name": name, "workspacePath": workspace_path })),
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn room_update(
        &self,
        room_id: &str,
        name: &str,
        workspace_path: Option<&str>,
    ) -> ClientResult {
        self.request(
            Method::PATCH,
            &room_path(room_id),
            None,
            Some(&json!({ "name": name, "workspacePath": workspace_path })),
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn room_delete(&self, room_id: &str, close_session: bool) -> ClientResult {
        let params = format_params(vec![(
            "close_session",
            if !close_session {
                Some("false".into())
            } else {
                None
            },
        )]);
        let params_opt = if params.is_empty() {
            None
        } else {
            Some(params.as_slice())
        };
        let profile = if close_session {
            HttpTimeoutProfile::BatchRuntime
        } else {
            HttpTimeoutProfile::Fast
        };
        self.request(
            Method::DELETE,
            &room_path(room_id),
            params_opt,
            None,
            profile,
            None,
        )
        .await
    }

    pub async fn channel_clear(&self) -> ClientResult {
        self.request(
            Method::POST,
            &format!("{}/clear", self.channel_path()?),
            None,
            None,
            HttpTimeoutProfile::Runtime,
            None,
        )
        .await
    }

    pub async fn channel_snapshot(
        &self,
        member_id: Option<&str>,
        before_seq: Option<i64>,
        limit: i64,
        keyword: Option<&str>,
    ) -> ClientResult {
        let params = format_params(vec![
            ("member_id", member_id.map(ToOwned::to_owned)),
            ("keyword", keyword.map(ToOwned::to_owned)),
            ("before_seq", before_seq.map(|v| v.to_string())),
            ("limit", Some(limit.to_string())),
        ]);
        self.request(
            Method::GET,
            &format!("{}/snapshot", self.channel_path()?),
            Some(params.as_slice()),
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn channel_metadata(&self) -> ClientResult {
        self.request(
            Method::GET,
            &format!("{}/metadata", self.channel_path()?),
            None,
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn channel_activity(&self) -> ClientResult {
        self.request(
            Method::GET,
            &format!("{}/activity", self.channel_path()?),
            None,
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn channel_events(&self, after_event_id: i64, limit: i64) -> ClientResult {
        let params = format_params(vec![
            ("after_event_id", Some(after_event_id.to_string())),
            ("limit", Some(limit.to_string())),
        ]);
        self.request(
            Method::GET,
            &format!("{}/event", self.channel_path()?),
            Some(params.as_slice()),
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }
}
