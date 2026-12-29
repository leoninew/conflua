use std::collections::BTreeMap;
use std::sync::OnceLock;

use axum::extract::{Extension, Multipart, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use conflua_domain::domain_error::DomainError;
use conflua_domain::preferences::{
    AgentPreferences, PreferencesPatch, StoredAgentsPreferences, StoredPreferences,
};
use conflua_domain::ui_order::UpdateUiOrder;
use conflua_workspace::{
    build_workspace_roots, WorkspaceChannelRef, WorkspaceRoot, DEFAULT_SEARCH_LIMIT,
    DEFAULT_TREE_LIMIT,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::error::{
    deserialize_some, get_req_id, workspace_error_response, AppError, AppResult, JsonBody,
    RequestId,
};
use crate::state::AppState;

// -------------------- Preferences --------------------

fn language_from_locale_hint(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalized = trimmed
        .split('.')
        .next()
        .unwrap_or("")
        .split('@')
        .next()
        .unwrap_or("")
        .replace('_', "-")
        .to_ascii_lowercase();
    if normalized.is_empty() || normalized == "c" || normalized == "posix" {
        return None;
    }
    let primary = normalized.split('-').next().unwrap_or("");
    if primary == "zh" {
        Some("zh-CN")
    } else {
        Some("en")
    }
}

#[cfg(any(target_os = "macos", test))]
fn first_apple_language(raw: &str) -> Option<&str> {
    for line in raw.lines() {
        let trimmed = line.trim().trim_end_matches(',');
        if trimmed.is_empty() || trimmed == "(" || trimmed == ")" {
            continue;
        }
        let value = trimmed.trim_matches('"').trim();
        if !value.is_empty() {
            return Some(value);
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn detect_macos_system_language() -> Option<&'static str> {
    let output = std::process::Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    first_apple_language(&text).and_then(language_from_locale_hint)
}

fn detect_system_language() -> &'static str {
    static DETECTED: OnceLock<&'static str> = OnceLock::new();
    DETECTED.get_or_init(|| {
        for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(val) = std::env::var(var) {
                if let Some(lang) = language_from_locale_hint(&val) {
                    return lang;
                }
            }
        }
        #[cfg(target_os = "macos")]
        if let Some(lang) = detect_macos_system_language() {
            return lang;
        }
        "en"
    })
}

fn resolve_language_with_system(language: &str, system_language: &'static str) -> &'static str {
    match language.trim() {
        "zh-CN" => "zh-CN",
        "en" => "en",
        _ => system_language,
    }
}

fn resolved_agent_response(
    agent: Option<&AgentPreferences>,
    default_path: &str,
    default_permission: &str,
) -> Value {
    let path = agent
        .and_then(|a| a.path.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_path);
    let permission = agent
        .and_then(|a| a.permission.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_permission);
    let models = agent.and_then(|a| a.models.clone()).unwrap_or_default();
    let https_proxy = agent.and_then(|a| a.https_proxy.as_deref()).unwrap_or("");
    json!({
        "path": path,
        "permission": permission,
        "models": models,
        "HTTPS_PROXY": https_proxy,
    })
}

fn preferences_response_with_system(
    prefs: &StoredPreferences,
    system_language: &'static str,
) -> Value {
    let language = match prefs.language.trim() {
        "zh-CN" => "zh-CN",
        "en" => "en",
        _ => "system",
    };
    let resolved_language = resolve_language_with_system(language, system_language);
    let theme = match prefs.theme.trim() {
        "light" => "light",
        "dark" => "dark",
        _ => "system",
    };
    let user_name = prefs.user_name.as_deref().unwrap_or("");
    let external_editor = prefs
        .external_editor
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("auto");
    let external_editor_command = prefs.external_editor_command.as_deref().unwrap_or("");
    let agents = prefs.agents.as_ref();
    let mut map = serde_json::Map::new();
    map.insert("language".into(), json!(language));
    map.insert("resolvedLanguage".into(), json!(resolved_language));
    map.insert("theme".into(), json!(theme));
    map.insert("userName".into(), json!(user_name));
    map.insert("externalEditor".into(), json!(external_editor));
    map.insert(
        "externalEditorCommand".into(),
        json!(external_editor_command),
    );
    map.insert(
        "agents".into(),
        json!({
            "codex": resolved_agent_response(
                agents.and_then(|a| a.codex.as_ref()),
                "codex",
                "full-access",
            ),
            "antigravity": resolved_agent_response(
                agents.and_then(|a| a.antigravity.as_ref()),
                "agy",
                "full-access",
            ),
            "grok": resolved_agent_response(
                agents.and_then(|a| a.grok.as_ref()),
                "grok",
                "full-access",
            ),
            "claude": resolved_agent_response(
                agents.and_then(|a| a.claude.as_ref()),
                "claude",
                "full-access",
            ),
        }),
    );
    Value::Object(map)
}

fn preferences_response(prefs: &StoredPreferences) -> Value {
    preferences_response_with_system(prefs, detect_system_language())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateAgentSectionBody {
    #[serde(default, deserialize_with = "deserialize_some")]
    path: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    permission: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    models: Option<Option<Vec<String>>>,
    #[serde(default, rename = "HTTPS_PROXY", deserialize_with = "deserialize_some")]
    https_proxy: Option<Option<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateAgentsBody {
    #[serde(default, deserialize_with = "deserialize_some")]
    codex: Option<Option<UpdateAgentSectionBody>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    antigravity: Option<Option<UpdateAgentSectionBody>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    grok: Option<Option<UpdateAgentSectionBody>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    claude: Option<Option<UpdateAgentSectionBody>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdatePreferencesBody {
    #[serde(default, deserialize_with = "deserialize_some")]
    language: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    theme: Option<Option<String>>,
    #[serde(default, alias = "user_name", deserialize_with = "deserialize_some")]
    user_name: Option<Option<String>>,
    #[serde(
        default,
        alias = "external_editor",
        deserialize_with = "deserialize_some"
    )]
    external_editor: Option<Option<String>>,
    #[serde(
        default,
        alias = "external_editor_command",
        deserialize_with = "deserialize_some"
    )]
    external_editor_command: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    agents: Option<Option<UpdateAgentsBody>>,
}

fn reject_explicit_null<T>(
    field: Option<Option<T>>,
    message: &'static str,
) -> Result<Option<T>, DomainError> {
    match field {
        None => Ok(None),
        Some(None) => Err(DomainError::invalid_input("validation_error", message)),
        Some(Some(val)) => Ok(Some(val)),
    }
}

fn convert_agent_section_body(
    section: UpdateAgentSectionBody,
    runtime: &str,
) -> Result<AgentPreferences, DomainError> {
    let msg = "Agent preference values cannot be null";
    let path = reject_explicit_null(section.path, msg)?;
    let permission = reject_explicit_null(section.permission, msg)?;
    let models = reject_explicit_null(section.models, msg)?;
    let https_proxy = reject_explicit_null(section.https_proxy, msg)?;
    if path.is_none() && permission.is_none() && models.is_none() && https_proxy.is_none() {
        return Err(DomainError::invalid_input(
            "validation_error",
            format!("At least one {runtime} preference is required"),
        ));
    }
    Ok(AgentPreferences {
        path,
        permission,
        models,
        https_proxy,
        extra: Default::default(),
    })
}

fn convert_agents_body(body: UpdateAgentsBody) -> Result<StoredAgentsPreferences, DomainError> {
    let msg = "Agent preference sections cannot be null";
    let codex = reject_explicit_null(body.codex, msg)?
        .map(|s| convert_agent_section_body(s, "codex"))
        .transpose()?;
    let antigravity = reject_explicit_null(body.antigravity, msg)?
        .map(|s| convert_agent_section_body(s, "antigravity"))
        .transpose()?;
    let grok = reject_explicit_null(body.grok, msg)?
        .map(|s| convert_agent_section_body(s, "grok"))
        .transpose()?;
    let claude = reject_explicit_null(body.claude, msg)?
        .map(|s| convert_agent_section_body(s, "claude"))
        .transpose()?;
    Ok(StoredAgentsPreferences {
        codex,
        antigravity,
        grok,
        claude,
        extra: Default::default(),
    })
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
    let null_msg = "Preference values cannot be null";
    let raw_patch = PreferencesPatch {
        language: reject_explicit_null(body.language, null_msg)
            .map_err(|e| AppError::new(e, rid.clone()))?,
        theme: reject_explicit_null(body.theme, null_msg)
            .map_err(|e| AppError::new(e, rid.clone()))?,
        user_name: reject_explicit_null(body.user_name, null_msg)
            .map_err(|e| AppError::new(e, rid.clone()))?,
        external_editor: reject_explicit_null(body.external_editor, null_msg)
            .map_err(|e| AppError::new(e, rid.clone()))?,
        external_editor_command: reject_explicit_null(body.external_editor_command, null_msg)
            .map_err(|e| AppError::new(e, rid.clone()))?,
        agents: reject_explicit_null(body.agents, null_msg)
            .map_err(|e| AppError::new(e, rid.clone()))?
            .map(convert_agents_body)
            .transpose()
            .map_err(|e| AppError::new(e, rid.clone()))?,
    };
    let validated = raw_patch
        .validate_and_normalize()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let has_agents_patch = validated.agents.is_some();
    let updated = state
        .preferences
        .update(validated)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_response_includes_resolved_language_and_defaults() {
        let prefs = StoredPreferences::default();
        let resp = preferences_response_with_system(&prefs, "zh-CN");
        assert_eq!(resp["language"], "system");
        assert_eq!(resp["resolvedLanguage"], "zh-CN");
        assert_eq!(resp["theme"], "system");
        assert_eq!(resp["userName"], "");
        assert_eq!(resp["externalEditor"], "auto");
        assert_eq!(resp["externalEditorCommand"], "");
        assert_eq!(resp["agents"]["codex"]["path"], "codex");
        assert_eq!(resp["agents"]["codex"]["permission"], "full-access");
        assert_eq!(resp["agents"]["codex"]["models"], json!([]));
        assert_eq!(resp["agents"]["codex"]["HTTPS_PROXY"], "");
        assert_eq!(resp["agents"]["antigravity"]["path"], "agy");
        assert_eq!(resp["agents"]["grok"]["path"], "grok");
        assert_eq!(resp["agents"]["claude"]["path"], "claude");
    }

    #[test]
    fn preferences_response_respects_explicit_language_and_agent_overrides() {
        let mut prefs = StoredPreferences {
            language: "en".into(),
            theme: "light".into(),
            ..Default::default()
        };
        prefs.agents = Some(StoredAgentsPreferences {
            antigravity: Some(AgentPreferences {
                https_proxy: Some("http://127.0.0.1:7890".into()),
                models: Some(vec!["gemini-4-neon".into()]),
                ..Default::default()
            }),
            ..Default::default()
        });
        let resp = preferences_response_with_system(&prefs, "zh-CN");
        assert_eq!(resp["language"], "en");
        assert_eq!(resp["resolvedLanguage"], "en");
        assert_eq!(resp["agents"]["antigravity"]["path"], "agy");
        assert_eq!(resp["agents"]["antigravity"]["permission"], "full-access");
        assert_eq!(
            resp["agents"]["antigravity"]["HTTPS_PROXY"],
            "http://127.0.0.1:7890"
        );
        assert_eq!(
            resp["agents"]["antigravity"]["models"],
            json!(["gemini-4-neon"])
        );
    }

    #[test]
    fn locale_hint_parses_zh_and_en() {
        assert_eq!(language_from_locale_hint("zh_CN.UTF-8"), Some("zh-CN"));
        assert_eq!(language_from_locale_hint("zh-Hans-CN"), Some("zh-CN"));
        assert_eq!(language_from_locale_hint("en_US.UTF-8"), Some("en"));
        assert_eq!(language_from_locale_hint("C.UTF-8"), None);
        assert_eq!(language_from_locale_hint("POSIX"), None);
        assert_eq!(
            first_apple_language("(\n    \"zh-Hans-CN\",\n    \"en-CN\"\n)"),
            Some("zh-Hans-CN")
        );
    }

    #[tokio::test]
    async fn patch_preferences_enforces_strict_422_validation() {
        use axum::body::Body;
        use axum::http::{header, Request};
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use tempfile::tempdir;
        use tower::ServiceExt;

        let dir = tempdir().unwrap();
        let db = dir.path().join("prefs.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage,
        )
        .unwrap();
        let app = crate::build_app(state);

        let send_patch = |payload: Value| {
            let app = app.clone();
            async move {
                let req = Request::builder()
                    .method("PATCH")
                    .uri("/api/preferences")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(payload.to_string()))
                    .unwrap();
                let resp = app.oneshot(req).await.unwrap();
                let status = resp.status();
                let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
                    .await
                    .unwrap();
                let body: Value = serde_json::from_slice(&bytes).unwrap();
                (status, body)
            }
        };

        for bad in [
            json!({}),
            json!({"language": null}),
            json!({"language": "fr"}),
            json!({"theme": "neon"}),
            json!({"externalEditor": "emacs"}),
            json!({"userName": "a\x01b"}),
            json!({"unknownField": true}),
            json!({"agents": {}}),
            json!({"agents": {"codex": {}}}),
            json!({"agents": {"codex": {"path": null}}}),
            json!({"agents": {"codex": {"permission": "plan"}}}),
            json!({"agents": {"codex": {"HTTPS_PROXY": "ftp://127.0.0.1:21"}}}),
            json!({"agents": {"codex": {"HTTPS_PROXY": "http://user:pass@127.0.0.1:7890"}}}),
            json!({"agents": {"codex": {"HTTPS_PROXY": "http://127.0.0.1:7890/api"}}}),
        ] {
            let (status, body) = send_patch(bad.clone()).await;
            assert_eq!(
                status,
                StatusCode::UNPROCESSABLE_ENTITY,
                "must reject {bad}"
            );
            assert_eq!(body["code"], "validation_error");
        }

        let (status, ok_body) = send_patch(json!({
            "theme": "dark",
            "agents": {
                "codex": {
                    "HTTPS_PROXY": "http://127.0.0.1:7890"
                }
            }
        }))
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(ok_body["theme"], "dark");
        assert_eq!(
            ok_body["agents"]["codex"]["HTTPS_PROXY"],
            "http://127.0.0.1:7890"
        );
    }
}
