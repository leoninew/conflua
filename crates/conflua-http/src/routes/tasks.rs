use axum::extract::{Extension, Path, Query, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{MemberKind, Task, TaskStatus};
use conflua_domain::tsid::new_tsid;
use serde::Deserialize;
use serde_json::json;

use crate::error::{deserialize_some, get_req_id, AppError, AppResult, JsonBody, RequestId};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
struct ListTasksQuery {
    status: Option<String>,
    assignee_member_id: Option<String>,
    parent_task_id: Option<String>,
    #[serde(default = "default_true")]
    include_closed: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateTaskBody {
    title: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default, alias = "parent_task_id")]
    parent_task_id: Option<String>,
    #[serde(default, alias = "depends_on_task_ids")]
    depends_on_task_ids: Vec<String>,
    #[serde(default, alias = "assignee_member_id")]
    assignee_member_id: Option<String>,
    #[serde(default)]
    note: Option<String>,
    #[serde(default, alias = "source_message_seq")]
    source_message_seq: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateTaskBody {
    #[serde(default, deserialize_with = "deserialize_some")]
    title: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    description: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    status: Option<Option<String>>,
    #[serde(
        default,
        alias = "parent_task_id",
        deserialize_with = "deserialize_some"
    )]
    parent_task_id: Option<Option<String>>,
    #[serde(
        default,
        alias = "depends_on_task_ids",
        deserialize_with = "deserialize_some"
    )]
    depends_on_task_ids: Option<Option<Vec<String>>>,
    #[serde(
        default,
        alias = "assignee_member_id",
        deserialize_with = "deserialize_some"
    )]
    assignee_member_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    note: Option<Option<String>>,
    #[serde(
        default,
        alias = "source_message_seq",
        deserialize_with = "deserialize_some"
    )]
    source_message_seq: Option<Option<i64>>,
    #[serde(default, alias = "clear_parent")]
    clear_parent: bool,
    #[serde(default, alias = "clear_assignee")]
    clear_assignee: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ClearTasksBody {
    #[serde(default)]
    statuses: Option<Vec<String>>,
}

async fn require_active_channel_member(
    state: &AppState,
    room_id: &str,
    channel_id: &str,
    member_id: Option<&str>,
) -> Result<(), DomainError> {
    let Some(mid) = member_id else {
        return Ok(());
    };
    if state
        .storage
        .find_member(room_id, channel_id, mid)
        .await?
        .is_none()
    {
        return Err(DomainError::not_found("member_not_found", "频道成员不存在"));
    }
    Ok(())
}

