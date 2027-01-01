use reqwest::Method;
use serde_json::{json, Map, Value};

use super::{
    format_params, segment, ApiResult, ClientResult, ConfluaClient, ConfluaClientError,
    HttpTimeoutProfile,
};

fn group_patch(
    name: Option<&str>,
    field: &str,
    group_id: Option<&str>,
    clear: bool,
    extra: Option<Map<String, Value>>,
) -> Result<Value, ConfluaClientError> {
    if group_id.is_some() && clear {
        return Err(ConfluaClientError::new(
            2,
            "conflicting_group_options",
            "不能同时选择分组和清空分组",
        ));
    }
    let mut body = extra.unwrap_or_default();
    if let Some(n) = name {
        body.insert("name".into(), json!(n));
    }
    if group_id.is_some() || clear {
        body.insert(field.into(), json!(group_id));
    }
    if body.is_empty() {
        return Err(ConfluaClientError::new(
            2,
            "update_fields_required",
            "请指定要更新的字段",
        ));
    }
    Ok(Value::Object(body))
}

impl ConfluaClient {
    pub(crate) async fn resolve_member_id(
        &self,
        member_id: Option<&str>,
    ) -> Result<String, ConfluaClientError> {
        if let Some(id) = member_id {
            return Ok(id.to_string());
        }
        let sid = self.session_id.as_deref().ok_or_else(|| {
            ConfluaClientError::new(2, "session_required", "当前调用没有会话上下文")
        })?;
        let result = self
            .request(
                Method::GET,
                &format!("{}/session/{}/member", self.channel_path()?, segment(sid)),
                None,
                None,
                HttpTimeoutProfile::Fast,
                None,
            )
            .await?;
        let id = result
            .data
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                ConfluaClientError::new(4, "invalid_response", "Conflua 未返回成员身份")
                    .with_request_id(result.request_id)
            })?;
        Ok(id.to_string())
    }

    pub async fn member_mcp(&self, member_id: &str) -> ClientResult {
        self.request(
            Method::GET,
            &format!("{}/mcp", self.member_path(member_id)?),
            None,
            None,
            HttpTimeoutProfile::Runtime,
            None,
        )
        .await
    }

    pub async fn member_list(&self) -> ClientResult {
        let result = self.channel_metadata().await?;
        let members = Self::rows(&result, "members")?.clone();
        Ok(ApiResult::new(Value::Array(members), result.request_id))
    }

    pub async fn member_sessions(&self, runtime: &str) -> ClientResult {
        let params = format_params(vec![(
            "runtime",
            if runtime != "codex" {
                Some(runtime.to_string())
            } else {
                None
            },
        )]);
        let params_opt = if params.is_empty() {
            None
        } else {
            Some(params.as_slice())
        };
        self.request(
            Method::GET,
            &format!("{}/session", self.channel_path()?),
            params_opt,
            None,
            HttpTimeoutProfile::Runtime,
            None,
        )
        .await
    }

    pub async fn member_tree(&self) -> ClientResult {
        self.request(
            Method::GET,
            &format!("{}/member/tree", self.channel_path()?),
            None,
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn member_group_create(
        &self,
        name: &str,
        parent_group_id: Option<&str>,
    ) -> ClientResult {
        self.request(
            Method::POST,
            &format!("{}/member/group", self.channel_path()?),
            None,
            Some(&json!({ "name": name, "parentGroupId": parent_group_id })),
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn member_group_update(
        &self,
        group_id: &str,
        name: Option<&str>,
        parent_group_id: Option<&str>,
        move_to_root: bool,
    ) -> ClientResult {
        let body = group_patch(name, "parentGroupId", parent_group_id, move_to_root, None)?;
        self.request(
            Method::PATCH,
            &format!(
                "{}/member/group/{}",
                self.channel_path()?,
                segment(group_id)
            ),
            None,
            Some(&body),
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn member_group_delete(
        &self,
        group_id: &str,
        confirm_contents: bool,
        close_session: bool,
    ) -> ClientResult {
        let params = format_params(vec![
            (
                "confirm_contents",
                if confirm_contents {
                    Some("true".into())
                } else {
                    None
                },
            ),
            (
                "close_session",
                if !close_session {
                    Some("false".into())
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
        let profile = if close_session {
            HttpTimeoutProfile::BatchRuntime
        } else {
            HttpTimeoutProfile::Fast
        };
        self.request(
            Method::DELETE,
            &format!(
                "{}/member/group/{}",
                self.channel_path()?,
                segment(group_id)
            ),
            params_opt,
            None,
            profile,
            None,
        )
        .await
    }

    pub async fn session_create(
        &self,
        cwd: &str,
        model: Option<&str>,
        runtime: &str,
        reasoning_effort: Option<&str>,
    ) -> ClientResult {
        let mut body = Map::new();
        body.insert("cwd".into(), json!(cwd));
        if let Some(m) = model {
            body.insert("model".into(), json!(m));
        }
        if runtime != "codex" {
            body.insert("runtime".into(), json!(runtime));
        }
        if let Some(effort) = reasoning_effort {
            body.insert("reasoningEffort".into(), json!(effort));
        }
        match self
            .request(
                Method::POST,
                "/api/session",
                None,
                Some(&Value::Object(body)),
                HttpTimeoutProfile::Runtime,
                None,
            )
            .await
        {
            Ok(res) => Ok(res),
            Err(mut exc) => {
                if exc.outcome() == Some("unknown") {
                    exc.error
                        .entry("recovery")
                        .or_insert_with(|| json!("list_sessions"));
                }
                Err(exc)
            }
        }
    }

    pub async fn session_get(&self, session_id: &str, runtime: Option<&str>) -> ClientResult {
        let params = format_params(vec![("runtime", runtime.map(ToOwned::to_owned))]);
        let params_opt = if params.is_empty() {
            None
        } else {
            Some(params.as_slice())
        };
        self.request(
            Method::GET,
            &format!("/api/session/{}", segment(session_id)),
            params_opt,
            None,
            HttpTimeoutProfile::Runtime,
            None,
        )
        .await
    }

    pub async fn session_models(&self, runtime: &str, include_all: bool) -> ClientResult {
        let params = format_params(vec![
            (
                "runtime",
                if runtime != "codex" {
                    Some(runtime.to_string())
                } else {
                    None
                },
            ),
            (
                "all",
                if include_all {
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
        self.request(
            Method::GET,
            "/api/session/models",
            params_opt,
            None,
            HttpTimeoutProfile::Runtime,
            None,
        )
        .await
    }

    pub async fn session_rename(&self, session_id: &str, name: &str) -> ClientResult {
        self.request(
            Method::PATCH,
            &format!("/api/session/{}", segment(session_id)),
            None,
            Some(&json!({ "name": name })),
            HttpTimeoutProfile::Runtime,
            None,
        )
        .await
    }

    pub async fn session_close(&self, session_id: &str) -> ClientResult {
        let result = match self
            .request(
                Method::POST,
                &format!("/api/session/{}/close", segment(session_id)),
                None,
                None,
                HttpTimeoutProfile::Runtime,
                None,
            )
            .await
        {
            Ok(res) => res,
            Err(mut exc) => {
                exc.error
                    .entry("sessionId")
                    .or_insert_with(|| json!(session_id));
                if exc.outcome() == Some("unknown") {
                    exc.error
                        .entry("recovery")
                        .or_insert_with(|| json!("query_session"));
                }
                return Err(exc);
            }
        };

        let valid = result.data.as_object().is_some_and(|obj| {
            obj.get("sessionId").and_then(Value::as_str) == Some(session_id)
                && matches!(
                    obj.get("status").and_then(Value::as_str),
                    Some("closed" | "not_found")
                )
        });
        if !valid {
            let mut exc = ConfluaClientError::new(
                4,
                "invalid_response",
                "未收到有效的关闭回执；请先查询原会话",
            )
            .with_request_id(result.request_id)
            .with_outcome("unknown");
            exc.error.insert("sessionId".into(), json!(session_id));
            exc.error.insert("recovery".into(), json!("query_session"));
            return Err(exc);
        }
        Ok(result)
    }

    pub async fn session_bindings(&self, session_id: &str) -> ClientResult {
        self.request(
            Method::GET,
            &format!("/api/session/{}/bindings", segment(session_id)),
            None,
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn member_create(&self, name: &str, group_id: Option<&str>) -> ClientResult {
        let mut body = Map::new();
        body.insert("name".into(), json!(name));
        if let Some(gid) = group_id {
            body.insert("groupId".into(), json!(gid));
        }
        self.request(
            Method::POST,
            &format!("{}/member", self.channel_path()?),
            None,
            Some(&Value::Object(body)),
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn member_add(
        &self,
        name: &str,
        session: Option<&Value>,
        group_id: Option<&str>,
        hosting_mode: Option<&str>,
    ) -> ClientResult {
        let Some(sess) = session else {
            if hosting_mode == Some("external") {
                return Err(ConfluaClientError::new(
                    2,
                    "member_not_bound",
                    "未绑定会话的成员不能设为外部会话模式",
                ));
            }
            return self.member_create(name, group_id).await;
        };
        let mut body = Map::new();
        body.insert("name".into(), json!(name));
        body.insert("session".into(), sess.clone());
        if let Some(gid) = group_id {
            body.insert("groupId".into(), json!(gid));
        }
        if let Some(hm) = hosting_mode {
            body.insert("hostingMode".into(), json!(hm));
        }
        self.request(
            Method::POST,
            &format!("{}/member/add", self.channel_path()?),
            None,
            Some(&Value::Object(body)),
            HttpTimeoutProfile::Runtime,
            None,
        )
        .await
    }

    pub async fn member_bind(
        &self,
        member_id: &str,
        session_id: &str,
        runtime: &str,
        hosting_mode: Option<&str>,
    ) -> ClientResult {
        let mut body = Map::new();
        body.insert("sessionId".into(), json!(session_id));
        if runtime != "codex" {
            body.insert("runtime".into(), json!(runtime));
        }
        if let Some(hm) = hosting_mode {
            body.insert("hostingMode".into(), json!(hm));
        }
        self.request(
            Method::POST,
            &format!("{}/bind", self.member_path(member_id)?),
            None,
            Some(&Value::Object(body)),
            HttpTimeoutProfile::Runtime,
            None,
        )
        .await
    }

    pub async fn member_unbind(&self, member_id: &str) -> ClientResult {
        self.request(
            Method::POST,
            &format!("{}/unbind", self.member_path(member_id)?),
            None,
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn member_update(
        &self,
        member_id: &str,
        name: Option<&str>,
        group_id: Option<&str>,
        clear_group: bool,
        session_name: Option<&str>,
        target_channel_id: Option<&str>,
        hosting_mode: Option<&str>,
    ) -> ClientResult {
        let mut extra = Map::new();
        if let Some(target) = target_channel_id {
            let trimmed = target.trim();
            if trimmed.is_empty() {
                return Err(ConfluaClientError::new(
                    2,
                    "target_channel_invalid",
                    "目标频道 ID 不能为空",
                ));
            }
            if group_id.is_some() {
                return Err(ConfluaClientError::new(
                    2,
                    "member_migrate_group_forbidden",
                    "迁移成员时不能指定分组，迁移后将自动移出原分组",
                ));
            }
            extra.insert("targetChannelId".into(), json!(trimmed));
        }
        if let Some(sname) = session_name {
            extra.insert("sessionName".into(), json!(sname));
        }
        if let Some(hm) = hosting_mode {
            extra.insert("hostingMode".into(), json!(hm));
        }
        let body = group_patch(
            name,
            "groupId",
            group_id,
            clear_group,
            if extra.is_empty() { None } else { Some(extra) },
        )?;
        let profile = if session_name.is_some() {
            HttpTimeoutProfile::Runtime
        } else {
            HttpTimeoutProfile::Fast
        };
        self.request(
            Method::PATCH,
            &self.member_path(member_id)?,
            None,
            Some(&body),
            profile,
            None,
        )
        .await
    }

    pub async fn member_delete(&self, member_id: &str) -> ClientResult {
        self.request(
            Method::DELETE,
            &self.member_path(member_id)?,
            None,
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn member_remove(
        &self,
        member_id: &str,
        close_session: bool,
        expected_session_id: Option<&str>,
    ) -> ClientResult {
        let mut body = Map::new();
        body.insert("closeSession".into(), json!(close_session));
        if let Some(expected) = expected_session_id {
            body.insert("expectedSessionId".into(), json!(expected));
        }
        let profile = if close_session {
            HttpTimeoutProfile::Runtime
        } else {
            HttpTimeoutProfile::Fast
        };
        self.request(
            Method::POST,
            &format!("{}/remove", self.member_path(member_id)?),
            None,
            Some(&Value::Object(body)),
            profile,
            None,
        )
        .await
    }

    pub async fn member_interrupt(&self, member_id: &str) -> ClientResult {
        self.request(
            Method::POST,
            &format!("{}/interrupt", self.member_path(member_id)?),
            None,
            None,
            HttpTimeoutProfile::Runtime,
            None,
        )
        .await
    }

    pub async fn member_resume(&self, member_id: &str) -> ClientResult {
        self.request(
            Method::POST,
            &format!("{}/resume", self.member_path(member_id)?),
            None,
            None,
            HttpTimeoutProfile::Runtime,
            None,
        )
        .await
    }

    pub async fn member_close_session(&self, member_id: &str) -> ClientResult {
        self.request(
            Method::POST,
            &format!("{}/close-session", self.member_path(member_id)?),
            None,
            None,
            HttpTimeoutProfile::Runtime,
            None,
        )
        .await
    }

    pub async fn member_model(&self, member_id: &str) -> ClientResult {
        self.request(
            Method::GET,
            &format!("{}/model", self.member_path(member_id)?),
            None,
            None,
            HttpTimeoutProfile::Runtime,
            None,
        )
        .await
    }

    pub async fn member_model_update(
        &self,
        member_id: &str,
        session_id: &str,
        model: &str,
        reasoning_effort: Option<&str>,
    ) -> ClientResult {
        let mut body = Map::new();
        body.insert("sessionId".into(), json!(session_id));
        body.insert("model".into(), json!(model));
        if let Some(effort) = reasoning_effort {
            body.insert("reasoningEffort".into(), json!(effort));
        }
        self.request(
            Method::PATCH,
            &format!("{}/model", self.member_path(member_id)?),
            None,
            Some(&Value::Object(body)),
            HttpTimeoutProfile::Runtime,
            None,
        )
        .await
    }

    pub async fn member_catalog(&self, member_id: Option<&str>) -> ClientResult {
        let resolved = self.resolve_member_id(member_id).await?;
        self.request(
            Method::GET,
            &format!("{}/catalog", self.member_path(&resolved)?),
            None,
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn member_context(
        &self,
        member_id: Option<&str>,
        message_id: Option<&str>,
        keyword: Option<&str>,
        before_seq: Option<i64>,
        after_seq: Option<i64>,
        limit: i64,
        message_seq: Option<i64>,
    ) -> ClientResult {
        let resolved = self.resolve_member_id(member_id).await?;
        let mut body = Map::new();
        if let Some(v) = message_id {
            body.insert("messageId".into(), json!(v));
        }
        if let Some(v) = message_seq {
            body.insert("messageSeq".into(), json!(v));
        }
        if let Some(v) = keyword {
            body.insert("keyword".into(), json!(v));
        }
        if let Some(v) = before_seq {
            body.insert("beforeSeq".into(), json!(v));
        }
        if let Some(v) = after_seq {
            body.insert("afterSeq".into(), json!(v));
        }
        body.insert("limit".into(), json!(limit));

        self.request(
            Method::POST,
            &format!("{}/context", self.member_path(&resolved)?),
            None,
            Some(&Value::Object(body)),
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use crate::client::ConfluaClient;

    async fn spawn_close_mock(response_body: Value, request_id: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let body_text = serde_json::to_string(&response_body).unwrap();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let body_text = body_text.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 2048];
                    while let Ok(n) = socket.read(&mut tmp).await {
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&tmp[..n]);
                        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                            break;
                        }
                    }
                    let req_line = String::from_utf8_lossy(&buf)
                        .lines()
                        .next()
                        .unwrap_or("")
                        .to_string();
                    let resp = if req_line.starts_with("POST /api/session/")
                        && req_line.contains("/close ")
                    {
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nX-Request-Id: {request_id}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body_text.len(),
                            body_text
                        )
                    } else {
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_string()
                    };
                    let _ = socket.write_all(resp.as_bytes()).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        format!("http://127.0.0.1:{}", addr.port())
    }

    #[tokio::test]
    async fn session_close_accepts_closed_and_not_found_receipts() {
        let sid = "0194f1c1-1111-7000-8000-000000000001";
        for status in ["closed", "not_found"] {
            let url = spawn_close_mock(
                json!({ "sessionId": sid, "status": status }),
                "req-close-ok",
            )
            .await;
            let client = ConfluaClient::new(url, Some(5.0), None, None, true).unwrap();
            let result = client.session_close(sid).await.unwrap();
            assert_eq!(result.request_id.as_deref(), Some("req-close-ok"));
            assert_eq!(result.data["sessionId"], sid);
            assert_eq!(result.data["status"], status);
        }
    }

    #[tokio::test]
    async fn session_close_rejects_unexpected_status_or_mismatched_session_id() {
        let sid = "0194f1c1-1111-7000-8000-000000000002";
        let cases = [
            json!({ "sessionId": sid, "status": "running" }),
            json!({ "sessionId": sid, "status": "unknown" }),
            json!({ "sessionId": "0194f1c1-1111-7000-8000-000000000099", "status": "closed" }),
            json!({ "sessionId": sid }),
        ];

        for body in cases {
            let url = spawn_close_mock(body, "req-close-bad").await;
            let client = ConfluaClient::new(url, Some(5.0), None, None, true).unwrap();
            let err = client.session_close(sid).await.unwrap_err();
            assert_eq!(err.exit_code, 4);
            assert_eq!(err.code(), "invalid_response");
            assert_eq!(err.outcome(), Some("unknown"));
            assert_eq!(err.request_id.as_deref(), Some("req-close-bad"));
            assert_eq!(
                err.error.get("sessionId").and_then(Value::as_str),
                Some(sid)
            );
            assert_eq!(
                err.error.get("recovery").and_then(Value::as_str),
                Some("query_session")
            );
        }
    }
}
