use std::collections::BTreeMap;

use axum::extract::{Extension, Multipart, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use conflua_domain::domain_error::DomainError;
use conflua_domain::preferences::{PreferencesPatch, StoredAgentsPreferences, StoredPreferences};
use conflua_domain::ui_order::UpdateUiOrder;
use conflua_workspace::{
    build_workspace_roots, WorkspaceChannelRef, WorkspaceRoot, DEFAULT_SEARCH_LIMIT,
    DEFAULT_TREE_LIMIT,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::{
    get_req_id, workspace_error_response, AppError, AppResult, JsonBody, RequestId,
};
use crate::state::AppState;

// -------------------- Preferences --------------------

fn preferences_response(prefs: &StoredPreferences) -> Value {
    let agents = prefs.agents.clone().unwrap_or_default();
    let mut map = serde_json::Map::new();
    map.insert("language".into(), json!(prefs.language));
    map.insert("theme".into(), json!(prefs.theme));
    map.insert("userName".into(), json!(prefs.user_name));
    map.insert("externalEditor".into(), json!(prefs.external_editor));
    map.insert(
        "externalEditorCommand".into(),
        json!(prefs.external_editor_command),
    );
    map.insert(
        "agents".into(),
        json!({
            "codex": agents.codex.unwrap_or_default(),
            "antigravity": agents.antigravity.unwrap_or_default(),
            "grok": agents.grok.unwrap_or_default(),
            "claude": agents.claude.unwrap_or_default(),
        }),
    );
    Value::Object(map)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdatePreferencesBody {
    language: Option<String>,
    theme: Option<String>,
    user_name: Option<String>,
    external_editor: Option<String>,
    external_editor_command: Option<String>,
    agents: Option<StoredAgentsPreferences>,
}

async fn get_preferences(
    State(state): State<AppState>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let prefs = state
        .preferences
        .load()
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(preferences_response(&prefs)).into_response())
}

async fn update_preferences(
    State(state): State<AppState>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<UpdatePreferencesBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let has_agents_patch = body.agents.is_some();
    let updated = state
        .preferences
        .update(PreferencesPatch {
            language: body.language,
            theme: body.theme,
            user_name: body.user_name,
            external_editor: body.external_editor,
            external_editor_command: body.external_editor_command,
            agents: body.agents,
        })
        .map_err(|e| AppError::new(e, rid))?;
    if has_agents_patch {
        state.runtime_adapter.invalidate_agent_setup_cache();
    }
    Ok(Json(preferences_response(&updated)).into_response())
}

async fn apply_codex_proxy(
    State(state): State<AppState>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    state
        .runtime_adapter
        .apply_codex_proxy()
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

// -------------------- UI Order --------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateUiOrderBody {
    rooms: Option<Vec<String>>,
    collapsed_rooms: Option<Vec<String>>,
    channels: Option<BTreeMap<String, Option<Vec<String>>>>,
    member_trees: Option<BTreeMap<String, Option<Vec<String>>>>,
}

async fn get_ui_order(
    State(state): State<AppState>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let order = state.ui_order.load().map_err(|e| AppError::new(e, rid))?;
    Ok(Json(order).into_response())
}

async fn update_ui_order(
    State(state): State<AppState>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<UpdateUiOrderBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let updated = state
        .ui_order
        .update(UpdateUiOrder {
            rooms: body.rooms,
            collapsed_rooms: body.collapsed_rooms,
            channels: body.channels,
            member_trees: body.member_trees,
        })
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(updated).into_response())
}

// -------------------- Images --------------------

async fn upload_image(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    mut multipart: Multipart,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let mut content: Option<Vec<u8>> = None;
    while let Some(field) = multipart.next_field().await.map_err(|_| {
        AppError::new(
            DomainError::invalid_input("image_invalid", "Invalid multipart upload"),
            rid.clone(),
        )
    })? {
        if field.name() == Some("file") {
            let bytes = field.bytes().await.map_err(|_| {
                AppError::new(
                    DomainError::invalid_input("image_invalid", "Unable to read image upload"),
                    rid.clone(),
                )
            })?;
            content = Some(bytes.to_vec());
            break;
        }
    }
    let Some(bytes) = content else {
        return Err(AppError::new(
            DomainError::invalid_input("image_invalid", "Missing file field"),
            rid,
        ));
    };

    let ch_store = state
        .images
        .for_channel(&ch.id)
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let stored = ch_store
        .save(&ch.room_id, &bytes)
        .map_err(|e| AppError::new(e, rid))?;
    let url = format!("/api/channel/{}/image/{}", ch.id, stored.id);
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": stored.id,
            "imageId": stored.id,
            "url": url,
            "markdown": format!("![]({url})"),
            "mediaType": stored.media_type,
            "sizeBytes": stored.size_bytes,
        })),
    )
        .into_response())
}