async fn list_tasks(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    Query(query): Query<ListTasksQuery>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let mut tasks = state
        .storage
        .list_tasks(&ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    if !query.include_closed {
        tasks.retain(|t| !t.status.is_closed());
    }
    if let Some(st) = &query.status {
        tasks.retain(|t| t.status.as_str() == st.as_str());
    }
    if let Some(aid) = &query.assignee_member_id {
        tasks.retain(|t| t.assignee_member_id.as_deref() == Some(aid.as_str()));
    }
    if let Some(pid) = &query.parent_task_id {
        tasks.retain(|t| t.parent_task_id.as_deref() == Some(pid.as_str()));
    }
    Ok(Json(json!({ "tasks": tasks })).into_response())
}

async fn get_task(
    State(state): State<AppState>,
    Path((channel_id, task_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let tasks = state
        .storage
        .list_tasks(&ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let task = tasks.into_iter().find(|t| t.id == task_id).ok_or_else(|| {
        AppError::new(DomainError::not_found("task_not_found", "任务不存在"), rid)
    })?;
    Ok(Json(task).into_response())
}

async fn get_task_by_seq(
    State(state): State<AppState>,
    Path((channel_id, seq)): Path<(String, i64)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let tasks = state
        .storage
        .list_tasks(&ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let task = tasks.into_iter().find(|t| t.seq == seq).ok_or_else(|| {
        AppError::new(DomainError::not_found("task_not_found", "任务不存在"), rid)
    })?;
    Ok(Json(task).into_response())
}

async fn create_task(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<CreateTaskBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let status = match body.status.as_deref() {
        Some(raw) => TaskStatus::parse(raw).ok_or_else(|| {
            AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid.clone(),
            )
        })?,
        None => TaskStatus::Todo,
    };
    require_active_channel_member(
        &state,
        &ch.room_id,
        &ch.id,
        body.assignee_member_id.as_deref(),
    )
    .await
    .map_err(|e| AppError::new(e, rid.clone()))?;
    let created_by_member_id = state
        .storage
        .list_members(&ch.room_id, &ch.id, false)
        .await
        .ok()
        .and_then(|members| {
            members
                .into_iter()
                .find(|m| m.kind == MemberKind::Human)
                .map(|m| m.id)
        });
    let now = Utc::now();
    let mut task = Task {
        id: new_tsid(),
        room_id: ch.room_id,
        channel_id: ch.id,
        seq: 0,
        parent_task_id: body.parent_task_id,
        depends_on_task_ids: body.depends_on_task_ids,
        title: body.title.trim().to_string(),
        description: body.description,
        status: TaskStatus::Todo,
        assignee_member_id: body.assignee_member_id,
        created_by_member_id,
        note: body.note,
        source_message_seq: body.source_message_seq,
        created_at: now,
        updated_at: now,
        started_at: None,
        finished_at: None,
    };
    task.apply_status_timing(status, now);
    let task = state
        .storage
        .create_task_atomic(&mut task)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok((StatusCode::CREATED, Json(task)).into_response())
}

async fn update_task(
    State(state): State<AppState>,
    Path((channel_id, task_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<UpdateTaskBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if matches!(body.title, Some(None))
        || matches!(body.status, Some(None))
        || matches!(body.depends_on_task_ids, Some(None))
    {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    }
    if body.clear_parent && matches!(body.parent_task_id, Some(Some(_))) {
        return Err(AppError::new(
            DomainError::invalid_input(
                "validation_error",
                "Cannot set and clear the parent together",
            ),
            rid,
        ));
    }
    if body.clear_assignee && matches!(body.assignee_member_id, Some(Some(_))) {
        return Err(AppError::new(
            DomainError::invalid_input(
                "validation_error",
                "Cannot set and clear the assignee together",
            ),
            rid,
        ));
    }

    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let tasks = state
        .storage
        .list_tasks(&ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let original = tasks.into_iter().find(|t| t.id == task_id).ok_or_else(|| {
        AppError::new(
            DomainError::not_found("task_not_found", "任务不存在"),
            rid.clone(),
        )
    })?;
    let mut task = original.clone();
    let now = Utc::now();
    if let Some(Some(title)) = body.title {
        task.title = title.trim().to_string();
    }
    if let Some(desc) = body.description {
        task.description = desc;
    }
    if body.clear_parent {
        task.parent_task_id = None;
    } else if let Some(parent) = body.parent_task_id {
        task.parent_task_id = parent;
    }
    if let Some(Some(deps)) = body.depends_on_task_ids {
        task.depends_on_task_ids = deps;
    }
    if body.clear_assignee {
        task.assignee_member_id = None;
    } else if let Some(assignee) = body.assignee_member_id {
        require_active_channel_member(&state, &ch.room_id, &ch.id, assignee.as_deref())
            .await
            .map_err(|e| AppError::new(e, rid.clone()))?;
        task.assignee_member_id = assignee;
    }
    if let Some(note) = body.note {
        task.note = note;
    }
    if let Some(src_seq) = body.source_message_seq {
        task.source_message_seq = src_seq;
    }
    if let Some(st_raw) = body.status.as_ref().and_then(|o| o.as_deref()) {
        let next = TaskStatus::parse(st_raw).ok_or_else(|| {
            AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid.clone(),
            )
        })?;
        if next != original.status {
            task.apply_status_timing(next, now);
        }
    }
    if task != original {
        task.updated_at = now;
        state
            .storage
            .save_task_atomic(&task)
            .await
            .map_err(|e| AppError::new(e, rid))?;
    }
    Ok(Json(task).into_response())
}

async fn delete_task(
    State(state): State<AppState>,
    Path((channel_id, task_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    state
        .storage
        .delete_task_atomic(&ch.room_id, &ch.id, &task_id, Utc::now())
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn clear_tasks(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    raw_body: axum::body::Bytes,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let targets: Vec<String> = if raw_body.trim_ascii().is_empty() {
        vec!["done".to_string(), "cancelled".to_string()]
    } else {
        let parsed: ClearTasksBody = serde_json::from_slice(&raw_body).map_err(|_| {
            AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid.clone(),
            )
        })?;
        match parsed.statuses {
            None => vec!["done".to_string(), "cancelled".to_string()],
            Some(list) => {
                for raw in &list {
                    if TaskStatus::parse(raw).is_none() {
                        return Err(AppError::new(
                            DomainError::invalid_input("validation_error", "Validation error"),
                            rid,
                        ));
                    }
                }
                list
            }
        }
    };
    let deleted = state
        .storage
        .clear_tasks_atomic(&ch.room_id, &ch.id, &targets, Utc::now())
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(json!({ "clearedCount": deleted })).into_response())
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/channel/{channel_id}/task",
            get(list_tasks).post(create_task),
        )
        .route("/channel/{channel_id}/task/clear", post(clear_tasks))
        .route(
            "/channel/{channel_id}/task/by-seq/{seq}",
            get(get_task_by_seq),
        )
        .route(
            "/channel/{channel_id}/task/{task_id}",
            get(get_task).patch(update_task).delete(delete_task),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use conflua_domain::models::{Channel, ChannelStatus, Room, WorkspaceKind};
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
    use tempfile::tempdir;

    #[tokio::test]
    async fn concurrent_create_task_assigns_contiguous_seqs_and_clear_tasks_is_atomic() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("tasks.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 8).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();

        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "room".into(),
                workspace_path: dir.path().to_string_lossy().to_string(),
                raw_workspace_path: dir.path().to_string_lossy().to_string(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c1".into(),
                room_id: "r1".into(),
                name: "general".into(),
                description: String::new(),
                working_path: dir.path().to_string_lossy().to_string(),
                is_default: true,
                status: ChannelStatus::Active,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now),
                archived_at: None,
            })
            .await
            .unwrap();

        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage.clone(),
        )
        .unwrap();

        let mut handles = Vec::new();
        for i in 0..12 {
            let st = state.clone();
            handles.push(tokio::spawn(async move {
                create_task(
                    State(st),
                    Path("c1".to_string()),
                    None,
                    JsonBody(CreateTaskBody {
                        title: format!("task-{i}"),
                        description: None,
                        status: Some(if i % 2 == 0 { "done" } else { "todo" }.to_string()),
                        parent_task_id: None,
                        depends_on_task_ids: Vec::new(),
                        assignee_member_id: None,
                        note: None,
                        source_message_seq: None,
                    }),
                )
                .await
            }));
        }
        for h in handles {
            let resp = h.await.unwrap().expect("create_task must succeed");
            assert_eq!(resp.status(), StatusCode::CREATED);
        }

        let created = storage.list_tasks("r1", "c1").await.unwrap();
        let seqs: Vec<i64> = created.iter().map(|t| t.seq).collect();
        assert_eq!(seqs, (1..=12).collect::<Vec<_>>());

        let resp = clear_tasks(
            State(state.clone()),
            Path("c1".to_string()),
            None,
            axum::body::Bytes::new(),
        )
        .await
        .expect("clear_tasks must succeed");
        assert_eq!(resp.status(), StatusCode::OK);
        let clear_bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
            .await
            .unwrap();
        let clear_json: serde_json::Value = serde_json::from_slice(&clear_bytes).unwrap();
        assert_eq!(clear_json, json!({ "clearedCount": 6 }));
        let remaining = storage.list_tasks("r1", "c1").await.unwrap();
        assert_eq!(remaining.len(), 6);
        assert!(remaining.iter().all(|t| t.status == TaskStatus::Todo));

        // Verify task events were recorded for create + clear
        let events = storage
            .list_room_events_after("r1", "c1", 0, 50)
            .await
            .unwrap();
        assert!(events
            .iter()
            .any(|e| e.kind == "task" && e.entity_id == "c1"));

        // Verify delete returns 204 and emits task event
        let del_target = remaining[0].id.clone();
        let del_resp = delete_task(
            State(state.clone()),
            Path(("c1".to_string(), del_target.clone())),
            None,
        )
        .await
        .expect("delete_task must succeed");
        assert_eq!(del_resp.status(), StatusCode::NO_CONTENT);
        let events_after_del = storage
            .list_room_events_after("r1", "c1", 0, 50)
            .await
            .unwrap();
        assert!(events_after_del
            .iter()
            .any(|e| e.kind == "task" && e.entity_id == del_target));
    }

    #[tokio::test]
    async fn task_update_clear_flags_validation_and_archived_channel_guards() {
        use axum::body::Body;
        use axum::http::Request;
        use conflua_domain::models::{Member, MemberKind, Presence};
        use tower::ServiceExt;

        let dir = tempdir().unwrap();
        let db_path = dir.path().join("tasks-guard.db");
        let pool = open_sqlite_pool(Some(&db_path), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let now = Utc::now();

        storage
            .insert_room(&Room {
                id: "r1".into(),
                name: "room".into(),
                workspace_path: dir.path().to_string_lossy().to_string(),
                raw_workspace_path: dir.path().to_string_lossy().to_string(),
                description: String::new(),
                created_at: Some(now),
                archived_at: None,
                repository_key: None,
            })
            .await
            .unwrap();
        storage
            .insert_channel(&Channel {
                id: "c1".into(),
                room_id: "r1".into(),
                name: "dev".into(),
                description: String::new(),
                working_path: dir.path().to_string_lossy().to_string(),
                is_default: false,
                status: ChannelStatus::Active,
                workspace_kind: WorkspaceKind::Existing,
                branch: None,
                base_branch: None,
                base_commit: None,
                created_at: Some(now),
                archived_at: None,
            })
            .await
            .unwrap();
        storage
            .insert_member(
                "r1",
                "c1",
                &Member {
                    id: "u1".into(),
                    kind: MemberKind::Human,
                    session_id: None,
                    group_id: None,
                    name: "用户".into(),
                    initials: "用".into(),
                    presence: Presence::Available,
                    activity: "online".into(),
                    activity_source: "ui".into(),
                    observed_at: Some(now),
                    deleted_at: None,
                },
            )
            .await
            .unwrap();

        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage.clone(),
        )
        .unwrap();
        let app = crate::build_app(state);

        let post_task = |body: serde_json::Value| {
            let app = app.clone();
            async move {
                let resp = app
                    .oneshot(
                        Request::builder()
                            .method("POST")
                            .uri("/api/channel/c1/task")
                            .header("content-type", "application/json")
                            .body(Body::from(body.to_string()))
                            .unwrap(),
                    )
                    .await
                    .unwrap();
                let st = resp.status();
                let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
                    .await
                    .unwrap();
                (
                    st,
                    serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
                )
            }
        };

        let (st1, t1) = post_task(json!({"title": "Parent"})).await;
        assert_eq!(st1, StatusCode::CREATED);
        let t1_id = t1["id"].as_str().unwrap().to_string();

        let (st2, t2) = post_task(json!({
            "title": "Child",
            "parentTaskId": t1_id,
            "assigneeMemberId": "u1"
        }))
        .await;
        assert_eq!(st2, StatusCode::CREATED);
        let t2_id = t2["id"].as_str().unwrap().to_string();

        // Invalid status on POST and PATCH returns 422 validation_error matching Python FastAPI parity.
        let (st_bad_create, bad_create_body) =
            post_task(json!({"title": "Bad status", "status": "pending"})).await;
        assert_eq!(st_bad_create, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bad_create_body["code"], "validation_error");
        assert_eq!(bad_create_body["error"], "Validation error");

        let bad_status_patch = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/channel/c1/task/{t2_id}"))
                    .header("content-type", "application/json")
                    .body(Body::from(json!({"status": "pending"}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_status_patch.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let bad_patch_body: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(bad_status_patch.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(bad_patch_body["code"], "validation_error");
        assert_eq!(bad_patch_body["error"], "Validation error");

        // Validation failures: title=null, clearParent+parentTaskId, clearAssignee+assigneeMemberId, unknown field
        for bad in [
            json!({"title": null}),
            json!({"clearParent": true, "parentTaskId": t1_id}),
            json!({"clearAssignee": true, "assigneeMemberId": "u1"}),
            json!({"unknownExtra": 1}),
        ] {
            let resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("PATCH")
                        .uri(format!("/api/channel/c1/task/{t2_id}"))
                        .header("content-type", "application/json")
                        .body(Body::from(bad.to_string()))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
        }

        // clearParent & clearAssignee succeed
        let clear_patch = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/channel/c1/task/{t2_id}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"clearParent": true, "clearAssignee": true}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(clear_patch.status(), StatusCode::OK);
        let patched: serde_json::Value = serde_json::from_slice(
            &axum::body::to_bytes(clear_patch.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(patched["parentTaskId"].is_null());
        assert!(patched["assigneeMemberId"].is_null());

        // Archive channel -> all 4 task writes rejected with 409 channel_archived
        let mut ch = storage.get_channel("c1").await.unwrap();
        ch.status = ChannelStatus::Archived;
        ch.archived_at = Some(Utc::now());
        storage.update_channel(&ch).await.unwrap();

        let (st_arch_create, body_arch_create) = post_task(json!({"title": "Blocked"})).await;
        assert_eq!(st_arch_create, StatusCode::CONFLICT);
        assert_eq!(body_arch_create["code"], "channel_archived");

        let arch_patch = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/channel/c1/task/{t1_id}"))
                    .header("content-type", "application/json")
                    .body(Body::from(json!({"title": "Nope"}).to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(arch_patch.status(), StatusCode::CONFLICT);

        let arch_del = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/channel/c1/task/{t1_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(arch_del.status(), StatusCode::CONFLICT);

        let arch_clear = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/channel/c1/task/clear")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(arch_clear.status(), StatusCode::CONFLICT);
    }
}
