use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use reqwest::Method;
use serde_json::{json, Map, Value};
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue as WsHeaderValue;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use url::Url;

use super::{
    format_params, nonempty_string, segment, validate_base_url, ApiResult, ClientResult,
    ConfluaClient, ConfluaClientError, HttpTimeoutProfile, DESKTOP_EXITED_PUBLISH_MESSAGE,
};

fn require_entity_selector(
    entity_id: Option<&str>,
    entity_seq: Option<i64>,
    error_code: &str,
    error_message: &str,
) -> Result<(), ConfluaClientError> {
    if entity_id.is_some() == entity_seq.is_some() {
        return Err(ConfluaClientError::new(2, error_code, error_message));
    }
    Ok(())
}

#[derive(Debug, Default, Clone)]
pub struct TaskFields {
    pub title: Option<String>,
    pub description: Option<String>,
    pub status: Option<String>,
    pub parent_task_id: Option<String>,
    pub depends_on_task_ids: Option<Vec<String>>,
    pub assignee_member_id: Option<String>,
    pub note: Option<String>,
    pub source_message_seq: Option<i64>,
}

impl TaskFields {
    fn to_map(&self) -> Map<String, Value> {
        let mut map = Map::new();
        if let Some(v) = &self.title {
            map.insert("title".into(), json!(v));
        }
        if let Some(v) = &self.description {
            map.insert("description".into(), json!(v));
        }
        if let Some(v) = &self.status {
            map.insert("status".into(), json!(v));
        }
        if let Some(v) = &self.parent_task_id {
            map.insert("parentTaskId".into(), json!(v));
        }
        if let Some(v) = &self.depends_on_task_ids {
            map.insert("dependsOnTaskIds".into(), json!(v));
        }
        if let Some(v) = &self.assignee_member_id {
            map.insert("assigneeMemberId".into(), json!(v));
        }
        if let Some(v) = &self.note {
            map.insert("note".into(), json!(v));
        }
        if let Some(v) = self.source_message_seq {
            map.insert("sourceMessageSeq".into(), json!(v));
        }
        map
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct TaskClearFlags {
    pub parent: bool,
    pub assignee: bool,
    pub description: bool,
    pub note: bool,
    pub source_message_seq: bool,
}

impl ConfluaClient {
    async fn resolve_message_id(
        &self,
        message_id: Option<&str>,
        message_seq: Option<i64>,
    ) -> Result<String, ConfluaClientError> {
        require_entity_selector(
            message_id,
            message_seq,
            "message_selector_invalid",
            "请提供 message_id 或 message_seq 中的一个",
        )?;
        if let Some(id) = message_id {
            return Ok(id.to_string());
        }
        let seq = message_seq.expect("checked");
        let result = self
            .request(
                Method::GET,
                &format!("{}/message/by-seq/{seq}", self.channel_path()?),
                None,
                None,
                HttpTimeoutProfile::Fast,
                None,
            )
            .await?;
        nonempty_string(result.data.get("id")).ok_or_else(|| {
            ConfluaClientError::new(4, "invalid_response", "Conflua 未返回消息编号")
                .with_request_id(result.request_id)
        })
    }

    async fn resolve_task_path(
        &self,
        task_id: Option<&str>,
        task_seq: Option<i64>,
    ) -> Result<String, ConfluaClientError> {
        require_entity_selector(
            task_id,
            task_seq,
            "task_selector_invalid",
            "请提供 task_id 或 task_seq 中的一个",
        )?;
        let resolved = if let Some(id) = task_id {
            id.to_string()
        } else {
            let seq = task_seq.expect("checked");
            let result = self.get_task_by_seq(seq).await?;
            nonempty_string(result.data.get("id")).ok_or_else(|| {
                ConfluaClientError::new(4, "invalid_response", "Conflua 未返回任务编号")
                    .with_request_id(result.request_id)
            })?
        };
        Ok(format!(
            "{}/task/{}",
            self.channel_path()?,
            segment(&resolved)
        ))
    }

    pub async fn list_tasks(
        &self,
        status: Option<&str>,
        assignee_member_id: Option<&str>,
        parent_task_id: Option<&str>,
        include_closed: bool,
    ) -> ClientResult {
        let params = format_params(vec![
            ("status", status.map(ToOwned::to_owned)),
            (
                "assignee_member_id",
                assignee_member_id.map(ToOwned::to_owned),
            ),
            ("parent_task_id", parent_task_id.map(ToOwned::to_owned)),
            (
                "include_closed",
                Some(if include_closed { "true" } else { "false" }.to_string()),
            ),
        ]);
        self.request(
            Method::GET,
            &format!("{}/task", self.channel_path()?),
            Some(params.as_slice()),
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn get_task_by_seq(&self, seq: i64) -> ClientResult {
        self.request(
            Method::GET,
            &format!("{}/task/by-seq/{seq}", self.channel_path()?),
            None,
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn get_task(&self, task_id: Option<&str>, task_seq: Option<i64>) -> ClientResult {
        if task_id.is_none() {
            if let Some(seq) = task_seq {
                return self.get_task_by_seq(seq).await;
            }
        }
        let path = self.resolve_task_path(task_id, task_seq).await?;
        self.request(
            Method::GET,
            &path,
            None,
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn create_task(&self, title: &str, fields: TaskFields) -> ClientResult {
        let mut body = fields.to_map();
        body.insert("title".into(), json!(title));
        self.request(
            Method::POST,
            &format!("{}/task", self.channel_path()?),
            None,
            Some(&Value::Object(body)),
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn update_task(
        &self,
        task_id: Option<&str>,
        task_seq: Option<i64>,
        fields: TaskFields,
        clear: TaskClearFlags,
    ) -> ClientResult {
        let mut body = fields.to_map();
        for (key, flag) in [
            ("parentTaskId", clear.parent),
            ("assigneeMemberId", clear.assignee),
            ("description", clear.description),
            ("note", clear.note),
            ("sourceMessageSeq", clear.source_message_seq),
        ] {
            if flag {
                if body.contains_key(key) {
                    return Err(ConfluaClientError::new(
                        2,
                        "conflicting_task_options",
                        format!("不能同时设置和清空 {key}"),
                    ));
                }
                body.insert(key.into(), Value::Null);
            }
        }
        if body.is_empty() {
            return Err(ConfluaClientError::new(
                2,
                "update_fields_required",
                "请指定要更新的任务字段",
            ));
        }
        let path = self.resolve_task_path(task_id, task_seq).await?;
        self.request(
            Method::PATCH,
            &path,
            None,
            Some(&Value::Object(body)),
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn delete_task(&self, task_id: Option<&str>, task_seq: Option<i64>) -> ClientResult {
        let path = self.resolve_task_path(task_id, task_seq).await?;
        self.request(
            Method::DELETE,
            &path,
            None,
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn clear_tasks(&self, statuses: Option<&[String]>) -> ClientResult {
        let body = match statuses {
            Some(list) => json!({ "statuses": list }),
            None => json!({}),
        };
        self.request(
            Method::POST,
            &format!("{}/task/clear", self.channel_path()?),
            None,
            Some(&body),
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn message_list(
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
            &format!("{}/message", self.channel_path()?),
            Some(params.as_slice()),
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn queue_list(
        &self,
        member_id: Option<&str>,
        before_seq: Option<i64>,
        limit: i64,
    ) -> ClientResult {
        let params = format_params(vec![
            ("member_id", member_id.map(ToOwned::to_owned)),
            ("before_seq", before_seq.map(|v| v.to_string())),
            ("limit", Some(limit.to_string())),
        ]);
        self.request(
            Method::GET,
            &format!("{}/queue", self.channel_path()?),
            Some(params.as_slice()),
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn queue_clear(&self, member_id: Option<&str>, clear_codex: bool) -> ClientResult {
        let params = format_params(vec![
            ("member_id", member_id.map(ToOwned::to_owned)),
            (
                "clear_codex",
                if clear_codex {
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
        let profile = if clear_codex {
            HttpTimeoutProfile::Runtime
        } else {
            HttpTimeoutProfile::Fast
        };
        let result = self
            .request(
                Method::DELETE,
                &format!("{}/queue", self.channel_path()?),
                params_opt,
                None,
                profile,
                None,
            )
            .await?;
        if clear_codex
            && !result
                .data
                .as_object()
                .and_then(|o| o.get("codexQueue"))
                .is_some_and(Value::is_object)
        {
            return Err(ConfluaClientError::new(
                4,
                "invalid_response",
                "服务未返回 Codex 队列清理结果；Conflua 记录可能已清空，请核对服务版本",
            )
            .with_request_id(result.request_id)
            .with_outcome("unknown"));
        }
        Ok(result)
    }

    pub async fn queue_delete(
        &self,
        message_id: Option<&str>,
        message_seq: Option<i64>,
    ) -> ClientResult {
        let target_id = self.resolve_message_id(message_id, message_seq).await?;
        self.request(
            Method::DELETE,
            &format!("{}/queue/{}", self.channel_path()?, segment(&target_id)),
            None,
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn message_updates(
        &self,
        message_ids: &[String],
        retained_ids: &[String],
        member_id: Option<&str>,
        keyword: Option<&str>,
    ) -> ClientResult {
        if message_ids.len() > 200 || retained_ids.len() > 200 {
            return Err(ConfluaClientError::new(
                2,
                "message_ids_limit",
                "消息 ID 每批最多 200 个",
            ));
        }
        if let Some(kw) = keyword {
            if kw.chars().count() > 200 {
                return Err(ConfluaClientError::new(
                    2,
                    "keyword_too_long",
                    "关键词最多 200 字符",
                ));
            }
        }
        self.request(
            Method::POST,
            &format!("{}/message/updates", self.channel_path()?),
            None,
            Some(&json!({
                "messageIds": message_ids,
                "retainedIds": retained_ids,
                "memberId": member_id,
                "keyword": keyword,
            })),
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn message_get(
        &self,
        message_id: Option<&str>,
        message_seq: Option<i64>,
    ) -> ClientResult {
        require_entity_selector(
            message_id,
            message_seq,
            "message_selector_invalid",
            "请提供 message_id 或 message_seq 中的一个",
        )?;
        let path = if let Some(seq) = message_seq {
            format!("{}/message/by-seq/{seq}", self.channel_path()?)
        } else {
            let id = message_id.expect("checked");
            format!("{}/message/{}", self.channel_path()?, segment(id))
        };
        self.request(
            Method::GET,
            &path,
            None,
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn message_delete(
        &self,
        message_id: Option<&str>,
        message_seq: Option<i64>,
    ) -> ClientResult {
        let target_id = self.resolve_message_id(message_id, message_seq).await?;
        self.request(
            Method::DELETE,
            &format!("{}/message/{}", self.channel_path()?, segment(&target_id)),
            None,
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn message_publish(
        &self,
        publication_id: &str,
        content: &str,
        mentioned_member_ids: &[String],
        reply_to_message_id: Option<&str>,
        as_member: Option<&str>,
        mentioned_group_ids: &[String],
        reply_to_message_seq: Option<i64>,
        capabilities: Option<&[Value]>,
        source_channel_id: Option<&str>,
    ) -> ClientResult {
        if mentioned_member_ids.is_empty() && mentioned_group_ids.is_empty() {
            return Err(ConfluaClientError::new(
                2,
                "message_targets_required",
                "消息至少需要直接提及一个成员或分组",
            ));
        }
        if reply_to_message_id.is_some() && reply_to_message_seq.is_some() {
            return Err(ConfluaClientError::new(
                2,
                "message_reply_selector_invalid",
                "reply_to_message_id 与 reply_to_message_seq 不能同时指定",
            ));
        }

        // When `as_member` is omitted, post directly to `{channel_path}/message` with
        // `X-Conflua-Session-Id` so the server handles both same-channel and same-room
        // cross-channel sender resolution without a preflight target-channel member lookup.
        let publisher = match as_member {
            Some(raw_member) if self.session_id.is_some() => {
                match self.resolve_member_id(Some(raw_member)).await {
                    Ok(id) => Some(id),
                    Err(exc) if exc.code() == "conflua_exited" => {
                        return Err(ConfluaClientError::new(
                            exc.exit_code,
                            "conflua_exited",
                            DESKTOP_EXITED_PUBLISH_MESSAGE,
                        )
                        .with_request_id(exc.request_id)
                        .with_outcome("rejected"));
                    }
                    Err(exc) => return Err(exc),
                }
            }
            Some(raw_member) => Some(raw_member.to_string()),
            None => None,
        };

        let base = match publisher.as_deref() {
            Some(pid) => self.member_path(pid)?,
            None => self.channel_path()?,
        };
        let mut body = Map::new();
        body.insert("publicationId".into(), json!(publication_id));
        body.insert("content".into(), json!(content));
        body.insert("mentionedMemberIds".into(), json!(mentioned_member_ids));
        if let Some(src) = source_channel_id {
            body.insert("sourceChannelId".into(), json!(src));
        }
        if let Some(seq) = reply_to_message_seq {
            body.insert("replyToMessageSeq".into(), json!(seq));
        } else {
            body.insert("replyToMessageId".into(), json!(reply_to_message_id));
        }
        if !mentioned_group_ids.is_empty() {
            body.insert("mentionedGroupIds".into(), json!(mentioned_group_ids));
        }
        if let Some(caps) = capabilities {
            if !caps.is_empty() {
                body.insert("capabilities".into(), json!(caps));
            }
        }

        self.request(
            Method::POST,
            &format!("{base}/message"),
            None,
            Some(&Value::Object(body)),
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn message_publication_get(
        &self,
        publication_id: &str,
        as_member: Option<&str>,
        source_channel_id: Option<&str>,
    ) -> ClientResult {
        let publisher = match as_member {
            Some(raw_member) if self.session_id.is_some() => {
                Some(self.resolve_member_id(Some(raw_member)).await?)
            }
            Some(raw_member) => Some(raw_member.to_string()),
            None => None,
        };
        let base = match publisher.as_deref() {
            Some(pid) => self.member_path(pid)?,
            None => self.channel_path()?,
        };
        let params = format_params(vec![(
            "sourceChannelId",
            source_channel_id.map(ToOwned::to_owned),
        )]);
        let params_opt = (!params.is_empty()).then_some(params.as_slice());
        self.request(
            Method::GET,
            &format!("{base}/publication/{}", segment(publication_id)),
            params_opt,
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn delivery_list(
        &self,
        message_id: Option<&str>,
        status: Option<&str>,
        member_id: Option<&str>,
        message_seq: Option<i64>,
    ) -> ClientResult {
        let result = self.message_get(message_id, message_seq).await?;
        let resolved_id = result
            .data
            .get("id")
            .and_then(Value::as_str)
            .or(message_id)
            .map(ToOwned::to_owned);
        let deliveries: Vec<Value> = Self::rows(&result, "deliveries")?
            .iter()
            .filter(|row| {
                let status_ok =
                    status.is_none_or(|s| row.get("status").and_then(Value::as_str) == Some(s));
                let member_ok = member_id
                    .is_none_or(|m| row.get("targetMemberId").and_then(Value::as_str) == Some(m));
                status_ok && member_ok
            })
            .cloned()
            .collect();
        Ok(ApiResult::new(
            json!({
                "messageId": resolved_id,
                "deliveries": deliveries,
            }),
            result.request_id,
        ))
    }

    pub async fn delivery_get(
        &self,
        message_id: Option<&str>,
        delivery_id: &str,
        message_seq: Option<i64>,
    ) -> ClientResult {
        if delivery_id.is_empty() {
            return Err(ConfluaClientError::new(
                2,
                "delivery_required",
                "请提供投递 ID",
            ));
        }
        let result = self.message_get(message_id, message_seq).await?;
        for delivery in Self::rows(&result, "deliveries")? {
            if delivery.get("id").and_then(Value::as_str) == Some(delivery_id) {
                return Ok(ApiResult::new(delivery.clone(), result.request_id));
            }
        }
        Err(
            ConfluaClientError::new(3, "delivery_not_found", "消息中不存在该投递记录")
                .with_request_id(result.request_id),
        )
    }

    pub async fn image_upload(&self, file_path: &str) -> ClientResult {
        let path = Path::new(file_path);
        let content = std::fs::read(path)
            .map_err(|_| ConfluaClientError::new(2, "image_file_unreadable", "无法读取图片文件"))?;
        let filename = path.file_name().and_then(|n| n.to_str()).unwrap_or("image");
        self.request_multipart(
            Method::POST,
            &format!("{}/image", self.channel_path()?),
            "file",
            filename,
            content,
            None,
            HttpTimeoutProfile::Runtime,
        )
        .await
    }

    pub fn image_read(&self, image_id: &str) -> ClientResult {
        let path = format!("{}/image/{}", self.channel_path()?, segment(image_id));
        Ok(ApiResult::new(
            json!({
                "imageId": image_id,
                "url": format!("{}{path}", self.base_url),
            }),
            None,
        ))
    }

    pub async fn inbox_pull(
        &self,
        member_id: Option<&str>,
        limit: i64,
        include_acked: bool,
    ) -> ClientResult {
        if !(1..=200).contains(&limit) {
            return Err(ConfluaClientError::new(
                2,
                "invalid_limit",
                "limit 必须在 1..=200 之间",
            ));
        }
        let resolved = self.resolve_member_id(member_id).await?;
        let params = format_params(vec![
            ("limit", Some(limit.to_string())),
            (
                "include_acked",
                Some(if include_acked { "true" } else { "false" }.to_string()),
            ),
        ]);
        self.request(
            Method::GET,
            &format!("{}/inbox", self.member_path(&resolved)?),
            Some(params.as_slice()),
            None,
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    pub async fn inbox_ack(
        &self,
        member_id: Option<&str>,
        delivery_ids: &[String],
        up_to_seq: Option<i64>,
    ) -> ClientResult {
        let cleaned_ids: Vec<String> = delivery_ids
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        if cleaned_ids.is_empty() && up_to_seq.is_none() {
            return Err(ConfluaClientError::new(
                2,
                "ack_target_required",
                "请至少指定 delivery_ids 或 up_to_seq 中的一个",
            ));
        }
        if up_to_seq.is_some_and(|seq| seq < 1) {
            return Err(ConfluaClientError::new(
                2,
                "invalid_up_to_seq",
                "up_to_seq 必须为大于等于 1 的整数",
            ));
        }
        let resolved = self.resolve_member_id(member_id).await?;
        let mut body = Map::new();
        if !cleaned_ids.is_empty() {
            body.insert("deliveryIds".into(), json!(cleaned_ids));
        }
        if let Some(seq) = up_to_seq {
            body.insert("upToSeq".into(), json!(seq));
        }
        self.request(
            Method::POST,
            &format!("{}/inbox/ack", self.member_path(&resolved)?),
            None,
            Some(&Value::Object(body)),
            HttpTimeoutProfile::Fast,
            None,
        )
        .await
    }

    fn build_event_stream_ws_request(
        &self,
        channel_id: &str,
        after_event_id: i64,
    ) -> Result<tokio_tungstenite::tungstenite::handshake::client::Request, ConfluaClientError>
    {
        let base_url = validate_base_url(&self.base_url)?;
        let mut parsed = Url::parse(&base_url)
            .map_err(|_| ConfluaClientError::new(2, "invalid_base_url", "服务地址格式无效"))?;
        let ws_scheme = match parsed.scheme() {
            "https" => "wss",
            _ => "ws",
        };
        let _ = parsed.set_scheme(ws_scheme);
        let base_path = parsed.path().trim_end_matches('/');
        parsed.set_path(&format!(
            "{base_path}/api/channel/{}/event/stream",
            segment(channel_id)
        ));
        parsed.set_query(Some(&format!(
            "after_event_id={}&limit=100",
            after_event_id.max(0)
        )));

        let mut req = parsed.as_str().into_client_request().map_err(|err| {
            ConfluaClientError::new(
                5,
                "transport_error",
                format!("无法构建事件流 WebSocket 请求: {err}"),
            )
        })?;
        if let Some(sid) = &self.session_id {
            if let Ok(val) = WsHeaderValue::from_str(sid) {
                req.headers_mut().insert("x-conflua-session-id", val);
            }
        }
        Ok(req)
    }

    async fn pull_inbox_with_optional_ack(
        &self,
        member_id: &str,
        auto_ack: bool,
    ) -> Result<(i64, Vec<Value>, Option<String>), ConfluaClientError> {
        let pulled = self.inbox_pull(Some(member_id), 50, false).await?;
        let mut event_id = pulled
            .data
            .get("eventId")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let items = pulled
            .data
            .get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut req_id = pulled.request_id;
        if auto_ack && !items.is_empty() {
            let delivery_ids: Vec<String> = items
                .iter()
                .filter_map(|item| item.get("deliveryId").and_then(Value::as_str))
                .map(ToOwned::to_owned)
                .collect();
            if !delivery_ids.is_empty() {
                let acked = self.inbox_ack(Some(member_id), &delivery_ids, None).await?;
                if let Some(ack_ev) = acked.data.get("eventId").and_then(Value::as_i64) {
                    event_id = event_id.max(ack_ev);
                }
                if acked.request_id.is_some() {
                    req_id = acked.request_id;
                }
            }
        }
        Ok((event_id, items, req_id))
    }

    async fn fetch_channel_tasks_snapshot(&self) -> Result<Vec<Value>, ConfluaClientError> {
        let res = self.list_tasks(None, None, None, true).await?;
        Ok(res
            .data
            .get("tasks")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default())
    }

    pub async fn inbox_wait(
        &self,
        member_id: Option<&str>,
        timeout_secs: f64,
        watch_tasks: bool,
        task_ids: &[String],
        auto_ack: bool,
    ) -> ClientResult {
        if !timeout_secs.is_finite() || timeout_secs <= 0.0 {
            return Err(ConfluaClientError::new(
                2,
                "invalid_timeout",
                "等待超时必须为大于 0 的有限数值",
            ));
        }
        let channel_id = self
            .channel_id
            .as_deref()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| ConfluaClientError::new(2, "channel_required", "请显式指定频道 ID"))?
            .to_string();
        let resolved_member_id = self.resolve_member_id(member_id).await?;
        let task_filter: HashSet<String> = task_ids
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        let watch_tasks_enabled = watch_tasks || !task_filter.is_empty();

        // Phase 1: Initial snapshot before opening WebSocket (zero-miss guarantee).
        let (mut cursor_event_id, initial_items, initial_req_id) = self
            .pull_inbox_with_optional_ack(&resolved_member_id, auto_ack)
            .await?;
        if !initial_items.is_empty() {
            return Ok(ApiResult::new(
                json!({
                    "reason": "inbox",
                    "channelId": channel_id,
                    "memberId": resolved_member_id,
                    "eventId": cursor_event_id,
                    "items": initial_items,
                    "tasks": [],
                }),
                initial_req_id,
            ));
        }

        let mut baseline_task_statuses: HashMap<String, String> = HashMap::new();
        if watch_tasks_enabled {
            let tasks = self.fetch_channel_tasks_snapshot().await?;
            let mut immediate_terminal = Vec::new();
            for task in &tasks {
                let Some(tid) = task.get("id").and_then(Value::as_str) else {
                    continue;
                };
                let status = task
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                baseline_task_statuses.insert(tid.to_string(), status.clone());
                if !task_filter.is_empty()
                    && task_filter.contains(tid)
                    && matches!(status.as_str(), "done" | "blocked")
                {
                    immediate_terminal.push(task.clone());
                }
            }
            if !immediate_terminal.is_empty() {
                return Ok(ApiResult::new(
                    json!({
                        "reason": "task",
                        "channelId": channel_id,
                        "memberId": resolved_member_id,
                        "eventId": cursor_event_id,
                        "items": [],
                        "tasks": immediate_terminal,
                    }),
                    None,
                ));
            }
        }

        let detect_new_terminal_tasks = |tasks: &[Value],
                                         baseline: &mut HashMap<String, String>|
         -> Vec<Value> {
            let mut newly_terminal = Vec::new();
            for task in tasks {
                let Some(tid) = task.get("id").and_then(Value::as_str) else {
                    continue;
                };
                let status = task
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let prev = baseline.insert(tid.to_string(), status.clone());
                let matches_filter = task_filter.is_empty() || task_filter.contains(tid);
                let was_terminal = matches!(prev.as_deref(), Some("done" | "blocked"));
                if matches_filter && matches!(status.as_str(), "done" | "blocked") && !was_terminal
                {
                    newly_terminal.push(task.clone());
                }
            }
            newly_terminal
        };

        // Phase 2: Subscribe to channel WS event stream from `cursor_event_id`, with
        // reconnect-after-repull to guarantee zero missed messages across disconnects.
        let deadline = Instant::now() + Duration::from_secs_f64(timeout_secs);
        let mut backoff = Duration::from_millis(150);

        loop {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            let remaining = deadline.saturating_duration_since(now);
            let ws_req = self.build_event_stream_ws_request(&channel_id, cursor_event_id)?;
            let connect_timeout = remaining.min(Duration::from_secs(10));
            let ws_conn =
                tokio::time::timeout(connect_timeout, tokio_tungstenite::connect_async(ws_req))
                    .await;

            if let Ok(Ok((mut ws_stream, _))) = ws_conn {
                backoff = Duration::from_millis(150);
                loop {
                    let loop_now = Instant::now();
                    if loop_now >= deadline {
                        let _ = ws_stream.close(None).await;
                        return Ok(ApiResult::new(
                            json!({
                                "reason": "timeout",
                                "channelId": channel_id,
                                "memberId": resolved_member_id,
                                "eventId": cursor_event_id,
                                "items": [],
                                "tasks": [],
                            }),
                            None,
                        ));
                    }
                    let wait_rem = deadline.saturating_duration_since(loop_now);
                    match tokio::time::timeout(wait_rem, ws_stream.next()).await {
                        Err(_) => {
                            let _ = ws_stream.close(None).await;
                            return Ok(ApiResult::new(
                                json!({
                                    "reason": "timeout",
                                    "channelId": channel_id,
                                    "memberId": resolved_member_id,
                                    "eventId": cursor_event_id,
                                    "items": [],
                                    "tasks": [],
                                }),
                                None,
                            ));
                        }
                        Ok(Some(Ok(WsMessage::Text(text)))) => {
                            let Ok(frame) = serde_json::from_str::<Value>(text.as_str()) else {
                                continue;
                            };
                            if let Some(next_ev) = frame.get("nextEventId").and_then(Value::as_i64)
                            {
                                cursor_event_id = cursor_event_id.max(next_ev);
                            }
                            let resync = frame
                                .get("resyncRequired")
                                .and_then(Value::as_bool)
                                .unwrap_or(false);
                            let events = frame
                                .get("events")
                                .and_then(Value::as_array)
                                .map(Vec::as_slice)
                                .unwrap_or(&[]);
                            let inbox_trigger = resync
                                || events.iter().any(|ev| {
                                    matches!(
                                        ev.get("kind").and_then(Value::as_str),
                                        Some("delivery" | "message" | "clear")
                                    )
                                });
                            let task_trigger = watch_tasks_enabled
                                && (resync
                                    || events.iter().any(|ev| {
                                        ev.get("kind").and_then(Value::as_str) == Some("task")
                                    }));

                            if inbox_trigger {
                                let (ev_id, items, req_id) = self
                                    .pull_inbox_with_optional_ack(&resolved_member_id, auto_ack)
                                    .await?;
                                cursor_event_id = cursor_event_id.max(ev_id);
                                if !items.is_empty() {
                                    let _ = ws_stream.close(None).await;
                                    return Ok(ApiResult::new(
                                        json!({
                                            "reason": "inbox",
                                            "channelId": channel_id,
                                            "memberId": resolved_member_id,
                                            "eventId": cursor_event_id,
                                            "items": items,
                                            "tasks": [],
                                        }),
                                        req_id,
                                    ));
                                }
                            }

                            if task_trigger {
                                let tasks = self.fetch_channel_tasks_snapshot().await?;
                                let matched =
                                    detect_new_terminal_tasks(&tasks, &mut baseline_task_statuses);
                                if !matched.is_empty() {
                                    let _ = ws_stream.close(None).await;
                                    return Ok(ApiResult::new(
                                        json!({
                                            "reason": "task",
                                            "channelId": channel_id,
                                            "memberId": resolved_member_id,
                                            "eventId": cursor_event_id,
                                            "items": [],
                                            "tasks": matched,
                                        }),
                                        None,
                                    ));
                                }
                            }

                            if resync {
                                let _ = ws_stream.close(None).await;
                                break;
                            }
                        }
                        Ok(Some(Ok(WsMessage::Ping(payload)))) => {
                            let _ = ws_stream.send(WsMessage::Pong(payload)).await;
                        }
                        Ok(Some(Ok(WsMessage::Pong(_))))
                        | Ok(Some(Ok(WsMessage::Binary(_))))
                        | Ok(Some(Ok(WsMessage::Frame(_)))) => {}
                        Ok(Some(Ok(WsMessage::Close(_)))) | Ok(None) | Ok(Some(Err(_))) => {
                            break;
                        }
                    }
                }
            }

            // Backoff before reconnecting and ALWAYS re-pull to avoid missing events during disconnect.
            let after_disc = Instant::now();
            if after_disc >= deadline {
                break;
            }
            let sleep_for = backoff.min(deadline.saturating_duration_since(after_disc));
            tokio::time::sleep(sleep_for).await;
            backoff = (backoff * 2).min(Duration::from_secs(2));

            let (ev_id, items, req_id) = self
                .pull_inbox_with_optional_ack(&resolved_member_id, auto_ack)
                .await?;
            cursor_event_id = cursor_event_id.max(ev_id);
            if !items.is_empty() {
                return Ok(ApiResult::new(
                    json!({
                        "reason": "inbox",
                        "channelId": channel_id,
                        "memberId": resolved_member_id,
                        "eventId": cursor_event_id,
                        "items": items,
                        "tasks": [],
                    }),
                    req_id,
                ));
            }
            if watch_tasks_enabled {
                let tasks = self.fetch_channel_tasks_snapshot().await?;
                let matched = detect_new_terminal_tasks(&tasks, &mut baseline_task_statuses);
                if !matched.is_empty() {
                    return Ok(ApiResult::new(
                        json!({
                            "reason": "task",
                            "channelId": channel_id,
                            "memberId": resolved_member_id,
                            "eventId": cursor_event_id,
                            "items": [],
                            "tasks": matched,
                        }),
                        None,
                    ));
                }
            }
        }

        Ok(ApiResult::new(
            json!({
                "reason": "timeout",
                "channelId": channel_id,
                "memberId": resolved_member_id,
                "eventId": cursor_event_id,
                "items": [],
                "tasks": [],
            }),
            None,
        ))
    }
}
