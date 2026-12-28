use std::path::Path;

use reqwest::Method;
use serde_json::{json, Map, Value};

use super::{
    format_params, nonempty_string, segment, ApiResult, ClientResult, ConfluaClient,
    ConfluaClientError, HttpTimeoutProfile, DESKTOP_EXITED_PUBLISH_MESSAGE,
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

        let publisher = if self.session_id.is_some() {
            match self.resolve_member_id(as_member).await {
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
        } else {
            as_member.map(ToOwned::to_owned)
        };

        let base = match publisher.as_deref() {
            Some(pid) => self.member_path(pid)?,
            None => self.channel_path()?,
        };
        let mut body = Map::new();
        body.insert("publicationId".into(), json!(publication_id));
        body.insert("content".into(), json!(content));
        body.insert("mentionedMemberIds".into(), json!(mentioned_member_ids));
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
    ) -> ClientResult {
        let publisher = if self.session_id.is_some() {
            Some(self.resolve_member_id(as_member).await?)
        } else {
            as_member.map(ToOwned::to_owned)
        };
        let base = match publisher.as_deref() {
            Some(pid) => self.member_path(pid)?,
            None => self.channel_path()?,
        };
        self.request(
            Method::GET,
            &format!("{base}/publication/{}", segment(publication_id)),
            None,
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
}