async fn read_image(
    State(state): State<AppState>,
    Path((channel_id, image_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let ch_store = state
        .images
        .for_channel(&ch.id)
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let stored = ch_store
        .read(&ch.room_id, &image_id)
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let bytes = std::fs::read(&stored.path).map_err(|_| {
        AppError::new(
            DomainError::not_found("image_not_found", "Image not found"),
            rid,
        )
    })?;
    Ok((
        StatusCode::OK,
        [
            ("content-type", stored.media_type),
            ("x-content-type-options", "nosniff".to_string()),
            (
                "cache-control",
                "private, max-age=31536000, immutable".to_string(),
            ),
        ],
        bytes,
    )
        .into_response())
}

// -------------------- Workspace Files --------------------

async fn load_roots(
    state: &AppState,
    room_id: &str,
    rid: &str,
) -> Result<Vec<WorkspaceRoot>, AppError> {
    let room = state
        .storage
        .get_room(room_id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    let channels = state
        .storage
        .list_channels(&room.id, Some("active"))
        .await
        .unwrap_or_default();
    let ch_refs: Vec<WorkspaceChannelRef> = channels
        .into_iter()
        .map(|c| WorkspaceChannelRef {
            id: c.id,
            name: c.name,
            status: c.status.as_str().to_string(),
            working_path: if c.working_path.is_empty() {
                room.workspace_path.clone()
            } else {
                c.working_path
            },
            branch: c.branch,
        })
        .collect();
    let discovered = state.workspace.discover_git_worktrees(&room.workspace_path);
    Ok(build_workspace_roots(
        &room.workspace_path,
        &ch_refs,
        &discovered,
    ))
}

#[derive(Debug, Deserialize)]
struct TreeQuery {
    #[serde(default = "default_main")]
    root_id: String,
    #[serde(default)]
    path: String,
    #[serde(default = "default_true")]
    include_hidden: bool,
    #[serde(default = "default_tree_limit")]
    limit: usize,
}

fn default_main() -> String {
    "main".to_string()
}

fn default_true() -> bool {
    true
}

fn default_tree_limit() -> usize {
    DEFAULT_TREE_LIMIT
}

#[derive(Debug, Deserialize)]
struct SearchQuery {
    #[serde(default)]
    q: String,
    root_id: Option<String>,
    #[serde(default = "default_search_limit")]
    limit: usize,
}

fn default_search_limit() -> usize {
    DEFAULT_SEARCH_LIMIT
}

#[derive(Debug, Deserialize)]
struct FileQuery {
    #[serde(default = "default_main")]
    root_id: String,
    #[serde(default)]
    path: String,
}

#[derive(Debug, Deserialize)]
struct GitChangesQuery {
    root_id: Option<String>,
}

async fn workspace_roots(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let roots = load_roots(&state, &room_id, &rid).await?;
    Ok(Json(state.workspace.list_roots(&room_id, &roots)).into_response())
}

async fn workspace_tree(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    Query(query): Query<TreeQuery>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    match state.workspace.tree(
        &roots,
        &query.root_id,
        &query.path,
        query.include_hidden,
        Some(query.limit),
    ) {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => workspace_error_response(err, &rid),
    }
}

async fn workspace_search(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    Query(query): Query<SearchQuery>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    match state.workspace.search(
        &roots,
        &query.q,
        query.root_id.as_deref(),
        Some(query.limit),
    ) {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => workspace_error_response(err, &rid),
    }
}

async fn workspace_file(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    Query(query): Query<FileQuery>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    match state
        .workspace
        .read_file(&roots, &query.root_id, &query.path)
    {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => workspace_error_response(err, &rid),
    }
}

async fn workspace_raw(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    Query(query): Query<FileQuery>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    match state
        .workspace
        .read_raw_image(&roots, &query.root_id, &query.path)
    {
        Ok(img) => {
            let Ok(bytes) = std::fs::read(&img.path) else {
                return AppError::new(
                    DomainError::not_found("workspace_file_not_found", "File not found"),
                    rid,
                )
                .into_response();
            };
            let mut resp = (
                StatusCode::OK,
                [
                    ("content-type", img.media_type.clone()),
                    ("x-content-type-options", "nosniff".to_string()),
                    ("cache-control", "private, no-cache".to_string()),
                ],
                bytes,
            )
                .into_response();
            if img.media_type == "image/svg+xml" {
                resp.headers_mut().insert(
                    "content-security-policy",
                    axum::http::HeaderValue::from_static("sandbox"),
                );
            }
            resp
        }
        Err(err) => workspace_error_response(err, &rid),
    }
}

async fn workspace_git_changes(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    Query(query): Query<GitChangesQuery>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    match state
        .workspace
        .git_changes(&room_id, &roots, query.root_id.as_deref())
    {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => workspace_error_response(err, &rid),
    }
}

async fn workspace_git_diff(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    Query(query): Query<FileQuery>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    match state
        .workspace
        .git_diff(&roots, &query.root_id, &query.path)
    {
        Ok(resp) => Json(resp).into_response(),
        Err(err) => workspace_error_response(err, &rid),
    }
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/preferences",
            get(get_preferences).patch(update_preferences),
        )
        .route("/preferences/codex-proxy/apply", post(apply_codex_proxy))
        .route("/preferences/apply-codex-proxy", post(apply_codex_proxy))
        .route("/ui-order", get(get_ui_order).patch(update_ui_order))
        .route("/channel/{channel_id}/image", post(upload_image))
        .route("/channel/{channel_id}/image/{image_id}", get(read_image))
        .route("/room/{room_id}/workspace/roots", get(workspace_roots))
        .route("/room/{room_id}/workspace/tree", get(workspace_tree))
        .route("/room/{room_id}/workspace/search", get(workspace_search))
        .route("/room/{room_id}/workspace/file", get(workspace_file))
        .route("/room/{room_id}/workspace/raw", get(workspace_raw))
        .route(
            "/room/{room_id}/workspace/git/changes",
            get(workspace_git_changes),
        )
        .route(
            "/room/{room_id}/workspace/git/diff",
            get(workspace_git_diff),
        )
}
