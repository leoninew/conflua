use serde_json::{json, Value};

use super::*;
use crate::codex::parsing::{
    is_no_rollout_error, is_thread_not_loaded_error, is_unmaterialized_thread_error,
    parse_skill_list, same_session_id,
};
use crate::traits::{RuntimeError, RuntimeResult, SessionStatus, SkillOption};

impl CodexAdapter {
    /// Inspect whether an idle Codex thread has a FIFO queued head ready for activation,
    /// matching Python `delivery.activation_candidate`.
    pub async fn activation_candidate(
        &self,
        thread_id: &str,
    ) -> RuntimeResult<Option<CodexQueueHead>> {
        let info = self.read_thread(thread_id).await?;
        if !same_session_id(&info.id, thread_id) {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Codex session identity mismatch".into(),
            });
        }
        if info.status != SessionStatus::Idle {
            return Ok(None);
        }
        let client = self.ensure_client().await?;
        let page = client
            .call(
                "thread/queue/list",
                json!({
                    "threadId": thread_id,
                    "limit": 1,
                }),
            )
            .await?;
        let Some(data) = page.get("data").and_then(Value::as_array) else {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Missing Codex queue list".into(),
            });
        };
        let Some(head) = data.first() else {
            return Ok(None);
        };
        let Some(head_obj) = head.as_object() else {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Invalid Codex queue head".into(),
            });
        };
        let Some(id) = head_obj
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Invalid Codex queue head".into(),
            });
        };
        let client_message_id = head_obj
            .get("clientUserMessageId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        Ok(Some(CodexQueueHead {
            id: id.to_string(),
            client_message_id,
        }))
    }

    /// Activate a queued Codex submission via `thread/queue/start`, returning the started turn ID,
    /// matching Python `delivery.activate_queued_submission`.
    pub async fn activate_queued_submission(
        &self,
        thread_id: &str,
        queued_submission_id: &str,
    ) -> RuntimeResult<String> {
        let client = self.ensure_client().await?;
        let result = client
            .call(
                "thread/queue/start",
                json!({
                    "threadId": thread_id,
                    "queuedSubmissionId": queued_submission_id,
                }),
            )
            .await?;
        let Some(turn_id) = result
            .get("turn")
            .and_then(Value::as_object)
            .and_then(|t| t.get("id"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        else {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Missing started Codex turn identity".into(),
            });
        };
        Ok(turn_id.to_string())
    }

    /// Read a page of queued Codex submissions via `thread/queue/list`, returning only entries
    /// carrying a non-empty `clientUserMessageId` with `input` stripped from receipt metadata,
    /// matching Python `delivery.read_queue_page`.
    pub async fn read_queue_page(
        &self,
        thread_id: &str,
        cursor: Option<&str>,
    ) -> RuntimeResult<CodexQueuePage> {
        let client = self.ensure_client().await?;
        let page = client
            .call(
                "thread/queue/list",
                json!({
                    "threadId": thread_id,
                    "cursor": cursor,
                    "limit": 100,
                }),
            )
            .await?;
        let Some(data) = page.get("data").and_then(Value::as_array) else {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Missing Codex queue page".into(),
            });
        };
        let mut inputs = Vec::new();
        for row in data {
            let Some(obj) = row.as_object() else {
                return Err(RuntimeError::Disconnected {
                    runtime: "codex".into(),
                    message: "Invalid Codex queued input".into(),
                });
            };
            let Some(submission_id) = obj
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            else {
                return Err(RuntimeError::Disconnected {
                    runtime: "codex".into(),
                    message: "Invalid Codex queued input".into(),
                });
            };
            let client_message_id = match obj.get("clientUserMessageId") {
                None | Some(Value::Null) => None,
                Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
                _ => {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Invalid Codex queued client identity".into(),
                    });
                }
            };
            if let Some(cid) = client_message_id {
                let mut metadata = serde_json::Map::new();
                for (k, v) in obj {
                    if k != "input" {
                        metadata.insert(k.clone(), v.clone());
                    }
                }
                inputs.push(CodexQueuedInput {
                    client_message_id: cid,
                    submission_id: submission_id.to_string(),
                    receipt: Value::Object(metadata),
                });
            }
        }
        let next_cursor = match page.get("nextCursor") {
            None | Some(Value::Null) => None,
            Some(Value::String(next)) if !next.is_empty() && Some(next.as_str()) != cursor => {
                Some(next.clone())
            }
            _ => {
                return Err(RuntimeError::Disconnected {
                    runtime: "codex".into(),
                    message: "Invalid Codex queue pagination cursor".into(),
                });
            }
        };
        Ok(CodexQueuePage {
            inputs,
            next_cursor,
        })
    }

    /// Read a page of received user inputs via `thread/items/list` with automatic `-32601`
    /// fallback to `thread/turns/list`, preserving `"items:<cursor>"` / `"turns:<cursor>"`
    /// cursor prefixes, matching Python `delivery.read_input_page`.
    pub async fn read_input_page(
        &self,
        thread_id: &str,
        cursor: Option<&str>,
    ) -> RuntimeResult<CodexInputPage> {
        let (mut source, mut raw_cursor): (&str, Option<&str>) = match cursor {
            None => ("items", None),
            Some(tagged) => {
                let Some((prefix, rest)) = tagged.split_once(':') else {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Invalid Codex input history cursor".into(),
                    });
                };
                if !matches!(prefix, "items" | "turns") || rest.is_empty() {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Invalid Codex input history cursor".into(),
                    });
                }
                (prefix, Some(rest))
            }
        };

        let client = self.ensure_client().await?;
        let page = if source == "items" {
            match client
                .call(
                    "thread/items/list",
                    json!({
                        "threadId": thread_id,
                        "cursor": raw_cursor,
                        "limit": 100,
                        "sortDirection": "desc",
                    }),
                )
                .await
            {
                Ok(val) => val,
                Err(RuntimeError::RpcRejected { code: -32601, .. }) => {
                    source = "turns";
                    raw_cursor = None;
                    client
                        .call(
                            "thread/turns/list",
                            json!({
                                "threadId": thread_id,
                                "cursor": raw_cursor,
                                "limit": 100,
                                "sortDirection": "desc",
                                "itemsView": "full",
                            }),
                        )
                        .await
                        .map_err(|err| Self::classify_input_history_error(err, thread_id))?
                }
                Err(err) => return Err(Self::classify_input_history_error(err, thread_id)),
            }
        } else {
            client
                .call(
                    "thread/turns/list",
                    json!({
                        "threadId": thread_id,
                        "cursor": raw_cursor,
                        "limit": 100,
                        "sortDirection": "desc",
                        "itemsView": "full",
                    }),
                )
                .await
                .map_err(|err| Self::classify_input_history_error(err, thread_id))?
        };

        let Some(data) = page.get("data").and_then(Value::as_array) else {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Missing Codex input history page".into(),
            });
        };

        let mut rows: Vec<(Option<&Value>, &Value)> = Vec::new();
        if source == "turns" {
            for turn in data {
                let Some(turn_obj) = turn.as_object() else {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Invalid Codex history turn".into(),
                    });
                };
                let Some(items) = turn_obj.get("items").and_then(Value::as_array) else {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Invalid Codex history turn".into(),
                    });
                };
                let turn_id_val = turn_obj.get("id");
                for item in items {
                    rows.push((turn_id_val, item));
                }
            }
        } else {
            for row in data {
                let Some(row_obj) = row.as_object() else {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Invalid Codex history item".into(),
                    });
                };
                let Some(item) = row_obj.get("item") else {
                    return Err(RuntimeError::Disconnected {
                        runtime: "codex".into(),
                        message: "Invalid Codex history item".into(),
                    });
                };
                rows.push((row_obj.get("turnId"), item));
            }
        }

        let mut inputs = Vec::new();
        for (turn_id_val, item_val) in rows {
            let Some(item) = item_val.as_object() else {
                return Err(RuntimeError::Disconnected {
                    runtime: "codex".into(),
                    message: "Invalid Codex history item".into(),
                });
            };
            if item.get("type").and_then(Value::as_str) != Some("userMessage") {
                continue;
            }
            let raw_client_id = item.get("clientId");
            let is_absent_client_id = matches!(
                raw_client_id,
                None | Some(Value::Null) | Some(Value::Bool(false))
            ) || matches!(raw_client_id, Some(Value::String(s)) if s.is_empty());
            if is_absent_client_id {
                continue;
            }
            let client_message_id = raw_client_id
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            let item_id = item
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            let turn_id = turn_id_val
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            let (Some(client_message_id), Some(item_id), Some(turn_id)) =
                (client_message_id, item_id, turn_id)
            else {
                return Err(RuntimeError::Disconnected {
                    runtime: "codex".into(),
                    message: "Incomplete Codex input identity".into(),
                });
            };
            inputs.push(CodexReceivedInput {
                client_message_id: client_message_id.to_string(),
                item_id: item_id.to_string(),
                turn_id: turn_id.to_string(),
            });
        }

        let next_cursor = match page.get("nextCursor") {
            None | Some(Value::Null) => None,
            Some(Value::String(next)) if !next.is_empty() => Some(format!("{source}:{next}")),
            _ => {
                return Err(RuntimeError::Disconnected {
                    runtime: "codex".into(),
                    message: "Invalid Codex input history cursor".into(),
                });
            }
        };

        Ok(CodexInputPage {
            inputs,
            next_cursor,
        })
    }

    pub(super) fn classify_input_history_error(err: RuntimeError, thread_id: &str) -> RuntimeError {
        match &err {
            RuntimeError::RpcRejected { code: -32601, .. } => RuntimeError::SessionUnavailable {
                runtime: "codex".into(),
                message: "Codex input history methods are unsupported".into(),
            },
            _ if is_thread_not_loaded_error(&err, thread_id)
                || is_unmaterialized_thread_error(&err)
                || is_no_rollout_error(&err) =>
            {
                RuntimeError::SessionUnavailable {
                    runtime: "codex".into(),
                    message: format!("Codex session input history unavailable: {err}"),
                }
            }
            _ => err,
        }
    }

    /// Persist a single Codex config key via `config/batchWrite`.
    pub async fn write_config(&self, key_path: &str, value: Value) -> RuntimeResult<()> {
        let client = self.ensure_client().await?;
        let res = client
            .call(
                "config/batchWrite",
                json!({
                    "edits": [{
                        "keyPath": key_path,
                        "value": value,
                        "mergeStrategy": "replace"
                    }]
                }),
            )
            .await?;
        if res.get("status").and_then(Value::as_str) != Some("ok") {
            return Err(RuntimeError::Configuration {
                runtime: "codex".into(),
                message: format!("Codex settings write was overridden for {key_path}"),
            });
        }
        Ok(())
    }

    pub async fn list_skills(
        &self,
        workspace_path: &str,
        force_reload: bool,
    ) -> RuntimeResult<Vec<SkillOption>> {
        let client = self.ensure_client().await?;
        let payload = client
            .call(
                "skills/list",
                json!({
                    "cwds": [workspace_path],
                    "forceReload": force_reload
                }),
            )
            .await?;
        Ok(parse_skill_list(&payload))
    }

    /// Delete a queued Codex submission via `thread/queue/delete`, matching Python
    /// `delivery.delete_queued_submission`.
    pub async fn delete_queued_submission(
        &self,
        thread_id: &str,
        queued_submission_id: &str,
    ) -> RuntimeResult<bool> {
        let client = self.ensure_client().await?;
        let result = client
            .call(
                "thread/queue/delete",
                json!({
                    "threadId": thread_id,
                    "queuedSubmissionId": queued_submission_id,
                }),
            )
            .await?;
        let Some(deleted) = result.get("deleted").and_then(Value::as_bool) else {
            return Err(RuntimeError::Disconnected {
                runtime: "codex".into(),
                message: "Missing Codex queue deletion result".into(),
            });
        };
        Ok(deleted)
    }
}
