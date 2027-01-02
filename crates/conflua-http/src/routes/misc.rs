use std::collections::{BTreeMap, HashMap};
use std::path::{Path as FsPath, PathBuf};
use std::sync::OnceLock;
use std::time::UNIX_EPOCH;

use axum::extract::multipart::MultipartRejection;
use axum::extract::{DefaultBodyLimit, Extension, Multipart, Path, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use conflua_domain::domain_error::DomainError;
use conflua_domain::models::{Channel, MemberKind, Presence};
use conflua_domain::preferences::{
    AgentPreferences, PreferencesPatch, StoredAgentsPreferences, StoredPreferences,
};
use conflua_domain::ui_order::UpdateUiOrder;
use conflua_workspace::dto::{WorkspaceGitLogOptions, WorkspaceGitLogOrder, WorkspaceGitResetMode};
use conflua_workspace::path_policy::{
    MAX_GIT_AUTHOR_LEN, MAX_GIT_LOG_BRANCHES, MAX_GIT_STASH_INDEX, MAX_GIT_STASH_MESSAGE_LEN,
    MAX_GIT_TAG_MESSAGE_LEN,
};
use conflua_workspace::{
    build_workspace_roots, normalize_workspace_identity, normalize_workspace_path,
    WorkspaceBusyAgent, WorkspaceChannelRef, WorkspaceGitPullMode, WorkspaceRoot,
    DEFAULT_GIT_LOG_LIMIT, DEFAULT_SEARCH_LIMIT, DEFAULT_TREE_LIMIT, MAX_GIT_BRANCH_LEN,
    MAX_GIT_LOG_LIMIT, MAX_GIT_LOG_SKIP, MAX_GIT_SEARCH_LEN, MAX_SEARCH_LIMIT, MAX_TREE_LIMIT,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tower::ServiceExt;
use tower_http::services::ServeFile;

use crate::error::{
    deserialize_some, get_req_id, validate_caller_room_session_any, validate_caller_session,
    workspace_error_response, AppError, AppResult, JsonBody, QueryParams, RequestId,
};
use crate::state::AppState;

// -------------------- Preferences --------------------

#[cfg(any(not(windows), test))]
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

#[cfg(windows)]
fn detect_windows_system_language() -> &'static str {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // SAFETY: GetUserDefaultUILanguage takes no arguments and returns a LANGID u16.
    let lang_id = unsafe { GetUserDefaultUILanguage() };
    if (lang_id & 0x03FF) == 0x04 {
        "zh-CN"
    } else {
        "en"
    }
}

fn detect_system_language() -> &'static str {
    static DETECTED: OnceLock<&'static str> = OnceLock::new();
    DETECTED.get_or_init(|| {
        #[cfg(windows)]
        {
            detect_windows_system_language()
        }
        #[cfg(not(windows))]
        {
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
        }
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
    let default_model = agent
        .and_then(|a| a.default_model.as_deref())
        .map(str::trim)
        .unwrap_or("");
    let model_reasoning_efforts = agent
        .and_then(|a| a.model_reasoning_efforts.clone())
        .unwrap_or_default();
    let https_proxy = agent.and_then(|a| a.https_proxy.as_deref()).unwrap_or("");
    json!({
        "path": path,
        "permission": permission,
        "models": models,
        "defaultModel": default_model,
        "modelReasoningEfforts": model_reasoning_efforts,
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
    #[serde(
        default,
        rename = "defaultModel",
        deserialize_with = "deserialize_some"
    )]
    default_model: Option<Option<String>>,
    #[serde(
        default,
        rename = "modelReasoningEfforts",
        deserialize_with = "deserialize_some"
    )]
    model_reasoning_efforts: Option<Option<std::collections::BTreeMap<String, String>>>,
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
    let default_model = reject_explicit_null(section.default_model, msg)?;
    let model_reasoning_efforts = reject_explicit_null(section.model_reasoning_efforts, msg)?;
    let https_proxy = reject_explicit_null(section.https_proxy, msg)?;
    if path.is_none()
        && permission.is_none()
        && models.is_none()
        && default_model.is_none()
        && model_reasoning_efforts.is_none()
        && https_proxy.is_none()
    {
        return Err(DomainError::invalid_input(
            "validation_error",
            format!("At least one {runtime} preference is required"),
        ));
    }
    Ok(AgentPreferences {
        path,
        permission,
        models,
        default_model,
        model_reasoning_efforts,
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
    let preferences = state.preferences.clone();
    let payload = tokio::task::spawn_blocking(move || -> Result<Value, DomainError> {
        let prefs = preferences.load()?;
        Ok(preferences_response(&prefs))
    })
    .await
    .map_err(|err| {
        AppError::new(
            DomainError::internal(
                "internal_error",
                format!("preferences load task failed: {err}"),
            ),
            rid.clone(),
        )
    })?
    .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(payload).into_response())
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
    let preferences = state.preferences.clone();
    let payload = tokio::task::spawn_blocking(move || -> Result<Value, DomainError> {
        let updated = preferences.update(validated)?;
        Ok(preferences_response(&updated))
    })
    .await
    .map_err(|err| {
        AppError::new(
            DomainError::internal(
                "internal_error",
                format!("preferences update task failed: {err}"),
            ),
            rid.clone(),
        )
    })?
    .map_err(|e| AppError::new(e, rid))?;
    if has_agents_patch {
        state.runtime_adapter.invalidate_agent_setup_cache();
    }
    Ok(Json(payload).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ApplyCodexProxyBody {
    confirmed: bool,
}

async fn apply_codex_proxy(
    State(state): State<AppState>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<ApplyCodexProxyBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    if !body.confirmed {
        return Err(AppError::new(
            DomainError::invalid_input(
                "validation_error",
                "confirmed must be true to apply codex proxy",
            ),
            rid,
        ));
    }
    state
        .runtime_adapter
        .apply_codex_proxy()
        .await
        .map_err(|e| AppError::new(e, rid))?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

// -------------------- UI Order --------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct UpdateUiOrderBody {
    #[serde(default, deserialize_with = "deserialize_some")]
    rooms: Option<Option<Vec<String>>>,
    #[serde(
        default,
        alias = "collapsed_rooms",
        deserialize_with = "deserialize_some"
    )]
    collapsed_rooms: Option<Option<Vec<String>>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    channels: Option<Option<BTreeMap<String, Option<Vec<String>>>>>,
    #[serde(default, alias = "member_trees", deserialize_with = "deserialize_some")]
    member_trees: Option<Option<BTreeMap<String, Option<Vec<String>>>>>,
}

async fn get_ui_order(
    State(state): State<AppState>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ui_order = state.ui_order.clone();
    let order = tokio::task::spawn_blocking(move || ui_order.load())
        .await
        .map_err(|err| {
            AppError::new(
                DomainError::internal(
                    "internal_error",
                    format!("ui order load task failed: {err}"),
                ),
                rid.clone(),
            )
        })?
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(order).into_response())
}

async fn update_ui_order(
    State(state): State<AppState>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<UpdateUiOrderBody>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let null_msg = "UI order sections cannot be null";
    let raw_patch = UpdateUiOrder {
        rooms: reject_explicit_null(body.rooms, null_msg)
            .map_err(|e| AppError::new(e, rid.clone()))?,
        collapsed_rooms: reject_explicit_null(body.collapsed_rooms, null_msg)
            .map_err(|e| AppError::new(e, rid.clone()))?,
        channels: reject_explicit_null(body.channels, null_msg)
            .map_err(|e| AppError::new(e, rid.clone()))?,
        member_trees: reject_explicit_null(body.member_trees, null_msg)
            .map_err(|e| AppError::new(e, rid.clone()))?,
    };
    let validated = raw_patch
        .validate_and_normalize()
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let ui_order = state.ui_order.clone();
    let updated = tokio::task::spawn_blocking(move || ui_order.update(validated))
        .await
        .map_err(|err| {
            AppError::new(
                DomainError::internal(
                    "internal_error",
                    format!("ui order update task failed: {err}"),
                ),
                rid.clone(),
            )
        })?
        .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(updated).into_response())
}

// -------------------- Images & Conditional Binary File Serving --------------------

const IMAGE_UPLOAD_BODY_LIMIT_BYTES: usize = 16 * 1024 * 1024;

fn etag_matches_if_none_match(header_val: &str, etag: &str) -> bool {
    let target = etag.trim();
    header_val.split(',').any(|raw| {
        let candidate = raw.trim();
        candidate == "*"
            || candidate == target
            || candidate
                .strip_prefix("W/")
                .or_else(|| candidate.strip_prefix("w/"))
                .is_some_and(|stripped| stripped.trim() == target)
    })
}

#[allow(clippy::too_many_arguments)]
async fn serve_static_binary_file(
    path: PathBuf,
    media_type: String,
    cache_control: &'static str,
    csp: Option<&'static str>,
    not_found_code: &'static str,
    not_found_msg: &'static str,
    rid: String,
    request: Request,
) -> Response {
    let meta_path = path.clone();
    let meta_res = tokio::task::spawn_blocking(move || std::fs::metadata(&meta_path)).await;
    let Ok(Ok(meta)) = meta_res else {
        return AppError::new(DomainError::not_found(not_found_code, not_found_msg), rid)
            .into_response();
    };
    if !meta.is_file() {
        return AppError::new(DomainError::not_found(not_found_code, not_found_msg), rid)
            .into_response();
    }
    let mtime_ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let etag = format!("\"{:x}-{:x}\"", meta.len(), mtime_ns);

    if let Some(inm) = request
        .headers()
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
    {
        if etag_matches_if_none_match(inm, &etag) {
            let mut resp = StatusCode::NOT_MODIFIED.into_response();
            let headers = resp.headers_mut();
            if let Ok(v) = HeaderValue::from_str(&etag) {
                headers.insert(header::ETAG, v);
            }
            headers.insert(
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            );
            headers.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static(cache_control),
            );
            if let Some(policy) = csp {
                headers.insert(
                    header::CONTENT_SECURITY_POLICY,
                    HeaderValue::from_static(policy),
                );
            }
            return resp;
        }
    }

    let mut resp = match ServeFile::new(&path).oneshot(request).await {
        Ok(r) => r.into_response(),
        Err(infallible) => match infallible {},
    };
    if resp.status() == StatusCode::NOT_FOUND {
        return AppError::new(DomainError::not_found(not_found_code, not_found_msg), rid)
            .into_response();
    }
    if resp.status().is_success() || resp.status() == StatusCode::NOT_MODIFIED {
        let is_not_modified = resp.status() == StatusCode::NOT_MODIFIED;
        let headers = resp.headers_mut();
        if !is_not_modified {
            if let Ok(ct) = HeaderValue::from_str(&media_type) {
                headers.insert(header::CONTENT_TYPE, ct);
            }
        }
        if let Ok(v) = HeaderValue::from_str(&etag) {
            headers.insert(header::ETAG, v);
        }
        headers.insert(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        );
        headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static(cache_control),
        );
        if let Some(policy) = csp {
            headers.insert(
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static(policy),
            );
        }
    }
    resp
}

async fn upload_image(
    State(state): State<AppState>,
    Path(channel_id): Path<String>,
    headers: HeaderMap,
    ext: Option<Extension<RequestId>>,
    multipart_res: Result<Multipart, MultipartRejection>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    validate_caller_room_session_any(&state, &headers, &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    ch.require_active()
        .map_err(|e| AppError::new(e, rid.clone()))?;

    let mut multipart = multipart_res.map_err(|_| {
        AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid.clone(),
        )
    })?;

    let max_read = state.config.image_max_bytes.saturating_add(1);
    let mut content: Option<Vec<u8>> = None;
    while let Some(mut field) = multipart.next_field().await.map_err(|err| {
        if err.status() == StatusCode::PAYLOAD_TOO_LARGE {
            AppError::new(
                DomainError::invalid_input("image_too_large", "Image exceeds the size limit"),
                rid.clone(),
            )
        } else {
            AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid.clone(),
            )
        }
    })? {
        if field.name() == Some("file") {
            let mut buf = Vec::new();
            while let Some(chunk) = field.chunk().await.map_err(|err| {
                if err.status() == StatusCode::PAYLOAD_TOO_LARGE {
                    AppError::new(
                        DomainError::invalid_input(
                            "image_too_large",
                            "Image exceeds the size limit",
                        ),
                        rid.clone(),
                    )
                } else {
                    AppError::new(
                        DomainError::invalid_input("image_invalid", "Unable to read image upload"),
                        rid.clone(),
                    )
                }
            })? {
                let remaining = max_read.saturating_sub(buf.len());
                if remaining == 0 {
                    break;
                }
                let take = chunk.len().min(remaining);
                buf.extend_from_slice(&chunk[..take]);
                if buf.len() >= max_read {
                    break;
                }
            }
            content = Some(buf);
            break;
        }
    }
    let Some(bytes) = content else {
        return Err(AppError::new(
            DomainError::invalid_input("validation_error", "Validation error"),
            rid,
        ));
    };

    let ch_store = state
        .images
        .for_channel(&ch.id)
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let room_id = ch.room_id.clone();
    let stored = tokio::task::spawn_blocking(move || ch_store.save(&room_id, &bytes))
        .await
        .map_err(|err| {
            AppError::new(
                DomainError::internal("internal_error", format!("image save task failed: {err}")),
                rid.clone(),
            )
        })?
        .map_err(|e| AppError::new(e, rid))?;
    let url = format!("/api/channel/{}/image/{}", ch.id, stored.id);
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": stored.id,
            "imageId": stored.id,
            "url": url,
            "markdown": format!("![image]({url})"),
            "mediaType": stored.media_type,
            "size": stored.size_bytes,
        })),
    )
        .into_response())
}

async fn read_image(
    State(state): State<AppState>,
    Path((channel_id, image_id)): Path<(String, String)>,
    ext: Option<Extension<RequestId>>,
    request: Request,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let ch = state
        .storage
        .get_channel(&channel_id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    validate_caller_session(&state, request.headers(), &ch.room_id, &ch.id)
        .await
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let ch_store = state
        .images
        .for_channel(&ch.id)
        .map_err(|e| AppError::new(e, rid.clone()))?;
    let room_id = ch.room_id.clone();
    let img_id = image_id.clone();
    let stored = tokio::task::spawn_blocking(move || ch_store.read(&room_id, &img_id))
        .await
        .map_err(|err| {
            AppError::new(
                DomainError::internal("internal_error", format!("image read task failed: {err}")),
                rid.clone(),
            )
        })?
        .map_err(|e| AppError::new(e, rid.clone()))?;
    Ok(serve_static_binary_file(
        PathBuf::from(stored.path),
        stored.media_type,
        "private, max-age=31536000, immutable",
        None,
        "image_not_found",
        "Image not found",
        rid,
        request,
    )
    .await)
}

// -------------------- Host Directory Browser --------------------

const DIR_DEFAULT_LIMIT: usize = 200;
const DIR_MAX_LIMIT: usize = 500;
const DIR_MAX_PATH_LEN: usize = 1000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DirectoryRootDto {
    name: String,
    path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DirectoryEntryDto {
    name: String,
    path: String,
    hidden: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DirectoryListingDto {
    current_path: String,
    raw_current_path: String,
    parent_path: Option<String>,
    home_path: String,
    roots: Vec<DirectoryRootDto>,
    entries: Vec<DirectoryEntryDto>,
    truncated: bool,
    fallback_from: Option<String>,
}

fn resolve_host_home_dir() -> PathBuf {
    #[cfg(windows)]
    let raw = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    #[cfg(not(windows))]
    let raw = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));

    let fallback = raw.map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"));
    match normalize_workspace_path(&fallback.to_string_lossy()) {
        Ok(norm) => PathBuf::from(norm),
        Err(_) => fallback,
    }
}

fn normalize_host_path(path: &FsPath) -> String {
    let text = path.to_string_lossy();
    normalize_workspace_path(&text).unwrap_or_else(|_| text.replace('\\', "/"))
}

fn format_raw_host_path(normalized: &str) -> String {
    #[cfg(windows)]
    {
        normalized.replace('/', "\\")
    }
    #[cfg(not(windows))]
    {
        normalized.to_string()
    }
}

fn is_invalid_path_io_error(err: &std::io::Error) -> bool {
    if let Some(code) = err.raw_os_error() {
        #[cfg(unix)]
        if code == 22 || code == 63 || code == 36 {
            // EINVAL (22), ENAMETOOLONG (63 macOS / 36 Linux)
            return true;
        }
        #[cfg(windows)]
        if code == 123 || code == 161 {
            return true;
        }
    }
    false
}

fn fallback_to_existing_parent(
    candidate: &FsPath,
    home_dir: &FsPath,
) -> Result<PathBuf, DomainError> {
    for parent in candidate.ancestors().skip(1) {
        match std::fs::metadata(parent) {
            Ok(meta) => {
                if meta.is_dir() {
                    return Ok(parent.to_path_buf());
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {
                return Err(DomainError::forbidden(
                    "directory_permission_denied",
                    "Directory permission denied",
                ));
            }
            Err(_) => continue,
        }
    }
    Ok(home_dir.to_path_buf())
}

fn resolve_directory_target(
    path: Option<&str>,
    home_dir: &FsPath,
) -> Result<(PathBuf, Option<String>), DomainError> {
    let Some(raw_input) = path else {
        return Ok((home_dir.to_path_buf(), None));
    };
    if raw_input.contains('\0') {
        return Err(DomainError::invalid_input(
            "validation_error",
            "Validation error",
        ));
    }

    let mut raw = raw_input.trim().to_string();
    if raw.len() >= 2
        && ((raw.starts_with('"') && raw.ends_with('"'))
            || (raw.starts_with('\'') && raw.ends_with('\'')))
    {
        raw = raw[1..raw.len() - 1].trim().to_string();
    }
    if raw.is_empty() || raw == "~" {
        return Ok((home_dir.to_path_buf(), None));
    }
    if let Some(rest) = raw.strip_prefix("~/").or_else(|| raw.strip_prefix("~\\")) {
        raw = home_dir.join(rest).to_string_lossy().into_owned();
    }
    if raw.starts_with("\\\\") || raw.starts_with("//") {
        return Err(DomainError::invalid_input(
            "directory_path_unsupported",
            "Windows UNC paths are not supported",
        ));
    }

    let normalized_input = match normalize_workspace_path(&raw) {
        Ok(norm) => norm,
        Err(_) => return Ok((home_dir.to_path_buf(), Some(raw))),
    };
    let fallback_display = format_raw_host_path(&normalized_input);
    let candidate = PathBuf::from(&normalized_input);
    if !candidate.is_absolute() {
        return Ok((home_dir.to_path_buf(), Some(fallback_display)));
    }

    match std::fs::metadata(&candidate) {
        Ok(meta) => {
            if !meta.is_dir() {
                let fb = fallback_to_existing_parent(&candidate, home_dir)?;
                return Ok((fb, Some(fallback_display)));
            }
            Ok((candidate, None))
        }
        Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => Err(
            DomainError::forbidden("directory_permission_denied", "Directory permission denied"),
        ),
        Err(err)
            if matches!(
                err.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) || is_invalid_path_io_error(&err) =>
        {
            let fb = fallback_to_existing_parent(&candidate, home_dir)?;
            Ok((fb, Some(fallback_display)))
        }
        Err(_) => Err(DomainError::invalid_input(
            "directory_unreadable",
            "Directory cannot be read",
        )),
    }
}

fn is_hidden_dir_entry(name: &str, _entry: &std::fs::DirEntry) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
        const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
        name.starts_with('.')
            || _entry
                .metadata()
                .map(|meta| {
                    (meta.file_attributes() & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM)) != 0
                })
                .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        name.starts_with('.')
    }
}

fn list_host_roots() -> Vec<DirectoryRootDto> {
    #[cfg(windows)]
    {
        let mut roots = Vec::new();
        for letter in b'A'..=b'Z' {
            let drive_path = format!("{}:/", letter as char);
            if FsPath::new(&drive_path).exists() {
                roots.push(DirectoryRootDto {
                    name: format!("{}:", letter as char),
                    path: drive_path,
                });
            }
        }
        roots
    }
    #[cfg(not(windows))]
    {
        vec![DirectoryRootDto {
            name: "/".to_string(),
            path: "/".to_string(),
        }]
    }
}

fn browse_directories_sync(
    path: Option<String>,
    include_hidden: bool,
    limit: usize,
) -> Result<DirectoryListingDto, DomainError> {
    if !(1..=DIR_MAX_LIMIT).contains(&limit) {
        return Err(DomainError::invalid_input(
            "validation_error",
            "Validation error",
        ));
    }
    if let Some(ref p) = path {
        if p.chars().count() > DIR_MAX_PATH_LEN || p.contains('\0') {
            return Err(DomainError::invalid_input(
                "validation_error",
                "Validation error",
            ));
        }
    }

    let home_dir = resolve_host_home_dir();
    let (target, fallback_from) = resolve_directory_target(path.as_deref(), &home_dir)?;
    let current_path = normalize_host_path(&target);
    let read_dir = std::fs::read_dir(&target).map_err(|err| {
        if err.kind() == std::io::ErrorKind::PermissionDenied {
            DomainError::forbidden("directory_permission_denied", "Directory permission denied")
        } else {
            DomainError::invalid_input("directory_unreadable", "Directory cannot be read")
        }
    })?;

    let mut entries = Vec::new();
    for item in read_dir {
        let Ok(entry) = item else {
            continue;
        };
        // Follow symlinks to match Python os.DirEntry.is_dir(follow_symlinks=True).
        let is_dir = std::fs::metadata(entry.path())
            .map(|m| m.is_dir())
            .unwrap_or(false);
        if !is_dir {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let hidden = is_hidden_dir_entry(&name, &entry);
        if !include_hidden && hidden {
            continue;
        }
        let entry_path = if current_path.ends_with('/') {
            format!("{current_path}{name}")
        } else {
            format!("{current_path}/{name}")
        };
        entries.push(DirectoryEntryDto {
            name,
            path: entry_path,
            hidden,
        });
    }

    entries.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.name.cmp(&b.name))
    });
    let truncated = entries.len() > limit;
    entries.truncate(limit);

    let parent_path = target
        .parent()
        .filter(|p| *p != target.as_path())
        .map(normalize_host_path);

    Ok(DirectoryListingDto {
        raw_current_path: format_raw_host_path(&current_path),
        current_path,
        parent_path,
        home_path: normalize_host_path(&home_dir),
        roots: list_host_roots(),
        entries,
        truncated,
        fallback_from,
    })
}

fn parse_bool_query(raw: &str) -> Result<bool, DomainError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" | "t" | "y" => Ok(true),
        "false" | "0" | "no" | "off" | "f" | "n" => Ok(false),
        _ => Err(DomainError::invalid_input(
            "validation_error",
            "Validation error",
        )),
    }
}

async fn list_directories(
    QueryParams(raw): QueryParams<HashMap<String, String>>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let path = raw.get("path").cloned();
    let include_hidden = match raw.get("include_hidden") {
        Some(v) => parse_bool_query(v).map_err(|e| AppError::new(e, rid.clone()))?,
        None => false,
    };
    let limit = match raw.get("limit") {
        Some(v) => v.trim().parse::<usize>().map_err(|_| {
            AppError::new(
                DomainError::invalid_input("validation_error", "Validation error"),
                rid.clone(),
            )
        })?,
        None => DIR_DEFAULT_LIMIT,
    };
    let listing =
        tokio::task::spawn_blocking(move || browse_directories_sync(path, include_hidden, limit))
            .await
            .map_err(|err| {
                AppError::new(
                    DomainError::internal("internal_error", format!("browse task failed: {err}")),
                    rid.clone(),
                )
            })?
            .map_err(|e| AppError::new(e, rid))?;
    Ok(Json(listing).into_response())
}

// -------------------- Workspace Files --------------------

const WS_MAX_ROOT_ID_LEN: usize = 128;
const WS_MAX_PATH_LEN: usize = 2000;
const WS_MAX_QUERY_LEN: usize = 500;
const WS_MAX_GIT_BRANCHES_QUERY_LEN: usize = MAX_GIT_LOG_BRANCHES * (MAX_GIT_BRANCH_LEN + 1) + 64;

fn ws_validation_err(rid: &str) -> AppError {
    AppError::new(
        DomainError::invalid_input("validation_error", "Validation error"),
        rid.to_string(),
    )
}

fn parse_ws_str_param(
    raw: &HashMap<String, String>,
    key: &str,
    default: &str,
    max_len: usize,
    rid: &str,
) -> Result<String, AppError> {
    let value = raw.get(key).cloned().unwrap_or_else(|| default.to_string());
    if value.chars().count() > max_len || value.contains('\0') {
        return Err(ws_validation_err(rid));
    }
    Ok(value)
}

fn parse_ws_opt_str_param(
    raw: &HashMap<String, String>,
    key: &str,
    max_len: usize,
    rid: &str,
) -> Result<Option<String>, AppError> {
    let Some(value) = raw.get(key).cloned() else {
        return Ok(None);
    };
    if value.chars().count() > max_len || value.contains('\0') {
        return Err(ws_validation_err(rid));
    }
    Ok(Some(value))
}

fn parse_ws_usize_param(
    raw: &HashMap<String, String>,
    key: &str,
    default: usize,
    min: usize,
    max: usize,
    rid: &str,
) -> Result<usize, AppError> {
    let Some(text) = raw.get(key) else {
        return Ok(default);
    };
    let parsed = text
        .trim()
        .parse::<usize>()
        .map_err(|_| ws_validation_err(rid))?;
    if !(min..=max).contains(&parsed) {
        return Err(ws_validation_err(rid));
    }
    Ok(parsed)
}

fn parse_ws_limit_param(
    raw: &HashMap<String, String>,
    default: usize,
    max: usize,
    rid: &str,
) -> Result<usize, AppError> {
    parse_ws_usize_param(raw, "limit", default, 1, max, rid)
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceGitFetchBody {
    #[serde(default)]
    root_id: Option<String>,
    #[serde(default)]
    remote: Option<String>,
    #[serde(default = "default_true")]
    prune: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceGitPullBody {
    #[serde(default)]
    root_id: Option<String>,
    #[serde(default)]
    mode: WorkspaceGitPullMode,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceGitPushBody {
    #[serde(default)]
    root_id: Option<String>,
    #[serde(default)]
    remote: Option<String>,
    #[serde(default)]
    set_upstream: bool,
    #[serde(default)]
    force_with_lease: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceGitPathsBody {
    #[serde(default)]
    root_id: Option<String>,
    #[serde(default)]
    paths: Option<Vec<String>>,
    #[serde(default)]
    all: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceGitDiscardBody {
    #[serde(default)]
    root_id: Option<String>,
    paths: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceGitCommitBody {
    #[serde(default)]
    root_id: Option<String>,
    message: String,
    #[serde(default)]
    amend: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceGitRefBody {
    #[serde(default)]
    root_id: Option<String>,
    #[serde(rename = "ref")]
    target_ref: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceGitCheckoutBody {
    #[serde(default)]
    root_id: Option<String>,
    #[serde(rename = "ref")]
    target_ref: String,
    #[serde(default)]
    detach: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceGitCreateBranchBody {
    #[serde(default)]
    root_id: Option<String>,
    name: String,
    #[serde(default)]
    start_point: Option<String>,
    #[serde(default)]
    checkout: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceGitDeleteBranchBody {
    #[serde(default)]
    root_id: Option<String>,
    name: String,
    #[serde(default)]
    force: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceGitCherryPickBody {
    #[serde(default)]
    root_id: Option<String>,
    sha: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceGitRootOnlyBody {
    #[serde(default)]
    root_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceGitStashPushBody {
    #[serde(default)]
    root_id: Option<String>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    include_untracked: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceGitStashIndexBody {
    #[serde(default)]
    root_id: Option<String>,
    index: usize,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceGitStashBranchBody {
    #[serde(default)]
    root_id: Option<String>,
    index: usize,
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceGitCreateTagBody {
    #[serde(default)]
    root_id: Option<String>,
    name: String,
    #[serde(default)]
    target_sha: Option<String>,
    #[serde(default)]
    annotated: bool,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    push: bool,
    #[serde(default)]
    remote: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceGitDeleteTagBody {
    #[serde(default)]
    root_id: Option<String>,
    name: String,
    #[serde(default)]
    delete_remote: bool,
    #[serde(default)]
    remote: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceGitPushTagBody {
    #[serde(default)]
    root_id: Option<String>,
    name: String,
    #[serde(default)]
    remote: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceGitRenameBranchBody {
    #[serde(default)]
    root_id: Option<String>,
    old_name: String,
    new_name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceGitPushBranchBody {
    #[serde(default)]
    root_id: Option<String>,
    name: String,
    #[serde(default)]
    remote: Option<String>,
    #[serde(default)]
    set_upstream: bool,
    #[serde(default)]
    force_with_lease: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceGitDeleteRemoteBranchBody {
    #[serde(default)]
    root_id: Option<String>,
    remote: String,
    branch: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct WorkspaceGitResetBody {
    #[serde(default)]
    root_id: Option<String>,
    sha: String,
    mode: WorkspaceGitResetMode,
}

fn parse_ws_stash_index_segment(raw: &str, rid: &str) -> Result<usize, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ws_validation_err(rid));
    }
    let parsed = trimmed
        .parse::<usize>()
        .map_err(|_| ws_validation_err(rid))?;
    if parsed > MAX_GIT_STASH_INDEX {
        return Err(ws_validation_err(rid));
    }
    Ok(parsed)
}

fn validate_ws_body_root_id(root_id: Option<String>, rid: &str) -> Result<String, AppError> {
    let Some(raw) = root_id else {
        return Ok("main".to_string());
    };
    if raw.chars().count() > WS_MAX_ROOT_ID_LEN || raw.contains('\0') {
        return Err(ws_validation_err(rid));
    }
    if raw.trim().is_empty() {
        return Ok("main".to_string());
    }
    Ok(raw)
}

fn validate_ws_body_opt_str(
    value: Option<String>,
    max_len: usize,
    rid: &str,
) -> Result<Option<String>, AppError> {
    let Some(raw) = value else {
        return Ok(None);
    };
    if raw.chars().count() > max_len || raw.contains('\0') {
        return Err(ws_validation_err(rid));
    }
    Ok(Some(raw))
}

async fn load_roots_with_channels(
    state: &AppState,
    room_id: &str,
    rid: &str,
) -> Result<(String, Vec<Channel>, Vec<WorkspaceRoot>), AppError> {
    let room = state
        .storage
        .get_room(room_id)
        .await
        .map_err(|e| AppError::new(e, rid))?;
    let channels = state
        .storage
        .list_channels(&room.id, Some("active"))
        .await
        .map_err(|e| AppError::new(e, rid))?;
    let ch_refs: Vec<WorkspaceChannelRef> = channels
        .iter()
        .map(|c| WorkspaceChannelRef {
            id: c.id.clone(),
            name: c.name.clone(),
            status: c.status.as_str().to_string(),
            working_path: if c.working_path.is_empty() {
                room.workspace_path.clone()
            } else {
                c.working_path.clone()
            },
            branch: c.branch.clone(),
        })
        .collect();
    let workspace = state.workspace.clone();
    let workspace_path = room.workspace_path.clone();
    let roots = tokio::task::spawn_blocking(move || {
        let discovered = workspace.discover_git_worktrees(&workspace_path);
        build_workspace_roots(&workspace_path, &ch_refs, &discovered)
    })
    .await
    .map_err(|err| {
        AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace roots task failed: {err}"),
            ),
            rid,
        )
    })?;
    Ok((room.workspace_path, channels, roots))
}

async fn load_roots(
    state: &AppState,
    room_id: &str,
    rid: &str,
) -> Result<Vec<WorkspaceRoot>, AppError> {
    let (_workspace_path, _channels, roots) = load_roots_with_channels(state, room_id, rid).await?;
    Ok(roots)
}

async fn collect_busy_agents_by_identity(
    state: &AppState,
    room_id: &str,
    workspace_path: &str,
    channels: &[Channel],
) -> HashMap<String, Vec<WorkspaceBusyAgent>> {
    let mut map: HashMap<String, Vec<WorkspaceBusyAgent>> = HashMap::new();
    for ch in channels {
        let ch_path = if ch.working_path.is_empty() {
            workspace_path
        } else {
            &ch.working_path
        };
        let identity = normalize_workspace_identity(ch_path);
        let Ok(members) = state.storage.list_members(room_id, &ch.id, false).await else {
            continue;
        };
        for member in members {
            if member.deleted_at.is_none()
                && member.kind == MemberKind::Agent
                && member.presence == Presence::Busy
            {
                map.entry(identity.clone())
                    .or_default()
                    .push(WorkspaceBusyAgent {
                        member_id: member.id,
                        name: member.name,
                        channel_id: ch.id.clone(),
                        channel_name: ch.name.clone(),
                    });
            }
        }
    }
    for agents in map.values_mut() {
        agents.sort_by(|a, b| {
            a.channel_name
                .cmp(&b.channel_name)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.member_id.cmp(&b.member_id))
        });
    }
    map
}

async fn workspace_roots(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
) -> AppResult {
    let rid = get_req_id(ext.as_ref());
    let roots = load_roots(&state, &room_id, &rid).await?;
    let workspace = state.workspace.clone();
    let room_id_owned = room_id.clone();
    let resp = tokio::task::spawn_blocking(move || workspace.list_roots(&room_id_owned, &roots))
        .await
        .map_err(|err| {
            AppError::new(
                DomainError::internal(
                    "internal_error",
                    format!("workspace roots probe failed: {err}"),
                ),
                rid,
            )
        })?;
    Ok(Json(resp).into_response())
}

async fn workspace_tree(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    QueryParams(raw): QueryParams<HashMap<String, String>>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match parse_ws_str_param(&raw, "root_id", "main", WS_MAX_ROOT_ID_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let path = match parse_ws_str_param(&raw, "path", "", WS_MAX_PATH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let include_hidden = match raw.get("include_hidden") {
        Some(v) => match parse_bool_query(v) {
            Ok(b) => b,
            Err(e) => return AppError::new(e, rid).into_response(),
        },
        None => true,
    };
    let limit = match parse_ws_limit_param(&raw, DEFAULT_TREE_LIMIT, MAX_TREE_LIMIT, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };

    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || {
        workspace.tree(&roots, &root_id, &path, include_hidden, Some(limit))
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace tree task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_search(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    QueryParams(raw): QueryParams<HashMap<String, String>>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let q = match parse_ws_str_param(&raw, "q", "", WS_MAX_QUERY_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let root_id = match parse_ws_opt_str_param(&raw, "root_id", WS_MAX_ROOT_ID_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let limit = match parse_ws_limit_param(&raw, DEFAULT_SEARCH_LIMIT, MAX_SEARCH_LIMIT, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };

    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || {
        workspace.search(&roots, &q, root_id.as_deref(), Some(limit))
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace search task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_file(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    QueryParams(raw): QueryParams<HashMap<String, String>>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match parse_ws_str_param(&raw, "root_id", "main", WS_MAX_ROOT_ID_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let path = match parse_ws_str_param(&raw, "path", "", WS_MAX_PATH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };

    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.read_file(&roots, &root_id, &path)).await {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace file task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_raw(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    QueryParams(raw): QueryParams<HashMap<String, String>>,
    ext: Option<Extension<RequestId>>,
    request: Request,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match parse_ws_str_param(&raw, "root_id", "main", WS_MAX_ROOT_ID_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let path = match parse_ws_str_param(&raw, "path", "", WS_MAX_PATH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };

    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.read_raw_image(&roots, &root_id, &path))
        .await
    {
        Ok(Ok(img)) => {
            let csp = (img.media_type == "image/svg+xml").then_some("sandbox");
            serve_static_binary_file(
                img.path,
                img.media_type,
                "private, no-cache",
                csp,
                "workspace_file_not_found",
                "File not found",
                rid,
                request,
            )
            .await
        }
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace raw task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_changes(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    QueryParams(raw): QueryParams<HashMap<String, String>>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match parse_ws_opt_str_param(&raw, "root_id", WS_MAX_ROOT_ID_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };

    let (workspace_path, channels, roots) =
        match load_roots_with_channels(&state, &room_id, &rid).await {
            Ok(res) => res,
            Err(e) => return e.into_response(),
        };
    let busy_by_id =
        collect_busy_agents_by_identity(&state, &room_id, &workspace_path, &channels).await;
    let path_by_root_id: HashMap<String, String> = roots
        .iter()
        .map(|r| (r.root_id.clone(), normalize_workspace_identity(&r.path)))
        .collect();
    let workspace = state.workspace.clone();
    let room_id_owned = room_id.clone();
    match tokio::task::spawn_blocking(move || {
        workspace.git_changes(&room_id_owned, &roots, root_id.as_deref())
    })
    .await
    {
        Ok(Ok(mut resp)) => {
            for item in &mut resp.roots {
                if let Some(identity) = path_by_root_id.get(&item.root_id) {
                    if let Some(agents) = busy_by_id.get(identity) {
                        item.busy_agents = agents.clone();
                    }
                }
            }
            Json(resp).into_response()
        }
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git changes task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_diff(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    QueryParams(raw): QueryParams<HashMap<String, String>>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match parse_ws_str_param(&raw, "root_id", "main", WS_MAX_ROOT_ID_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let path = match parse_ws_str_param(&raw, "path", "", WS_MAX_PATH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };

    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.git_diff(&roots, &root_id, &path)).await {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git diff task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_refs(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    QueryParams(raw): QueryParams<HashMap<String, String>>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match parse_ws_str_param(&raw, "root_id", "main", WS_MAX_ROOT_ID_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };

    let (workspace_path, channels, roots) =
        match load_roots_with_channels(&state, &room_id, &rid).await {
            Ok(res) => res,
            Err(e) => return e.into_response(),
        };
    let busy_by_id =
        collect_busy_agents_by_identity(&state, &room_id, &workspace_path, &channels).await;
    let target_identity = roots
        .iter()
        .find(|r| r.root_id == root_id.trim())
        .map(|r| normalize_workspace_identity(&r.path));
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.git_refs(&roots, &root_id)).await {
        Ok(Ok(mut resp)) => {
            if let Some(identity) = target_identity {
                if let Some(agents) = busy_by_id.get(&identity) {
                    resp.busy_agents = agents.clone();
                }
            }
            Json(resp).into_response()
        }
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git refs task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_log(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    QueryParams(raw): QueryParams<HashMap<String, String>>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match parse_ws_str_param(&raw, "root_id", "main", WS_MAX_ROOT_ID_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let branch = match parse_ws_opt_str_param(&raw, "branch", MAX_GIT_BRANCH_LEN, &rid) {
        Ok(v) => v.filter(|s| !s.is_empty()),
        Err(e) => return e.into_response(),
    };
    let branches_raw =
        match parse_ws_opt_str_param(&raw, "branches", WS_MAX_GIT_BRANCHES_QUERY_LEN, &rid) {
            Ok(v) => v,
            Err(e) => return e.into_response(),
        };
    let mut branches = Vec::new();
    if let Some(b) = branch {
        branches.push(b);
    }
    if let Some(raw_list) = branches_raw {
        for part in raw_list.split(',') {
            if !part.is_empty() {
                branches.push(part.to_string());
            }
        }
    }
    let include_remotes = match raw.get("include_remotes") {
        Some(v) => match parse_bool_query(v) {
            Ok(b) => b,
            Err(e) => return AppError::new(e, rid).into_response(),
        },
        None => true,
    };
    let q = match parse_ws_opt_str_param(&raw, "q", MAX_GIT_SEARCH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let author = match parse_ws_opt_str_param(&raw, "author", MAX_GIT_AUTHOR_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let path = match parse_ws_opt_str_param(&raw, "path", WS_MAX_PATH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let order = match raw.get("order") {
        Some(v) => match WorkspaceGitLogOrder::parse(v) {
            Some(parsed) => parsed,
            None => return ws_validation_err(&rid).into_response(),
        },
        None => WorkspaceGitLogOrder::Topo,
    };
    let first_parent = match raw.get("first_parent") {
        Some(v) => match parse_bool_query(v) {
            Ok(b) => b,
            Err(e) => return AppError::new(e, rid).into_response(),
        },
        None => false,
    };
    let limit = match parse_ws_limit_param(&raw, DEFAULT_GIT_LOG_LIMIT, MAX_GIT_LOG_LIMIT, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let skip = match parse_ws_usize_param(&raw, "skip", 0, 0, MAX_GIT_LOG_SKIP, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };

    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || {
        let options = WorkspaceGitLogOptions {
            branches: &branches,
            include_remotes,
            query: q.as_deref(),
            author: author.as_deref(),
            path: path.as_deref(),
            order,
            first_parent,
            limit,
            skip,
        };
        workspace.git_log(&roots, &root_id, &options)
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git log task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_commit_detail(
    State(state): State<AppState>,
    Path((room_id, sha)): Path<(String, String)>,
    QueryParams(raw): QueryParams<HashMap<String, String>>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match parse_ws_str_param(&raw, "root_id", "main", WS_MAX_ROOT_ID_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let parent_index = match parse_ws_usize_param(&raw, "parent_index", 0, 0, usize::MAX, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };

    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || {
        workspace.git_commit_detail(&roots, &root_id, &sha, parent_index)
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git commit detail task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_commit_diff(
    State(state): State<AppState>,
    Path((room_id, sha)): Path<(String, String)>,
    QueryParams(raw): QueryParams<HashMap<String, String>>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match parse_ws_str_param(&raw, "root_id", "main", WS_MAX_ROOT_ID_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    if !raw.contains_key("path") {
        return ws_validation_err(&rid).into_response();
    }
    let path = match parse_ws_str_param(&raw, "path", "", WS_MAX_PATH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let old_path = match parse_ws_opt_str_param(&raw, "old_path", WS_MAX_PATH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let parent_index = match parse_ws_usize_param(&raw, "parent_index", 0, 0, usize::MAX, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };

    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || {
        workspace.git_commit_diff(
            &roots,
            &root_id,
            &sha,
            &path,
            old_path.as_deref(),
            parent_index,
        )
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git commit diff task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_commit_file(
    State(state): State<AppState>,
    Path((room_id, sha)): Path<(String, String)>,
    QueryParams(raw): QueryParams<HashMap<String, String>>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match parse_ws_str_param(&raw, "root_id", "main", WS_MAX_ROOT_ID_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    if !raw.contains_key("path") {
        return ws_validation_err(&rid).into_response();
    }
    let path = match parse_ws_str_param(&raw, "path", "", WS_MAX_PATH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };

    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || {
        workspace.git_commit_file(&roots, &root_id, &sha, &path)
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git commit file task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_compare(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    QueryParams(raw): QueryParams<HashMap<String, String>>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match parse_ws_str_param(&raw, "root_id", "main", WS_MAX_ROOT_ID_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    if !raw.contains_key("base") || !raw.contains_key("head") {
        return ws_validation_err(&rid).into_response();
    }
    let base = match parse_ws_str_param(&raw, "base", "", MAX_GIT_BRANCH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let head = match parse_ws_str_param(&raw, "head", "", MAX_GIT_BRANCH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };

    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.git_compare(&roots, &root_id, &base, &head))
        .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git compare task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_compare_diff(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    QueryParams(raw): QueryParams<HashMap<String, String>>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match parse_ws_str_param(&raw, "root_id", "main", WS_MAX_ROOT_ID_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    if !raw.contains_key("base") || !raw.contains_key("head") || !raw.contains_key("path") {
        return ws_validation_err(&rid).into_response();
    }
    let base = match parse_ws_str_param(&raw, "base", "", MAX_GIT_BRANCH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let head = match parse_ws_str_param(&raw, "head", "", MAX_GIT_BRANCH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let path = match parse_ws_str_param(&raw, "path", "", WS_MAX_PATH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let old_path = match parse_ws_opt_str_param(&raw, "old_path", WS_MAX_PATH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };

    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || {
        workspace.git_compare_diff(&roots, &root_id, &base, &head, &path, old_path.as_deref())
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git compare diff task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_fetch(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitFetchBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let remote = match validate_ws_body_opt_str(body.remote, MAX_GIT_BRANCH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let prune = body.prune;
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || {
        workspace.git_fetch(&roots, &root_id, remote.as_deref(), prune)
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git fetch task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_pull(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitPullBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let mode = body.mode;
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.git_pull(&roots, &root_id, mode)).await {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git pull task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_push(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitPushBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let remote = match validate_ws_body_opt_str(body.remote, MAX_GIT_BRANCH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let set_upstream = body.set_upstream;
    let force_with_lease = body.force_with_lease;
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || {
        workspace.git_push(
            &roots,
            &root_id,
            remote.as_deref(),
            set_upstream,
            force_with_lease,
        )
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git push task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_stage(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitPathsBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let paths = body.paths.unwrap_or_default();
    let all = body.all;
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.git_stage(&roots, &root_id, &paths, all))
        .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git stage task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_unstage(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitPathsBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let paths = body.paths.unwrap_or_default();
    let all = body.all;
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.git_unstage(&roots, &root_id, &paths, all))
        .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git unstage task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_discard(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitDiscardBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let paths = body.paths;
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.git_discard(&roots, &root_id, &paths)).await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git discard task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_commit(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitCommitBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let message = body.message;
    let amend = body.amend;
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || {
        workspace.git_commit(&roots, &root_id, &message, amend)
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git commit task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_checkout(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitCheckoutBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let target_ref = body.target_ref;
    if target_ref.chars().count() > MAX_GIT_BRANCH_LEN || target_ref.contains('\0') {
        return ws_validation_err(&rid).into_response();
    }
    let detach = body.detach;
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || {
        workspace.git_checkout(&roots, &root_id, &target_ref, detach)
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git checkout task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_create_branch(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitCreateBranchBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let name = body.name;
    if name.chars().count() > MAX_GIT_BRANCH_LEN || name.contains('\0') {
        return ws_validation_err(&rid).into_response();
    }
    let start_point = match validate_ws_body_opt_str(body.start_point, MAX_GIT_BRANCH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let checkout = body.checkout;
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || {
        workspace.git_create_branch(&roots, &root_id, &name, start_point.as_deref(), checkout)
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git branch create task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_delete_branch(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitDeleteBranchBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let name = body.name;
    if name.chars().count() > MAX_GIT_BRANCH_LEN || name.contains('\0') {
        return ws_validation_err(&rid).into_response();
    }
    let force = body.force;
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || {
        workspace.git_delete_branch(&roots, &root_id, &name, force)
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git branch delete task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_merge(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitRefBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let target_ref = body.target_ref;
    if target_ref.chars().count() > MAX_GIT_BRANCH_LEN || target_ref.contains('\0') {
        return ws_validation_err(&rid).into_response();
    }
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.git_merge(&roots, &root_id, &target_ref))
        .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git merge task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_cherry_pick(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitCherryPickBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let sha = body.sha;
    if sha.chars().count() > MAX_GIT_BRANCH_LEN || sha.contains('\0') {
        return ws_validation_err(&rid).into_response();
    }
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.git_cherry_pick(&roots, &root_id, &sha))
        .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git cherry-pick task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_abort(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitRootOnlyBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.git_abort(&roots, &root_id)).await {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git abort task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_remotes(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    QueryParams(raw): QueryParams<HashMap<String, String>>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match parse_ws_str_param(&raw, "root_id", "main", WS_MAX_ROOT_ID_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.git_remotes(&roots, &root_id)).await {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git remotes task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_stashes(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    QueryParams(raw): QueryParams<HashMap<String, String>>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match parse_ws_str_param(&raw, "root_id", "main", WS_MAX_ROOT_ID_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.git_stashes(&roots, &root_id)).await {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git stashes task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_stash_detail(
    State(state): State<AppState>,
    Path((room_id, raw_index)): Path<(String, String)>,
    QueryParams(raw): QueryParams<HashMap<String, String>>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let index = match parse_ws_stash_index_segment(&raw_index, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let root_id = match parse_ws_str_param(&raw, "root_id", "main", WS_MAX_ROOT_ID_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.git_stash_detail(&roots, &root_id, index))
        .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git stash detail task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_stash_diff(
    State(state): State<AppState>,
    Path((room_id, raw_index)): Path<(String, String)>,
    QueryParams(raw): QueryParams<HashMap<String, String>>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let index = match parse_ws_stash_index_segment(&raw_index, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let root_id = match parse_ws_str_param(&raw, "root_id", "main", WS_MAX_ROOT_ID_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    if !raw.contains_key("path") {
        return ws_validation_err(&rid).into_response();
    }
    let path = match parse_ws_str_param(&raw, "path", "", WS_MAX_PATH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let old_path = match parse_ws_opt_str_param(&raw, "old_path", WS_MAX_PATH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || {
        workspace.git_stash_diff(&roots, &root_id, index, &path, old_path.as_deref())
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git stash diff task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_tag_detail(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    QueryParams(raw): QueryParams<HashMap<String, String>>,
    ext: Option<Extension<RequestId>>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match parse_ws_str_param(&raw, "root_id", "main", WS_MAX_ROOT_ID_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    if !raw.contains_key("name") {
        return ws_validation_err(&rid).into_response();
    }
    let name = match parse_ws_str_param(&raw, "name", "", MAX_GIT_BRANCH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.git_tag_detail(&roots, &root_id, &name))
        .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git tag detail task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_stash_push(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitStashPushBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let message = match validate_ws_body_opt_str(body.message, MAX_GIT_STASH_MESSAGE_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let include_untracked = body.include_untracked;
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || {
        workspace.git_stash_push(&roots, &root_id, message.as_deref(), include_untracked)
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git stash push task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_stash_apply(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitStashIndexBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    if body.index > MAX_GIT_STASH_INDEX {
        return ws_validation_err(&rid).into_response();
    }
    let index = body.index;
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.git_stash_apply(&roots, &root_id, index))
        .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git stash apply task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_stash_pop(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitStashIndexBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    if body.index > MAX_GIT_STASH_INDEX {
        return ws_validation_err(&rid).into_response();
    }
    let index = body.index;
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.git_stash_pop(&roots, &root_id, index))
        .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git stash pop task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_stash_drop(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitStashIndexBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    if body.index > MAX_GIT_STASH_INDEX {
        return ws_validation_err(&rid).into_response();
    }
    let index = body.index;
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.git_stash_drop(&roots, &root_id, index))
        .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git stash drop task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_stash_branch(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitStashBranchBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    if body.index > MAX_GIT_STASH_INDEX {
        return ws_validation_err(&rid).into_response();
    }
    let name = body.name;
    if name.chars().count() > MAX_GIT_BRANCH_LEN || name.contains('\0') {
        return ws_validation_err(&rid).into_response();
    }
    let index = body.index;
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || {
        workspace.git_stash_branch(&roots, &root_id, index, &name)
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git stash branch task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_create_tag(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitCreateTagBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let name = body.name;
    if name.chars().count() > MAX_GIT_BRANCH_LEN || name.contains('\0') {
        return ws_validation_err(&rid).into_response();
    }
    let target_sha = match validate_ws_body_opt_str(body.target_sha, MAX_GIT_BRANCH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let message = match validate_ws_body_opt_str(body.message, MAX_GIT_TAG_MESSAGE_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let remote = match validate_ws_body_opt_str(body.remote, MAX_GIT_BRANCH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let annotated = body.annotated;
    let push = body.push;
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || {
        workspace.git_create_tag(
            &roots,
            &root_id,
            &name,
            target_sha.as_deref(),
            annotated,
            message.as_deref(),
            push,
            remote.as_deref(),
        )
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git create tag task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_delete_tag(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitDeleteTagBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let name = body.name;
    if name.chars().count() > MAX_GIT_BRANCH_LEN || name.contains('\0') {
        return ws_validation_err(&rid).into_response();
    }
    let remote = match validate_ws_body_opt_str(body.remote, MAX_GIT_BRANCH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let delete_remote = body.delete_remote;
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || {
        workspace.git_delete_tag(&roots, &root_id, &name, delete_remote, remote.as_deref())
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git delete tag task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_push_tag(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitPushTagBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let name = body.name;
    if name.chars().count() > MAX_GIT_BRANCH_LEN || name.contains('\0') {
        return ws_validation_err(&rid).into_response();
    }
    let remote = match validate_ws_body_opt_str(body.remote, MAX_GIT_BRANCH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || {
        workspace.git_push_tag(&roots, &root_id, &name, remote.as_deref())
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git push tag task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_rename_branch(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitRenameBranchBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let old_name = body.old_name;
    let new_name = body.new_name;
    if old_name.chars().count() > MAX_GIT_BRANCH_LEN
        || old_name.contains('\0')
        || new_name.chars().count() > MAX_GIT_BRANCH_LEN
        || new_name.contains('\0')
    {
        return ws_validation_err(&rid).into_response();
    }
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || {
        workspace.git_rename_branch(&roots, &root_id, &old_name, &new_name)
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git rename branch task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_push_branch(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitPushBranchBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let name = body.name;
    if name.chars().count() > MAX_GIT_BRANCH_LEN || name.contains('\0') {
        return ws_validation_err(&rid).into_response();
    }
    let remote = match validate_ws_body_opt_str(body.remote, MAX_GIT_BRANCH_LEN, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let set_upstream = body.set_upstream;
    let force_with_lease = body.force_with_lease;
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || {
        workspace.git_push_branch(
            &roots,
            &root_id,
            &name,
            remote.as_deref(),
            set_upstream,
            force_with_lease,
        )
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git push branch task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_delete_remote_branch(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitDeleteRemoteBranchBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let remote = body.remote;
    let branch = body.branch;
    if remote.chars().count() > MAX_GIT_BRANCH_LEN
        || remote.contains('\0')
        || branch.chars().count() > MAX_GIT_BRANCH_LEN
        || branch.contains('\0')
    {
        return ws_validation_err(&rid).into_response();
    }
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || {
        workspace.git_delete_remote_branch(&roots, &root_id, &remote, &branch)
    })
    .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git delete remote branch task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_revert(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitCherryPickBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let sha = body.sha;
    if sha.chars().count() > MAX_GIT_BRANCH_LEN || sha.contains('\0') {
        return ws_validation_err(&rid).into_response();
    }
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.git_revert(&roots, &root_id, &sha)).await {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git revert task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_rebase(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitRefBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let target_ref = body.target_ref;
    if target_ref.chars().count() > MAX_GIT_BRANCH_LEN || target_ref.contains('\0') {
        return ws_validation_err(&rid).into_response();
    }
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.git_rebase(&roots, &root_id, &target_ref))
        .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git rebase task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_reset(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitResetBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let sha = body.sha;
    if sha.chars().count() > MAX_GIT_BRANCH_LEN || sha.contains('\0') {
        return ws_validation_err(&rid).into_response();
    }
    let mode = body.mode;
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.git_reset(&roots, &root_id, &sha, mode))
        .await
    {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git reset task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
    }
}

async fn workspace_git_continue(
    State(state): State<AppState>,
    Path(room_id): Path<String>,
    ext: Option<Extension<RequestId>>,
    JsonBody(body): JsonBody<WorkspaceGitRootOnlyBody>,
) -> Response {
    let rid = get_req_id(ext.as_ref());
    let root_id = match validate_ws_body_root_id(body.root_id, &rid) {
        Ok(v) => v,
        Err(e) => return e.into_response(),
    };
    let roots = match load_roots(&state, &room_id, &rid).await {
        Ok(r) => r,
        Err(e) => return e.into_response(),
    };
    let workspace = state.workspace.clone();
    match tokio::task::spawn_blocking(move || workspace.git_continue(&roots, &root_id)).await {
        Ok(Ok(resp)) => Json(resp).into_response(),
        Ok(Err(err)) => workspace_error_response(err, &rid),
        Err(err) => AppError::new(
            DomainError::internal(
                "internal_error",
                format!("workspace git continue task failed: {err}"),
            ),
            rid,
        )
        .into_response(),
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
        .route(
            "/channel/{channel_id}/image",
            post(upload_image).layer(DefaultBodyLimit::max(IMAGE_UPLOAD_BODY_LIMIT_BYTES)),
        )
        .route("/channel/{channel_id}/image/{image_id}", get(read_image))
        .route("/filesystem/directories", get(list_directories))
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
        .route(
            "/room/{room_id}/workspace/git/refs",
            get(workspace_git_refs),
        )
        .route("/room/{room_id}/workspace/git/log", get(workspace_git_log))
        .route(
            "/room/{room_id}/workspace/git/commits/{sha}",
            get(workspace_git_commit_detail),
        )
        .route(
            "/room/{room_id}/workspace/git/commits/{sha}/diff",
            get(workspace_git_commit_diff),
        )
        .route(
            "/room/{room_id}/workspace/git/commits/{sha}/file",
            get(workspace_git_commit_file),
        )
        .route(
            "/room/{room_id}/workspace/git/compare",
            get(workspace_git_compare),
        )
        .route(
            "/room/{room_id}/workspace/git/compare/diff",
            get(workspace_git_compare_diff),
        )
        .route(
            "/room/{room_id}/workspace/git/remotes",
            get(workspace_git_remotes),
        )
        .route(
            "/room/{room_id}/workspace/git/stashes",
            get(workspace_git_stashes),
        )
        .route(
            "/room/{room_id}/workspace/git/stashes/{index}",
            get(workspace_git_stash_detail),
        )
        .route(
            "/room/{room_id}/workspace/git/stashes/{index}/diff",
            get(workspace_git_stash_diff),
        )
        .route(
            "/room/{room_id}/workspace/git/tag",
            get(workspace_git_tag_detail),
        )
        .route(
            "/room/{room_id}/workspace/git/stash/push",
            post(workspace_git_stash_push),
        )
        .route(
            "/room/{room_id}/workspace/git/stash/apply",
            post(workspace_git_stash_apply),
        )
        .route(
            "/room/{room_id}/workspace/git/stash/pop",
            post(workspace_git_stash_pop),
        )
        .route(
            "/room/{room_id}/workspace/git/stash/drop",
            post(workspace_git_stash_drop),
        )
        .route(
            "/room/{room_id}/workspace/git/stash/branch",
            post(workspace_git_stash_branch),
        )
        .route(
            "/room/{room_id}/workspace/git/tags",
            post(workspace_git_create_tag),
        )
        .route(
            "/room/{room_id}/workspace/git/tag/delete",
            post(workspace_git_delete_tag),
        )
        .route(
            "/room/{room_id}/workspace/git/tag/push",
            post(workspace_git_push_tag),
        )
        .route(
            "/room/{room_id}/workspace/git/branch/rename",
            post(workspace_git_rename_branch),
        )
        .route(
            "/room/{room_id}/workspace/git/branch/push",
            post(workspace_git_push_branch),
        )
        .route(
            "/room/{room_id}/workspace/git/remote-branch/delete",
            post(workspace_git_delete_remote_branch),
        )
        .route(
            "/room/{room_id}/workspace/git/revert",
            post(workspace_git_revert),
        )
        .route(
            "/room/{room_id}/workspace/git/rebase",
            post(workspace_git_rebase),
        )
        .route(
            "/room/{room_id}/workspace/git/reset",
            post(workspace_git_reset),
        )
        .route(
            "/room/{room_id}/workspace/git/continue",
            post(workspace_git_continue),
        )
        .route(
            "/room/{room_id}/workspace/git/fetch",
            post(workspace_git_fetch),
        )
        .route(
            "/room/{room_id}/workspace/git/pull",
            post(workspace_git_pull),
        )
        .route(
            "/room/{room_id}/workspace/git/push",
            post(workspace_git_push),
        )
        .route(
            "/room/{room_id}/workspace/git/stage",
            post(workspace_git_stage),
        )
        .route(
            "/room/{room_id}/workspace/git/unstage",
            post(workspace_git_unstage),
        )
        .route(
            "/room/{room_id}/workspace/git/discard",
            post(workspace_git_discard),
        )
        .route(
            "/room/{room_id}/workspace/git/commit",
            post(workspace_git_commit),
        )
        .route(
            "/room/{room_id}/workspace/git/checkout",
            post(workspace_git_checkout),
        )
        .route(
            "/room/{room_id}/workspace/git/branches",
            post(workspace_git_create_branch),
        )
        .route(
            "/room/{room_id}/workspace/git/branch/delete",
            post(workspace_git_delete_branch),
        )
        .route(
            "/room/{room_id}/workspace/git/merge",
            post(workspace_git_merge),
        )
        .route(
            "/room/{room_id}/workspace/git/cherry-pick",
            post(workspace_git_cherry_pick),
        )
        .route(
            "/room/{room_id}/workspace/git/abort",
            post(workspace_git_abort),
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
        assert_eq!(resp["agents"]["codex"]["defaultModel"], "");
        assert_eq!(resp["agents"]["codex"]["modelReasoningEfforts"], json!({}));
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
                default_model: Some("gemini-4-neon".into()),
                model_reasoning_efforts: Some(std::collections::BTreeMap::from([(
                    "gemini-4-neon".into(),
                    "xhigh".into(),
                )])),
                ..Default::default()
            }),
            ..Default::default()
        });
        let resp = preferences_response_with_system(&prefs, "zh-CN");
        assert_eq!(
            resp["agents"]["antigravity"]["defaultModel"],
            "gemini-4-neon"
        );
        assert_eq!(
            resp["agents"]["antigravity"]["modelReasoningEfforts"],
            json!({ "gemini-4-neon": "xhigh" })
        );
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

    #[tokio::test]
    async fn filesystem_directories_browser_supports_sorting_hidden_fallback_and_errors() {
        use axum::body::Body;
        use axum::http::Request;
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use tempfile::tempdir;
        use tower::ServiceExt;

        let dir = tempdir().unwrap();
        let db = dir.path().join("fs.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage,
        )
        .unwrap();
        let app = crate::build_app(state);

        let browse_root = dir.path().join("browse");
        std::fs::create_dir_all(browse_root.join("Beta")).unwrap();
        std::fs::create_dir_all(browse_root.join("alpha")).unwrap();
        std::fs::create_dir_all(browse_root.join(".hidden_dir")).unwrap();
        std::fs::write(browse_root.join("plain.txt"), "hi").unwrap();

        let encoded = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("path", &browse_root.to_string_lossy())
            .finish();
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/filesystem/directories?{encoded}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let body: Value = serde_json::from_slice(
            &axum::body::to_bytes(resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let names: Vec<&str> = body["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, vec!["alpha", "Beta"]);
        assert_eq!(body["truncated"], false);
        assert!(body["fallbackFrom"].is_null());

        // include_hidden=true & limit=2 -> includes .hidden_dir and truncates
        let resp_hidden = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/filesystem/directories?{encoded}&include_hidden=true&limit=2"
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp_hidden.status(), StatusCode::OK);
        let hidden_body: Value = serde_json::from_slice(
            &axum::body::to_bytes(resp_hidden.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(hidden_body["truncated"], true);
        assert_eq!(hidden_body["entries"].as_array().unwrap().len(), 2);
        assert_eq!(hidden_body["entries"][0]["name"], ".hidden_dir");
        assert_eq!(hidden_body["entries"][0]["hidden"], true);

        // Missing child path falls back to nearest existing parent with fallbackFrom set
        let missing = browse_root.join("missing/nested");
        let missing_q = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("path", &missing.to_string_lossy())
            .finish();
        let fb_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/filesystem/directories?{missing_q}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(fb_resp.status(), StatusCode::OK);
        let fb_body: Value = serde_json::from_slice(
            &axum::body::to_bytes(fb_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            fb_body["currentPath"],
            normalize_workspace_path(&browse_root.to_string_lossy()).unwrap()
        );
        assert_eq!(
            fb_body["fallbackFrom"],
            format_raw_host_path(&normalize_workspace_path(&missing.to_string_lossy()).unwrap())
        );

        // UNC path rejected with 422 directory_path_unsupported
        let unc_q = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("path", "\\\\server\\share")
            .finish();
        let unc_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/filesystem/directories?{unc_q}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unc_resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let unc_body: Value = serde_json::from_slice(
            &axum::body::to_bytes(unc_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(unc_body["code"], "directory_path_unsupported");

        // limit out of range -> 422 validation_error
        let bad_limit = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/filesystem/directories?limit=501")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_limit.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let bad_body: Value = serde_json::from_slice(
            &axum::body::to_bytes(bad_limit.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(bad_body["code"], "validation_error");
    }

    #[tokio::test]
    async fn apply_codex_proxy_requires_confirmed_true_body() {
        use axum::body::Body;
        use axum::http::{header, Request};
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use tempfile::tempdir;
        use tower::ServiceExt;

        let dir = tempdir().unwrap();
        let db = dir.path().join("proxy_apply.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage,
        )
        .unwrap();
        let app = crate::build_app(state);

        let send = |uri: &str, body: Option<Value>| {
            let app = app.clone();
            let uri = uri.to_string();
            async move {
                let mut builder = Request::builder().method("POST").uri(&uri);
                let req = if let Some(b) = body {
                    builder = builder.header(header::CONTENT_TYPE, "application/json");
                    builder.body(Body::from(b.to_string())).unwrap()
                } else {
                    builder.body(Body::empty()).unwrap()
                };
                let resp = app.oneshot(req).await.unwrap();
                let st = resp.status();
                let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
                    .await
                    .unwrap();
                let val: Value = serde_json::from_slice(&bytes).unwrap_or(json!({}));
                (st, val)
            }
        };

        for uri in [
            "/api/preferences/codex-proxy/apply",
            "/api/preferences/apply-codex-proxy",
        ] {
            for bad in [
                None,
                Some(json!({})),
                Some(json!({ "confirmed": false })),
                Some(json!({ "confirmed": null })),
                Some(json!({ "confirmed": true, "extra": 1 })),
            ] {
                let (st, val) = send(uri, bad.clone()).await;
                assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{uri} {bad:?}");
                assert_eq!(val["code"], "validation_error", "{uri} {bad:?}");
            }

            let (st, val) = send(uri, Some(json!({ "confirmed": true }))).await;
            assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{uri}");
            assert_eq!(val["code"], "codex_daemon_unavailable", "{uri}");
            assert_eq!(val["error"], "Service Unavailable", "{uri}");
        }
    }

    #[tokio::test]
    async fn patch_ui_order_enforces_strict_validation_and_aliases() {
        use axum::body::Body;
        use axum::http::Request;
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use tempfile::tempdir;

        let dir = tempdir().unwrap();
        let db = dir.path().join("ui_order.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage,
        )
        .unwrap();
        let app = crate::build_app(state);

        let send = |payload: Value| {
            let app = app.clone();
            async move {
                let req = Request::builder()
                    .method("PATCH")
                    .uri("/api/ui-order")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(payload.to_string()))
                    .unwrap();
                let resp = app.oneshot(req).await.unwrap();
                let st = resp.status();
                let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
                    .await
                    .unwrap();
                let val: Value = serde_json::from_slice(&bytes).unwrap();
                (st, val)
            }
        };

        for bad in [
            json!({}),
            json!({"rooms": null}),
            json!({"collapsedRooms": null}),
            json!({"channels": null}),
            json!({"memberTrees": null}),
            json!({"unknown": []}),
            json!({"rooms": ["  "]}),
            json!({"rooms": ["bad\nid"]}),
            json!({"rooms": ["x".repeat(257)]}),
            json!({"channels": {"  ": ["c1"]}}),
            json!({"channels": {"bad\nkey": ["c1"]}}),
        ] {
            let (st, val) = send(bad.clone()).await;
            assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "must reject {bad}");
            assert_eq!(val["code"], "validation_error", "must reject {bad}");
        }

        // Accepts snake_case aliases, trims and deduplicates items.
        let (st, ok_body) = send(json!({
            "rooms": [" r1 ", "r1", "r2"],
            "collapsed_rooms": ["r2", "r2"],
            "member_trees": {"ch1": ["m1", " m1 ", "m2"]}
        }))
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(ok_body["rooms"], json!(["r1", "r2"]));
        assert_eq!(ok_body["collapsedRooms"], json!(["r2"]));
        assert_eq!(ok_body["memberTrees"]["ch1"], json!(["m1", "m2"]));
    }

    #[tokio::test]
    async fn image_upload_read_limits_contract_caller_and_etag() {
        use axum::body::Body;
        use axum::http::{Method, Request};
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use tempfile::tempdir;

        let dir = tempdir().unwrap();
        let ws = dir.path().join("ws");
        std::fs::create_dir_all(&ws).unwrap();
        let db = dir.path().join("img.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let mut cfg =
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static"));
        // 3 MiB limit to verify uploads above Axum's 2 MiB default succeed and > 3 MiB returns image_too_large.
        cfg.image_max_bytes = 3 * 1024 * 1024;
        let state = AppState::new(cfg, storage).unwrap();
        let app = crate::build_app(state);

        // Create room + channel
        let room_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/room")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({"name": "img-room", "workspacePath": ws.to_string_lossy()})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(room_resp.status(), StatusCode::CREATED);
        let room: Value = serde_json::from_slice(
            &axum::body::to_bytes(room_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let room_id = room["id"].as_str().unwrap();

        let ch_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/room/{room_id}/channel"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({"name": "img-ch", "useWorktree": false}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ch_resp.status(), StatusCode::CREATED);
        let ch: Value = serde_json::from_slice(
            &axum::body::to_bytes(ch_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let ch_id = ch["id"].as_str().unwrap();

        let make_multipart = |field_name: &str, data: &[u8]| -> (String, Vec<u8>) {
            let boundary = "----ConfluaTestBoundary";
            let mut body = Vec::new();
            body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
            body.extend_from_slice(
                format!("Content-Disposition: form-data; name=\"{field_name}\"; filename=\"a.png\"\r\nContent-Type: image/png\r\n\r\n")
                    .as_bytes(),
            );
            body.extend_from_slice(data);
            body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
            (format!("multipart/form-data; boundary={boundary}"), body)
        };

        // 1. Non-multipart Content-Type -> 422 validation_error JSON (not bare 400 plain text).
        let bad_ct = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/channel/{ch_id}/image"))
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_ct.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let bad_ct_json: Value = serde_json::from_slice(
            &axum::body::to_bytes(bad_ct.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(bad_ct_json["code"], "validation_error");

        // 2. Missing `file` field -> 422 validation_error JSON.
        let (ct_missing, body_missing) = make_multipart("other", b"abc");
        let missing_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/channel/{ch_id}/image"))
                    .header(header::CONTENT_TYPE, ct_missing)
                    .body(Body::from(body_missing))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing_resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let missing_json: Value = serde_json::from_slice(
            &axum::body::to_bytes(missing_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(missing_json["code"], "validation_error");

        // 3. Unknown X-Conflua-Session-Id -> 404 session_not_joined.
        let png_1x1: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0x50, 0x0F, 0x00, 0x04, 0x85, 0x01, 0x80, 0x84, 0xA9,
            0x8C, 0x21, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        let (ct_unjoined, body_unjoined) = make_multipart("file", png_1x1);
        let unjoined = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/channel/{ch_id}/image"))
                    .header(header::CONTENT_TYPE, ct_unjoined)
                    .header(
                        "x-conflua-session-id",
                        "00000000-0000-0000-0000-000000000001",
                    )
                    .body(Body::from(body_unjoined))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unjoined.status(), StatusCode::NOT_FOUND);
        let unjoined_json: Value = serde_json::from_slice(
            &axum::body::to_bytes(unjoined.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(unjoined_json["code"], "session_not_joined");

        // 4. Upload > 2 MiB (~2.32 MiB) genuine 900x900 RGB PNG (stored zlib blocks, zero extra deps)
        // -> 201 with exact `size` and `![image](...)`.
        let make_chunk = |chunk_type: &[u8; 4], payload: &[u8]| -> Vec<u8> {
            let mut out = Vec::with_capacity(12 + payload.len());
            out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
            out.extend_from_slice(chunk_type);
            out.extend_from_slice(payload);
            let mut crc: u32 = 0xFFFF_FFFF;
            for &byte in chunk_type.iter().chain(payload.iter()) {
                crc ^= byte as u32;
                for _ in 0..8 {
                    crc = if (crc & 1) != 0 {
                        (crc >> 1) ^ 0xEDB8_8320
                    } else {
                        crc >> 1
                    };
                }
            }
            out.extend_from_slice(&(!crc).to_be_bytes());
            out
        };
        let (w, h): (u32, u32) = (900, 900);
        let row_len = 1 + (w as usize) * 3;
        let raw_scanlines = vec![0u8; row_len * (h as usize)];
        // RFC 1950 zlib stream with RFC 1951 uncompressed stored blocks.
        let mut zlib_stream = vec![0x78u8, 0x01];
        let mut offset = 0usize;
        while offset < raw_scanlines.len() {
            let end = (offset + 65535).min(raw_scanlines.len());
            let block = &raw_scanlines[offset..end];
            let is_final = u8::from(end == raw_scanlines.len());
            let len = block.len() as u16;
            zlib_stream.push(is_final);
            zlib_stream.extend_from_slice(&len.to_le_bytes());
            zlib_stream.extend_from_slice(&(!len).to_le_bytes());
            zlib_stream.extend_from_slice(block);
            offset = end;
        }
        // Adler-32 of all-zero bytes: s1 = 1, s2 = (1 * len) % 65521.
        let s1: u32 = 1;
        let s2: u32 = (raw_scanlines.len() as u32) % 65521;
        zlib_stream.extend_from_slice(&((s2 << 16) | s1).to_be_bytes());

        let mut ihdr = Vec::with_capacity(13);
        ihdr.extend_from_slice(&w.to_be_bytes());
        ihdr.extend_from_slice(&h.to_be_bytes());
        ihdr.extend_from_slice(&[8, 2, 0, 0, 0]); // 8-bit RGB

        let mut big_png = Vec::new();
        big_png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        big_png.extend_from_slice(&make_chunk(b"IHDR", &ihdr));
        big_png.extend_from_slice(&make_chunk(b"IDAT", &zlib_stream));
        big_png.extend_from_slice(&make_chunk(b"IEND", &[]));
        assert!(big_png.len() > 2 * 1024 * 1024);

        let (ct_big, body_big) = make_multipart("file", &big_png);
        let ok_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/channel/{ch_id}/image"))
                    .header(header::CONTENT_TYPE, ct_big)
                    .body(Body::from(body_big))
                    .unwrap(),
            )
            .await
            .unwrap();
        let ok_status = ok_resp.status();
        let ok_bytes = axum::body::to_bytes(ok_resp.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(
            ok_status,
            StatusCode::CREATED,
            "expected 201 for >2MiB PNG, got {ok_status}: {}",
            String::from_utf8_lossy(&ok_bytes)
        );
        let uploaded: Value = serde_json::from_slice(&ok_bytes).unwrap();
        let img_id = uploaded["id"].as_str().unwrap();
        let expected_url = format!("/api/channel/{ch_id}/image/{img_id}");
        assert_eq!(uploaded["imageId"], img_id);
        assert_eq!(uploaded["url"], expected_url);
        assert_eq!(uploaded["markdown"], format!("![image]({expected_url})"));
        assert_eq!(uploaded["mediaType"], "image/png");
        assert_eq!(uploaded["size"], big_png.len());
        assert!(uploaded.get("sizeBytes").is_none());

        // 5. > image_max_bytes (3.2 MiB) -> 422 image_too_large.
        let oversized = vec![0x89u8; 3_200_000];
        let (ct_over, body_over) = make_multipart("file", &oversized);
        let over_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(format!("/api/channel/{ch_id}/image"))
                    .header(header::CONTENT_TYPE, ct_over)
                    .body(Body::from(body_over))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(over_resp.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let over_json: Value = serde_json::from_slice(
            &axum::body::to_bytes(over_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(over_json["code"], "image_too_large");

        // 6. GET image returns ETag + Last-Modified + nosniff + immutable, and If-None-Match returns 304!
        let get_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(&expected_url)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(get_resp.status(), StatusCode::OK);
        let etag = get_resp
            .headers()
            .get(header::ETAG)
            .and_then(|v| v.to_str().ok())
            .expect("ETag header must be present")
            .to_string();
        assert!(get_resp.headers().get(header::LAST_MODIFIED).is_some());
        assert_eq!(
            get_resp
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("image/png")
        );

        let not_mod = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(&expected_url)
                    .header(header::IF_NONE_MATCH, &etag)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(not_mod.status(), StatusCode::NOT_MODIFIED);

        // 7. GET image with unjoined X-Conflua-Session-Id -> 404 session_not_joined.
        let get_unjoined = app
            .oneshot(
                Request::builder()
                    .uri(&expected_url)
                    .header(
                        "x-conflua-session-id",
                        "00000000-0000-0000-0000-000000000001",
                    )
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(get_unjoined.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn workspace_query_validation_and_raw_etag_match_python_contract() {
        use axum::body::Body;
        use axum::http::{Method, Request};
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use tempfile::tempdir;

        let dir = tempdir().unwrap();
        let ws = dir.path().join("ws");
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::write(
            ws.join("logo.svg"),
            "<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
        )
        .unwrap();
        std::fs::write(ws.join(".secret"), "s").unwrap();

        let db = dir.path().join("ws.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage,
        )
        .unwrap();
        let app = crate::build_app(state);

        let room_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/room")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({"name": "ws-room", "workspacePath": ws.to_string_lossy()})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        let room: Value = serde_json::from_slice(
            &axum::body::to_bytes(room_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let room_id = room["id"].as_str().unwrap();

        let long_root = "r".repeat(129);
        let long_path = "p".repeat(2001);
        let long_q = "q".repeat(501);

        // All invalid query params return 422 validation_error JSON (never bare 400 plain text).
        for bad_uri in [
            format!("/api/room/{room_id}/workspace/tree?limit=0"),
            format!("/api/room/{room_id}/workspace/tree?limit=2001"),
            format!("/api/room/{room_id}/workspace/tree?limit=abc"),
            format!("/api/room/{room_id}/workspace/tree?include_hidden=maybe"),
            format!("/api/room/{room_id}/workspace/tree?root_id={long_root}"),
            format!("/api/room/{room_id}/workspace/tree?path={long_path}"),
            format!("/api/room/{room_id}/workspace/search?limit=0"),
            format!("/api/room/{room_id}/workspace/search?limit=501"),
            format!("/api/room/{room_id}/workspace/search?q={long_q}"),
            format!("/api/room/{room_id}/workspace/search?root_id={long_root}"),
            format!("/api/room/{room_id}/workspace/file?root_id={long_root}&path=a"),
            format!("/api/room/{room_id}/workspace/file?path={long_path}"),
            format!("/api/room/{room_id}/workspace/raw?path={long_path}"),
            format!("/api/room/{room_id}/workspace/git/changes?root_id={long_root}"),
            format!("/api/room/{room_id}/workspace/git/diff?root_id={long_root}&path=a"),
        ] {
            let resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(&bad_uri)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(
                resp.status(),
                StatusCode::UNPROCESSABLE_ENTITY,
                "expected 422 for {bad_uri}"
            );
            let payload: Value = serde_json::from_slice(
                &axum::body::to_bytes(resp.into_body(), usize::MAX)
                    .await
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(payload["code"], "validation_error", "uri={bad_uri}");
        }

        // include_hidden=0 / 1 numeric boolean accepted like FastAPI.
        let tree_no_hidden = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!(
                        "/api/room/{room_id}/workspace/tree?include_hidden=0"
                    ))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(tree_no_hidden.status(), StatusCode::OK);
        let tree_body: Value = serde_json::from_slice(
            &axum::body::to_bytes(tree_no_hidden.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(tree_body["entries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["name"] != ".secret"));

        // workspace/raw returns ETag, Last-Modified, SVG CSP sandbox, and 304 on If-None-Match.
        let raw_uri = format!("/api/room/{room_id}/workspace/raw?path=logo.svg");
        let raw_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(&raw_uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(raw_resp.status(), StatusCode::OK);
        assert_eq!(
            raw_resp
                .headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .and_then(|v| v.to_str().ok()),
            Some("sandbox")
        );
        let raw_etag = raw_resp
            .headers()
            .get(header::ETAG)
            .and_then(|v| v.to_str().ok())
            .expect("raw ETag")
            .to_string();
        assert!(raw_resp.headers().get(header::LAST_MODIFIED).is_some());

        let raw_304 = app
            .oneshot(
                Request::builder()
                    .uri(&raw_uri)
                    .header(header::IF_NONE_MATCH, &raw_etag)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(raw_304.status(), StatusCode::NOT_MODIFIED);
        assert_eq!(
            raw_304
                .headers()
                .get(header::CONTENT_SECURITY_POLICY)
                .and_then(|v| v.to_str().ok()),
            Some("sandbox")
        );
    }

    #[tokio::test]
    async fn workspace_git_history_routes_match_locked_contract_and_errors() {
        use axum::body::Body;
        use axum::http::{Method, Request};
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use std::process::Command;
        use tempfile::tempdir;

        let run_git = |cwd: &std::path::Path, args: &[&str]| -> String {
            let output = Command::new("git")
                .current_dir(cwd)
                .args(args)
                .output()
                .expect("git must run");
            assert!(
                output.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        };

        let dir = tempdir().unwrap();
        let repo = dir.path().join("repo");
        let empty_repo = dir.path().join("empty_repo");
        let plain_dir = dir.path().join("plain_dir");
        std::fs::create_dir_all(&repo).unwrap();
        std::fs::create_dir_all(&empty_repo).unwrap();
        std::fs::create_dir_all(&plain_dir).unwrap();

        run_git(&empty_repo, &["init", "-b", "main"]);

        run_git(&repo, &["init", "-b", "main"]);
        run_git(&repo, &["config", "user.email", "test@example.com"]);
        run_git(&repo, &["config", "user.name", "Tester"]);
        std::fs::write(repo.join("hello.txt"), "hello\nkeep 1\nkeep 2\nkeep 3\n").unwrap();
        run_git(&repo, &["add", "."]);
        run_git(&repo, &["commit", "-m", "initial commit"]);
        let root_sha = run_git(&repo, &["rev-parse", "HEAD"]);
        run_git(&repo, &["tag", "-a", "v0.1", "-m", "tag v0.1", &root_sha]);

        run_git(&repo, &["mv", "hello.txt", "world.txt"]);
        std::fs::write(
            repo.join("world.txt"),
            "hello world\nkeep 1\nkeep 2\nkeep 3\n",
        )
        .unwrap();
        run_git(&repo, &["add", "."]);
        run_git(
            &repo,
            &["commit", "-m", "rename --all", "-m", "detail body"],
        );
        let head_sha = run_git(&repo, &["rev-parse", "HEAD"]);

        let db = dir.path().join("git_history.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage,
        )
        .unwrap();
        let app = crate::build_app(state);

        let create_room = |name: &str, path: &std::path::Path| {
            let app = app.clone();
            let name = name.to_string();
            let path = path.to_string_lossy().to_string();
            async move {
                let resp = app
                    .oneshot(
                        Request::builder()
                            .method(Method::POST)
                            .uri("/api/room")
                            .header(header::CONTENT_TYPE, "application/json")
                            .body(Body::from(
                                json!({"name": name, "workspacePath": path}).to_string(),
                            ))
                            .unwrap(),
                    )
                    .await
                    .unwrap();
                assert_eq!(resp.status(), StatusCode::CREATED);
                let val: Value = serde_json::from_slice(
                    &axum::body::to_bytes(resp.into_body(), usize::MAX)
                        .await
                        .unwrap(),
                )
                .unwrap();
                val["id"].as_str().unwrap().to_string()
            }
        };

        let get_json = |uri: String| {
            let app = app.clone();
            async move {
                let resp = app
                    .oneshot(Request::builder().uri(&uri).body(Body::empty()).unwrap())
                    .await
                    .unwrap();
                let status = resp.status();
                let val: Value = serde_json::from_slice(
                    &axum::body::to_bytes(resp.into_body(), usize::MAX)
                        .await
                        .unwrap(),
                )
                .unwrap();
                (status, val)
            }
        };

        let room_id = create_room("git-room", &repo).await;
        let empty_room_id = create_room("empty-room", &empty_repo).await;
        let plain_room_id = create_room("plain-room", &plain_dir).await;

        // 1. GET /git/refs
        let (st, refs) = get_json(format!("/api/room/{room_id}/workspace/git/refs")).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(refs["rootId"], "main");
        assert_eq!(refs["headBranch"], "main");
        assert_eq!(refs["headSha"], head_sha);
        assert_eq!(refs["isDetached"], false);
        assert_eq!(refs["refs"][0]["name"], "main");
        assert_eq!(refs["refs"][0]["isHead"], true);
        assert_eq!(refs["refs"][0]["kind"], "local");
        assert!(refs["refs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["name"] == "v0.1" && r["kind"] == "tag" && r["commitSha"] == root_sha));

        // 2. GET /git/log (pagination, empty branch param, numeric bool, grep literal, SHA fallback)
        let (st, log) = get_json(format!(
            "/api/room/{room_id}/workspace/git/log?branch=&include_remotes=0&limit=1&skip=0"
        ))
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(log["rootId"], "main");
        assert_eq!(log["headSha"], head_sha);
        assert_eq!(log["hasMore"], true);
        assert_eq!(log["nextSkip"], 1);
        assert_eq!(log["commits"].as_array().unwrap().len(), 1);
        assert_eq!(log["commits"][0]["shortSha"], &head_sha[..8]);
        assert_eq!(log["commits"][0]["isHead"], true);
        assert_eq!(log["commits"][0]["parents"], json!([root_sha]));

        let (st, grep_log) =
            get_json(format!("/api/room/{room_id}/workspace/git/log?q=--all")).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(grep_log["commits"].as_array().unwrap().len(), 1);
        assert_eq!(grep_log["commits"][0]["sha"], head_sha);

        let (st, sha_log) = get_json(format!(
            "/api/room/{room_id}/workspace/git/log?q={}",
            &root_sha[..7]
        ))
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(sha_log["commits"].as_array().unwrap().len(), 1);
        assert_eq!(sha_log["commits"][0]["sha"], root_sha);

        // 3. GET /git/commits/{sha}
        let (st, detail) = get_json(format!(
            "/api/room/{room_id}/workspace/git/commits/{}",
            &head_sha[..8]
        ))
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(detail["sha"], head_sha);
        assert_eq!(detail["body"], "detail body");
        assert_eq!(detail["totalFiles"], 1);
        assert_eq!(detail["truncated"], false);
        assert_eq!(detail["files"][0]["path"], "world.txt");
        assert_eq!(detail["files"][0]["oldPath"], "hello.txt");
        assert_eq!(detail["files"][0]["status"], "R");
        assert_eq!(detail["files"][0]["isBinary"], false);
        assert_eq!(detail["stats"]["insertions"], 1);
        assert_eq!(detail["stats"]["deletions"], 1);

        // 4. GET /git/commits/{sha}/diff
        let (st, diff) = get_json(format!(
            "/api/room/{room_id}/workspace/git/commits/{head_sha}/diff?path=world.txt&old_path=hello.txt"
        ))
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(diff["sha"], head_sha);
        assert_eq!(diff["parentSha"], root_sha);
        assert_eq!(diff["path"], "world.txt");
        assert_eq!(diff["oldPath"], "hello.txt");
        assert_eq!(diff["status"], "R");
        assert_eq!(diff["originalExists"], true);
        assert_eq!(diff["modifiedExists"], true);
        assert_eq!(diff["originalContent"], "hello\nkeep 1\nkeep 2\nkeep 3\n");
        assert_eq!(
            diff["modifiedContent"],
            "hello world\nkeep 1\nkeep 2\nkeep 3\n"
        );
        assert_eq!(diff["isBinary"], false);
        assert_eq!(diff["truncated"], false);
        assert!(diff["unifiedDiff"]
            .as_str()
            .unwrap()
            .contains("+hello world"));

        // 5. Empty repo (unborn)
        let (st, empty_refs) =
            get_json(format!("/api/room/{empty_room_id}/workspace/git/refs")).await;
        assert_eq!(st, StatusCode::OK);
        assert!(empty_refs["headSha"].is_null());
        assert_eq!(empty_refs["isDetached"], false);
        assert_eq!(empty_refs["refs"], json!([]));
        assert!(empty_refs["upstream"].is_null());
        assert_eq!(empty_refs["ahead"], 0);
        assert_eq!(empty_refs["behind"], 0);
        assert!(empty_refs["inProgressOp"].is_null());
        assert_eq!(empty_refs["busyAgents"], json!([]));

        let (st, empty_log) =
            get_json(format!("/api/room/{empty_room_id}/workspace/git/log")).await;
        assert_eq!(st, StatusCode::OK);
        assert!(empty_log["headSha"].is_null());
        assert_eq!(empty_log["isDetached"], false);
        assert_eq!(empty_log["commits"], json!([]));
        assert_eq!(empty_log["hasMore"], false);
        assert_eq!(empty_log["nextSkip"], 0);

        // 6. Error contracts: 404 / 403 / 422
        let (st, err) = get_json(format!("/api/room/{plain_room_id}/workspace/git/refs")).await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "workspace_not_git_repo");

        let (st, err) = get_json(format!(
            "/api/room/{room_id}/workspace/git/refs?root_id=unknown"
        ))
        .await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        assert_eq!(err["code"], "workspace_root_not_found");

        for bad_sha in ["abc", "--all", "HEAD"] {
            let (st, err) = get_json(format!(
                "/api/room/{room_id}/workspace/git/commits/{bad_sha}"
            ))
            .await;
            assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "sha={bad_sha}");
            assert_eq!(err["code"], "workspace_git_invalid_ref", "sha={bad_sha}");
        }

        let (st, err) = get_json(format!(
            "/api/room/{room_id}/workspace/git/commits/0000000000000000000000000000000000000000"
        ))
        .await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        assert_eq!(err["code"], "workspace_git_commit_not_found");

        for bad_branch in ["-n1", "a..b", "main.lock", "main%0afoo"] {
            let (st, err) = get_json(format!(
                "/api/room/{room_id}/workspace/git/log?branch={bad_branch}"
            ))
            .await;
            assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "branch={bad_branch}");
            assert_eq!(
                err["code"], "workspace_git_invalid_ref",
                "branch={bad_branch}"
            );
        }

        let (st, err) = get_json(format!(
            "/api/room/{room_id}/workspace/git/log?branch=no-such-branch"
        ))
        .await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        assert_eq!(err["code"], "workspace_git_ref_not_found");

        let (st, err) = get_json(format!(
            "/api/room/{room_id}/workspace/git/commits/{head_sha}/diff?path=.git/config"
        ))
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN);
        assert_eq!(err["code"], "workspace_path_forbidden");

        let (st, err) = get_json(format!(
            "/api/room/{room_id}/workspace/git/commits/{head_sha}/diff?path=../secret"
        ))
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "workspace_path_invalid");

        let (st, err) = get_json(format!(
            "/api/room/{room_id}/workspace/git/commits/{head_sha}/diff?path=missing.txt"
        ))
        .await;
        assert_eq!(st, StatusCode::NOT_FOUND);
        assert_eq!(err["code"], "workspace_file_not_found");

        let long_branch = "b".repeat(257);
        let long_q = "q".repeat(201);
        let long_root = "r".repeat(129);
        let long_path = "p".repeat(2001);
        for bad_uri in [
            format!("/api/room/{room_id}/workspace/git/refs?root_id={long_root}"),
            format!("/api/room/{room_id}/workspace/git/log?limit=0"),
            format!("/api/room/{room_id}/workspace/git/log?limit=501"),
            format!("/api/room/{room_id}/workspace/git/log?skip=100001"),
            format!("/api/room/{room_id}/workspace/git/log?skip=-1"),
            format!("/api/room/{room_id}/workspace/git/log?include_remotes=maybe"),
            format!("/api/room/{room_id}/workspace/git/log?branch={long_branch}"),
            format!("/api/room/{room_id}/workspace/git/log?q={long_q}"),
            format!("/api/room/{room_id}/workspace/git/commits/{head_sha}/diff"),
            format!("/api/room/{room_id}/workspace/git/commits/{head_sha}/diff?path=world.txt&old_path={long_path}"),
        ] {
            let (st, err) = get_json(bad_uri.clone()).await;
            assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "uri={bad_uri}");
            assert_eq!(err["code"], "validation_error", "uri={bad_uri}");
        }
    }

    #[tokio::test]
    async fn workspace_git_sync_endpoints_and_busy_agents_injection_work() {
        use axum::body::Body;
        use axum::http::{Method, Request};
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use std::process::Command;
        use tempfile::tempdir;

        let run_git = |cwd: &std::path::Path, args: &[&str]| -> String {
            let output = Command::new("git")
                .current_dir(cwd)
                .args(args)
                .output()
                .expect("git must run");
            assert!(
                output.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        };

        let dir = tempdir().unwrap();
        let bare = dir.path().join("origin.git");
        let repo_a = dir.path().join("repo_a");
        let repo_b = dir.path().join("repo_b");
        let wt_a = dir.path().join("repo_a-wt");
        std::fs::create_dir_all(&repo_a).unwrap();

        run_git(dir.path(), &["init", "--bare", "-b", "main", "origin.git"]);
        run_git(&repo_a, &["init", "-b", "main"]);
        run_git(&repo_a, &["config", "user.email", "test@example.com"]);
        run_git(&repo_a, &["config", "user.name", "Tester"]);
        std::fs::write(repo_a.join("shared.txt"), "base\nline2\n").unwrap();
        run_git(&repo_a, &["add", "."]);
        run_git(&repo_a, &["commit", "-m", "init"]);
        run_git(
            &repo_a,
            &["remote", "add", "origin", &bare.to_string_lossy()],
        );
        run_git(
            &repo_a,
            &["worktree", "add", "-b", "wt-feat", &wt_a.to_string_lossy()],
        );

        let db = dir.path().join("git_sync.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage.clone(),
        )
        .unwrap();
        let app = crate::build_app(state);

        let send_json = |method: Method, uri: String, body: Option<Value>| {
            let app = app.clone();
            async move {
                let mut builder = Request::builder().method(method).uri(&uri);
                let req = if let Some(b) = body {
                    builder = builder.header(header::CONTENT_TYPE, "application/json");
                    builder.body(Body::from(b.to_string())).unwrap()
                } else {
                    builder.body(Body::empty()).unwrap()
                };
                let resp = app.oneshot(req).await.unwrap();
                let status = resp.status();
                let val: Value = serde_json::from_slice(
                    &axum::body::to_bytes(resp.into_body(), usize::MAX)
                        .await
                        .unwrap(),
                )
                .unwrap();
                (status, val)
            }
        };

        let (st, room) = send_json(
            Method::POST,
            "/api/room".into(),
            Some(json!({"name": "sync-room", "workspacePath": repo_a.to_string_lossy()})),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let room_id = room["id"].as_str().unwrap().to_string();

        // Create two active channels: one on main repo, one bound to linked worktree dir.
        let (st, ch_main) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/channel"),
            Some(json!({"name": "main-ch", "useWorktree": false})),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let ch_main_id = ch_main["id"].as_str().unwrap().to_string();

        let busy_id = "m-busy-1".to_string();
        let now = chrono::Utc::now();
        for (mid, name, presence) in [
            (busy_id.as_str(), "busy-coder", Presence::Busy),
            ("m-idle-1", "idle-coder", Presence::Available),
        ] {
            storage
                .insert_member(
                    &room_id,
                    &ch_main_id,
                    &conflua_domain::models::Member {
                        id: mid.into(),
                        kind: MemberKind::Agent,
                        session_id: None,
                        group_id: None,
                        name: name.into(),
                        initials: "AG".into(),
                        presence,
                        activity: String::new(),
                        activity_source: "test".into(),
                        observed_at: Some(now),
                        deleted_at: None,
                        hosting_mode: conflua_domain::models::HostingMode::External,
                        last_external_seen_at: None,
                    },
                )
                .await
                .unwrap();
        }

        // 1. Verify busyAgents and extended fields on git/refs and git/changes.
        std::fs::write(repo_a.join("shared.txt"), "base\nline2\nlocal-edit\n").unwrap();
        let (st, changes) = send_json(
            Method::GET,
            format!("/api/room/{room_id}/workspace/git/changes"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let main_root = changes["roots"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["rootId"] == "main")
            .unwrap();
        assert_eq!(main_root["stagedCount"], 0);
        assert_eq!(main_root["unstagedCount"], 1);
        assert_eq!(main_root["conflictedCount"], 0);
        assert!(main_root["upstream"].is_null());
        assert_eq!(main_root["ahead"], 0);
        assert_eq!(main_root["behind"], 0);
        assert!(main_root["inProgressOp"].is_null());
        assert_eq!(main_root["files"][0]["indexStatus"], ".");
        assert_eq!(main_root["files"][0]["worktreeStatus"], "M");
        assert_eq!(main_root["files"][0]["staged"], false);
        assert_eq!(main_root["files"][0]["unstaged"], true);
        assert_eq!(main_root["files"][0]["conflicted"], false);
        assert_eq!(main_root["busyAgents"].as_array().unwrap().len(), 1);
        assert_eq!(main_root["busyAgents"][0]["memberId"], busy_id);
        assert_eq!(main_root["busyAgents"][0]["name"], "busy-coder");
        assert_eq!(main_root["busyAgents"][0]["channelId"], ch_main_id);

        // Worktree root must NOT inherit main root's busyAgents.
        let wt_root = changes["roots"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["rootId"] != "main")
            .unwrap();
        assert_eq!(wt_root["busyAgents"], json!([]));

        let (st, refs) = send_json(
            Method::GET,
            format!("/api/room/{room_id}/workspace/git/refs"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(refs["busyAgents"].as_array().unwrap().len(), 1);
        assert_eq!(refs["busyAgents"][0]["memberId"], busy_id);
        run_git(&repo_a, &["checkout", "--", "shared.txt"]);

        // 2. Reject unknown fields (e.g. force=true) & invalid mode.
        let (st, err) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/push"),
            Some(json!({"force": true})),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");

        let (st, err) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/pull"),
            Some(json!({"mode": "rebase"})),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");

        // 3. Push without upstream -> 422, push with setUpstream -> 200.
        let (st, err) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/push"),
            Some(json!({})),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "workspace_git_no_upstream");

        let (st, pushed) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/push"),
            Some(json!({"setUpstream": true})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(pushed["rootId"], "main");
        assert_eq!(pushed["operation"], "push");
        assert_eq!(pushed["upstream"], "origin/main");
        assert_eq!(pushed["conflictedFiles"], json!([]));

        // 4. Fetch with invalid remote -> 422 workspace_git_invalid_ref; valid fetch -> 200.
        let (st, err) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/fetch"),
            Some(json!({"remote": "--upload-pack=sh"})),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "workspace_git_invalid_ref");

        let (st, fetched) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/fetch"),
            Some(json!({})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(fetched["operation"], "fetch");

        // 5. Diverge & conflict via repo_b.
        run_git(
            dir.path(),
            &["clone", &bare.to_string_lossy(), &repo_b.to_string_lossy()],
        );
        run_git(&repo_b, &["config", "user.email", "peer@example.com"]);
        run_git(&repo_b, &["config", "user.name", "Peer"]);

        std::fs::write(repo_a.join("shared.txt"), "from A\nline2\n").unwrap();
        run_git(&repo_a, &["add", "shared.txt"]);
        run_git(&repo_a, &["commit", "-m", "commit A"]);

        std::fs::write(repo_b.join("shared.txt"), "from B\nline2\n").unwrap();
        run_git(&repo_b, &["add", "shared.txt"]);
        run_git(&repo_b, &["commit", "-m", "commit B"]);
        run_git(&repo_b, &["push"]);

        let (st, nff_push) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/push"),
            Some(json!({})),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(nff_push["code"], "workspace_git_non_fast_forward");
        assert!(nff_push["details"]["gitStderr"].is_string());

        let (st, nff_pull) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/pull"),
            Some(json!({"mode": "ff-only"})),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(nff_pull["code"], "workspace_git_non_fast_forward");
        assert!(nff_pull["details"]["gitStderr"].is_string());

        let (st, conflict_pull) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/pull"),
            Some(json!({"mode": "merge"})),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(conflict_pull["code"], "workspace_git_conflict");
        assert_eq!(
            conflict_pull["details"]["conflictedFiles"],
            json!(["shared.txt"])
        );
        assert!(conflict_pull["details"]["gitStderr"].is_string());
    }

    #[tokio::test]
    async fn workspace_git_stage_unstage_discard_and_commit_http_contracts() {
        use axum::body::Body;
        use axum::http::{Method, Request};
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use std::process::Command;
        use tempfile::tempdir;

        let run_git = |cwd: &std::path::Path, args: &[&str]| -> String {
            let output = Command::new("git")
                .current_dir(cwd)
                .args(args)
                .output()
                .expect("git must run");
            assert!(
                output.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        };

        let dir = tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        run_git(&repo, &["init", "-b", "main"]);
        run_git(&repo, &["config", "user.email", "test@example.com"]);
        run_git(&repo, &["config", "user.name", "Tester"]);

        let db = dir.path().join("git_p2t3.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage,
        )
        .unwrap();
        let app = crate::build_app(state);

        let send_json = |method: Method, uri: String, body: Value| {
            let app = app.clone();
            async move {
                let req = Request::builder()
                    .method(method)
                    .uri(&uri)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap();
                let resp = app.oneshot(req).await.unwrap();
                let status = resp.status();
                let val: Value = serde_json::from_slice(
                    &axum::body::to_bytes(resp.into_body(), usize::MAX)
                        .await
                        .unwrap(),
                )
                .unwrap();
                (status, val)
            }
        };

        let (st, room) = send_json(
            Method::POST,
            "/api/room".into(),
            json!({"name": "p2t3-room", "workspacePath": repo.to_string_lossy()}),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let room_id = room["id"].as_str().unwrap().to_string();

        // 1. Unborn repo: stage all, unstage all, commit validation & multiline commit.
        std::fs::write(repo.join("a.txt"), "alpha\n").unwrap();
        std::fs::write(repo.join("b.txt"), "beta\n").unwrap();

        let (st, err) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/commit"),
            json!({"message": "no staged"}),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "workspace_git_nothing_to_commit");

        let (st, err) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/commit"),
            json!({"message": "   "}),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");

        let (st, err) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/stage"),
            json!({"paths": [".git/config"]}),
        )
        .await;
        assert_eq!(st, StatusCode::FORBIDDEN);
        assert_eq!(err["code"], "workspace_path_forbidden");

        let (st, err) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/discard"),
            json!({"paths": []}),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");

        let (st, err) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/stage"),
            json!({"all": true, "extra": 1}),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");

        let (st, res) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/stage"),
            json!({"all": true}),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(res["operation"], "stage");

        let (st, res) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/unstage"),
            json!({"all": true}),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(res["operation"], "unstage");

        send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/stage"),
            json!({"all": true}),
        )
        .await;
        let (st, res) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/commit"),
            json!({"message": "init\n\nsecond line"}),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(res["operation"], "commit");
        assert!(res["headSha"].is_string());

        // 2. Discard tracked edit + untracked file; stage deleted file; commit deletion.
        std::fs::write(repo.join("a.txt"), "dirty\n").unwrap();
        std::fs::write(repo.join("tmp.txt"), "remove me\n").unwrap();
        let (st, res) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/discard"),
            json!({"paths": ["a.txt", "tmp.txt"]}),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(res["operation"], "discard");
        assert_eq!(
            std::fs::read_to_string(repo.join("a.txt")).unwrap(),
            "alpha\n"
        );
        assert!(!repo.join("tmp.txt").exists());

        std::fs::remove_file(repo.join("b.txt")).unwrap();
        let (st, _res) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/stage"),
            json!({"paths": ["b.txt"]}),
        )
        .await;
        assert_eq!(st, StatusCode::OK);

        let (st, res) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/commit"),
            json!({"message": "chore: remove b"}),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(res["operation"], "commit");
    }

    #[tokio::test]
    async fn workspace_git_branch_merge_cherry_pick_and_abort_http_contracts() {
        use axum::body::Body;
        use axum::http::{Method, Request};
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use std::process::Command;
        use tempfile::tempdir;

        let run_git = |cwd: &std::path::Path, args: &[&str]| -> String {
            let output = Command::new("git")
                .current_dir(cwd)
                .args(args)
                .output()
                .expect("git must run");
            assert!(
                output.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        };

        let dir = tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        run_git(&repo, &["init", "-b", "main"]);
        run_git(&repo, &["config", "user.email", "test@example.com"]);
        run_git(&repo, &["config", "user.name", "Tester"]);
        std::fs::write(repo.join("shared.txt"), "base\nline2\n").unwrap();
        run_git(&repo, &["add", "."]);
        run_git(&repo, &["commit", "-m", "init"]);
        let base_sha = run_git(&repo, &["rev-parse", "HEAD"]);

        let db = dir.path().join("git_p2t4.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage,
        )
        .unwrap();
        let app = crate::build_app(state);

        let send_json = |method: Method, uri: String, body: Value| {
            let app = app.clone();
            async move {
                let req = Request::builder()
                    .method(method)
                    .uri(&uri)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap();
                let resp = app.oneshot(req).await.unwrap();
                let status = resp.status();
                let val: Value = serde_json::from_slice(
                    &axum::body::to_bytes(resp.into_body(), usize::MAX)
                        .await
                        .unwrap(),
                )
                .unwrap();
                (status, val)
            }
        };

        let (st, room) = send_json(
            Method::POST,
            "/api/room".into(),
            json!({"name": "p2t4-room", "workspacePath": repo.to_string_lossy()}),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let room_id = room["id"].as_str().unwrap().to_string();

        // Unknown fields rejected on delete branch; force=true still blocks checked-out branch.
        let (st, err) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/branch/delete"),
            json!({"name": "main", "unknownFlag": true}),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "validation_error");

        let (st, err) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/branch/delete"),
            json!({"name": "main", "force": true}),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "workspace_git_branch_checked_out");

        // Abort with no op -> 409.
        let (st, err) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/abort"),
            json!({}),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "workspace_git_no_op_in_progress");

        // Create and checkout branch feat/demo.
        let (st, created) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/branches"),
            json!({"name": "feat/demo", "startPoint": base_sha, "checkout": true}),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(created["operation"], "branch-create");
        assert_eq!(created["headBranch"], "feat/demo");

        // Commit conflicting edit on feat/demo.
        std::fs::write(repo.join("shared.txt"), "feat\nline2\n").unwrap();
        run_git(&repo, &["add", "shared.txt"]);
        run_git(&repo, &["commit", "-m", "feat edit"]);
        let feat_sha = run_git(&repo, &["rev-parse", "HEAD"]);

        // Checkout main and reject unmerged delete (-d only).
        let (st, co) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/checkout"),
            json!({"ref": "main"}),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(co["headBranch"], "main");

        let (st, err) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/branch/delete"),
            json!({"name": "feat/demo"}),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "workspace_git_branch_unmerged");

        // Conflicting edit on main -> merge 409 -> abort 200 -> cherry-pick 409 -> abort 200.
        std::fs::write(repo.join("shared.txt"), "main\nline2\n").unwrap();
        run_git(&repo, &["add", "shared.txt"]);
        run_git(&repo, &["commit", "-m", "main edit"]);

        let (st, err) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/merge"),
            json!({"ref": "feat/demo"}),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "workspace_git_conflict");
        assert_eq!(err["details"]["conflictedFiles"], json!(["shared.txt"]));

        let (st, aborted) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/abort"),
            json!({}),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(aborted["operation"], "abort");
        assert!(aborted["inProgressOp"].is_null());

        let (st, err) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/cherry-pick"),
            json!({"sha": &feat_sha[..8]}),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(err["code"], "workspace_git_conflict");
        assert_eq!(err["details"]["conflictedFiles"], json!(["shared.txt"]));

        let (st, aborted) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/abort"),
            json!({}),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(aborted["operation"], "abort");

        // Invalid cherry-pick SHA -> 422 workspace_git_invalid_ref.
        let (st, err) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/cherry-pick"),
            json!({"sha": "--abort"}),
        )
        .await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(err["code"], "workspace_git_invalid_ref");
    }

    #[tokio::test]
    async fn workspace_git_stage1_explore_compare_and_snapshot_routes() {
        use axum::body::Body;
        use axum::http::{Method, Request};
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use std::process::Command;
        use tempfile::tempdir;

        let run_git = |cwd: &std::path::Path, args: &[&str], envs: &[(&str, &str)]| -> String {
            let mut cmd = Command::new("git");
            cmd.current_dir(cwd).args(args);
            for (k, v) in envs {
                cmd.env(k, v);
            }
            let output = cmd.output().expect("git must run");
            assert!(
                output.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        };

        let dir = tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(repo.join("src")).unwrap();
        run_git(&repo, &["init", "-b", "main"], &[]);
        run_git(&repo, &["config", "user.email", "alice@example.com"], &[]);
        run_git(&repo, &["config", "user.name", "Alice"], &[]);

        // 1. Root commit
        std::fs::write(
            repo.join("src/orig.rs"),
            "fn main() {\n    let a = 1;\n    let b = 2;\n    println!(\"v1\");\n}\n",
        )
        .unwrap();
        std::fs::write(repo.join("bin.dat"), [0u8, 1, 2, 3]).unwrap();
        run_git(&repo, &["add", "."], &[]);
        run_git(
            &repo,
            &["commit", "-m", "root commit"],
            &[
                ("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z"),
                ("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z"),
            ],
        );
        let root_sha = run_git(&repo, &["rev-parse", "HEAD"], &[]);

        // 2. Rename on main + add main_only.txt
        run_git(&repo, &["mv", "src/orig.rs", "src/renamed.rs"], &[]);
        std::fs::write(
            repo.join("src/renamed.rs"),
            "fn main() {\n    let a = 1;\n    let b = 2;\n    println!(\"v2\");\n}\n",
        )
        .unwrap();
        std::fs::write(repo.join("main_only.txt"), "main line\n").unwrap();
        run_git(&repo, &["add", "."], &[]);
        run_git(
            &repo,
            &["commit", "-m", "rename and main file"],
            &[
                ("GIT_AUTHOR_DATE", "2026-01-02T00:00:00Z"),
                ("GIT_COMMITTER_DATE", "2026-01-02T00:00:00Z"),
            ],
        );
        let main_sha = run_git(&repo, &["rev-parse", "HEAD"], &[]);

        // 3. Branch feat-a by Bob
        run_git(&repo, &["checkout", "-b", "feat-a", &root_sha], &[]);
        std::fs::write(repo.join("feat_a.txt"), "feat a\n").unwrap();
        run_git(&repo, &["add", "feat_a.txt"], &[]);
        run_git(
            &repo,
            &["commit", "-m", "feat-a by bob"],
            &[
                ("GIT_AUTHOR_NAME", "Bob"),
                ("GIT_AUTHOR_EMAIL", "bob@example.com"),
                ("GIT_AUTHOR_DATE", "2026-01-03T00:00:00Z"),
                ("GIT_COMMITTER_DATE", "2026-01-05T00:00:00Z"),
            ],
        );
        let feat_a_sha = run_git(&repo, &["rev-parse", "HEAD"], &[]);

        // 4. Branch feat-b by Carol
        run_git(&repo, &["checkout", "-b", "feat-b", &root_sha], &[]);
        std::fs::write(repo.join("feat_b.txt"), "feat b\n").unwrap();
        run_git(&repo, &["add", "feat_b.txt"], &[]);
        run_git(
            &repo,
            &["commit", "-m", "feat-b by carol"],
            &[
                ("GIT_AUTHOR_NAME", "Carol"),
                ("GIT_AUTHOR_EMAIL", "carol@example.com"),
                ("GIT_AUTHOR_DATE", "2026-01-06T00:00:00Z"),
                ("GIT_COMMITTER_DATE", "2026-01-04T00:00:00Z"),
            ],
        );
        let feat_b_sha = run_git(&repo, &["rev-parse", "HEAD"], &[]);

        // 5. Merge feat-a into main
        run_git(&repo, &["checkout", "main"], &[]);
        run_git(
            &repo,
            &["merge", "--no-ff", "feat-a", "-m", "merge feat-a"],
            &[
                ("GIT_AUTHOR_DATE", "2026-01-07T00:00:00Z"),
                ("GIT_COMMITTER_DATE", "2026-01-07T00:00:00Z"),
            ],
        );
        let merge_sha = run_git(&repo, &["rev-parse", "HEAD"], &[]);

        // Working tree edits + untracked file
        std::fs::write(repo.join("main_only.txt"), "main line\nworking edit\n").unwrap();
        std::fs::write(repo.join("untracked.txt"), "line1\nline2\n").unwrap();
        std::fs::write(repo.join("untracked.bin"), [0u8, 9, 8]).unwrap();

        let db = dir.path().join("stage1.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage,
        )
        .unwrap();
        let app = crate::build_app(state);

        let room_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/room")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        json!({"name": "s1-room", "workspacePath": repo.to_string_lossy()})
                            .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(room_resp.status(), StatusCode::CREATED);
        let room_val: Value = serde_json::from_slice(
            &axum::body::to_bytes(room_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        let room_id = room_val["id"].as_str().unwrap().to_string();

        let get_json = |uri: String| {
            let app = app.clone();
            async move {
                let resp = app
                    .oneshot(Request::builder().uri(&uri).body(Body::empty()).unwrap())
                    .await
                    .unwrap();
                let status = resp.status();
                let val: Value = serde_json::from_slice(
                    &axum::body::to_bytes(resp.into_body(), usize::MAX)
                        .await
                        .unwrap(),
                )
                .unwrap();
                (status, val)
            }
        };

        // 1. Multi-branch log + order=date vs author-date + first_parent + author + path --follow
        let (st, date_log) = get_json(format!(
            "/api/room/{room_id}/workspace/git/log?branches=feat-a,feat-b&order=date"
        ))
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(date_log["commits"][0]["sha"], feat_a_sha);
        assert_eq!(date_log["commits"][1]["sha"], feat_b_sha);

        let (st, author_date_log) = get_json(format!(
            "/api/room/{room_id}/workspace/git/log?branch=feat-a&branches=feat-b,feat-a&order=author-date"
        ))
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(author_date_log["commits"][0]["sha"], feat_b_sha);
        assert_eq!(author_date_log["commits"][1]["sha"], feat_a_sha);

        let (st, fp_log) = get_json(format!(
            "/api/room/{room_id}/workspace/git/log?branches=main&first_parent=true"
        ))
        .await;
        assert_eq!(st, StatusCode::OK);
        let fp_shas: Vec<&str> = fp_log["commits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["sha"].as_str().unwrap())
            .collect();
        assert_eq!(
            fp_shas,
            vec![merge_sha.as_str(), main_sha.as_str(), root_sha.as_str()]
        );

        let (st, author_log) =
            get_json(format!("/api/room/{room_id}/workspace/git/log?author=bob")).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(author_log["commits"].as_array().unwrap().len(), 1);
        assert_eq!(author_log["commits"][0]["sha"], feat_a_sha);

        let (st, follow_log) = get_json(format!(
            "/api/room/{room_id}/workspace/git/log?branches=main&path=src/renamed.rs"
        ))
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(follow_log["commits"].as_array().unwrap().len(), 2);

        // SHA fallback disabled when author is non-empty
        let (st, blocked_sha) = get_json(format!(
            "/api/room/{room_id}/workspace/git/log?q={}&author=Carol",
            &feat_a_sha[..8]
        ))
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(blocked_sha["commits"].as_array().unwrap().len(), 0);

        // 2. Merge commit detail & diff with parent_index=0 and parent_index=1
        let (st, p0) = get_json(format!(
            "/api/room/{room_id}/workspace/git/commits/{merge_sha}?parent_index=0"
        ))
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(p0["parentIndex"], 0);
        assert_eq!(p0["parentSha"], main_sha);
        assert_eq!(p0["files"][0]["path"], "feat_a.txt");

        let (st, p1) = get_json(format!(
            "/api/room/{room_id}/workspace/git/commits/{merge_sha}?parent_index=1"
        ))
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(p1["parentIndex"], 1);
        assert_eq!(p1["parentSha"], feat_a_sha);
        assert!(p1["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["path"] == "main_only.txt"));

        let (st, p1_diff) = get_json(format!(
            "/api/room/{room_id}/workspace/git/commits/{merge_sha}/diff?path=main_only.txt&parent_index=1"
        ))
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(p1_diff["parentIndex"], 1);
        assert_eq!(p1_diff["parentSha"], feat_a_sha);
        assert_eq!(p1_diff["originalExists"], false);
        assert_eq!(p1_diff["modifiedExists"], true);

        // 3. Historical file snapshot GET /commits/{sha}/file
        let (st, snap) = get_json(format!(
            "/api/room/{room_id}/workspace/git/commits/{}/file?path=src/orig.rs",
            &root_sha[..8]
        ))
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(snap["rootId"], "main");
        assert_eq!(snap["sha"], root_sha);
        assert_eq!(snap["shortSha"], &root_sha[..8]);
        assert_eq!(snap["path"], "src/orig.rs");
        let orig_rs_content =
            "fn main() {\n    let a = 1;\n    let b = 2;\n    println!(\"v1\");\n}\n";
        assert_eq!(snap["content"], orig_rs_content);
        assert_eq!(snap["size"], orig_rs_content.len());
        assert_eq!(snap["isBinary"], false);
        assert_eq!(snap["truncated"], false);
        assert_eq!(snap["encoding"], "utf-8");
        assert_eq!(snap["lineEnding"], "lf");
        assert_eq!(snap["languageHint"], "rust");

        let (st, snap_bin) = get_json(format!(
            "/api/room/{room_id}/workspace/git/commits/{root_sha}/file?path=bin.dat"
        ))
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(snap_bin["isBinary"], true);
        assert_eq!(snap_bin["content"], "");
        assert_eq!(snap_bin["encoding"], "binary");
        assert_eq!(snap_bin["lineEnding"], "none");

        // 4. Compare two commits + compare/diff
        let (st, cmp) = get_json(format!(
            "/api/room/{room_id}/workspace/git/compare?base={root_sha}&head={main_sha}"
        ))
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(cmp["rootId"], "main");
        assert_eq!(cmp["baseSha"], root_sha);
        assert_eq!(cmp["headSha"], main_sha);
        assert_eq!(cmp["headIsWorking"], false);
        assert_eq!(cmp["baseCommit"]["sha"], root_sha);
        assert_eq!(cmp["headCommit"]["sha"], main_sha);
        assert_eq!(cmp["totalFiles"], 2);
        assert!(cmp["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["path"] == "src/renamed.rs" && f["oldPath"] == "src/orig.rs"));

        let (st, cmp_diff) = get_json(format!(
            "/api/room/{room_id}/workspace/git/compare/diff?base={root_sha}&head={main_sha}&path=src/renamed.rs"
        ))
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(cmp_diff["headIsWorking"], false);
        assert_eq!(cmp_diff["oldPath"], "src/orig.rs");
        assert_eq!(cmp_diff["languageHint"], "rust");
        assert!(cmp_diff["unifiedDiff"]
            .as_str()
            .unwrap()
            .contains("println!(\"v2\")"));

        // 5. Compare commit -> WORKING + compare/diff on untracked file
        let (st, cmp_work) = get_json(format!(
            "/api/room/{room_id}/workspace/git/compare?base={merge_sha}&head=WORKING"
        ))
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(cmp_work["headIsWorking"], true);
        assert!(cmp_work["headSha"].is_null());
        assert!(cmp_work["headCommit"].is_null());
        let files = cmp_work["files"].as_array().unwrap();
        let untracked_txt = files.iter().find(|f| f["path"] == "untracked.txt").unwrap();
        assert_eq!(untracked_txt["insertions"], 2);
        assert_eq!(untracked_txt["deletions"], 0);
        assert_eq!(untracked_txt["isBinary"], false);
        let untracked_bin = files.iter().find(|f| f["path"] == "untracked.bin").unwrap();
        assert_eq!(untracked_bin["isBinary"], true);
        assert!(untracked_bin["insertions"].is_null());

        let (st, work_diff) = get_json(format!(
            "/api/room/{room_id}/workspace/git/compare/diff?base={merge_sha}&head=WORKING&path=untracked.txt"
        ))
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(work_diff["headIsWorking"], true);
        assert!(work_diff["headSha"].is_null());
        assert_eq!(work_diff["originalExists"], false);
        assert_eq!(work_diff["modifiedExists"], true);
        assert_eq!(work_diff["modifiedContent"], "line1\nline2\n");

        // 6. Negative error contracts (422 / 404 / 403)
        let too_many_branches = (0..21)
            .map(|i| format!("b{i}"))
            .collect::<Vec<_>>()
            .join(",");
        let long_author = "a".repeat(201);
        for bad_uri in [
            format!("/api/room/{room_id}/workspace/git/log?branches={too_many_branches}"),
            format!("/api/room/{room_id}/workspace/git/log?order=invalid"),
            format!("/api/room/{room_id}/workspace/git/log?first_parent=maybe"),
            format!("/api/room/{room_id}/workspace/git/log?author={long_author}"),
            format!("/api/room/{room_id}/workspace/git/commits/{merge_sha}?parent_index=2"),
            format!("/api/room/{room_id}/workspace/git/commits/{merge_sha}?parent_index=-1"),
            format!("/api/room/{room_id}/workspace/git/commits/{root_sha}?parent_index=1"),
            format!(
                "/api/room/{room_id}/workspace/git/commits/{merge_sha}/diff?path=main_only.txt&parent_index=2"
            ),
            format!("/api/room/{room_id}/workspace/git/commits/{root_sha}/file"),
            format!("/api/room/{room_id}/workspace/git/compare?base={root_sha}"),
            format!("/api/room/{room_id}/workspace/git/compare?head={main_sha}"),
            format!(
                "/api/room/{room_id}/workspace/git/compare/diff?base={root_sha}&head={main_sha}"
            ),
        ] {
            let (st, err) = get_json(bad_uri.clone()).await;
            assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "uri={bad_uri}");
            assert_eq!(err["code"], "validation_error", "uri={bad_uri}");
        }

        for (uri, expected_status, expected_code) in [
            (
                format!("/api/room/{room_id}/workspace/git/log?branches=main,-bad"),
                StatusCode::UNPROCESSABLE_ENTITY,
                "workspace_git_invalid_ref",
            ),
            (
                format!("/api/room/{room_id}/workspace/git/log?branches=main,missing-br"),
                StatusCode::NOT_FOUND,
                "workspace_git_ref_not_found",
            ),
            (
                format!("/api/room/{room_id}/workspace/git/log?path=../secret"),
                StatusCode::UNPROCESSABLE_ENTITY,
                "workspace_path_invalid",
            ),
            (
                format!("/api/room/{room_id}/workspace/git/log?path=.git/config"),
                StatusCode::FORBIDDEN,
                "workspace_path_forbidden",
            ),
            (
                format!("/api/room/{room_id}/workspace/git/commits/{root_sha}/file?path=nope.txt"),
                StatusCode::NOT_FOUND,
                "workspace_file_not_found",
            ),
            (
                format!(
                    "/api/room/{room_id}/workspace/git/commits/{root_sha}/file?path=.git/config"
                ),
                StatusCode::FORBIDDEN,
                "workspace_path_forbidden",
            ),
            (
                format!(
                    "/api/room/{room_id}/workspace/git/commits/{root_sha}/file?path=../secret"
                ),
                StatusCode::UNPROCESSABLE_ENTITY,
                "workspace_path_invalid",
            ),
            (
                format!("/api/room/{room_id}/workspace/git/compare?base=HEAD&head={main_sha}"),
                StatusCode::UNPROCESSABLE_ENTITY,
                "workspace_git_invalid_ref",
            ),
            (
                format!("/api/room/{room_id}/workspace/git/compare?base={root_sha}&head=working"),
                StatusCode::UNPROCESSABLE_ENTITY,
                "workspace_git_invalid_ref",
            ),
            (
                format!(
                    "/api/room/{room_id}/workspace/git/compare?base=0000000000000000000000000000000000000000&head={main_sha}"
                ),
                StatusCode::NOT_FOUND,
                "workspace_git_commit_not_found",
            ),
            (
                format!(
                    "/api/room/{room_id}/workspace/git/compare/diff?base={merge_sha}&head=WORKING&path=../secret"
                ),
                StatusCode::UNPROCESSABLE_ENTITY,
                "workspace_path_invalid",
            ),
            (
                format!(
                    "/api/room/{room_id}/workspace/git/compare/diff?base={merge_sha}&head=WORKING&path=.git/config"
                ),
                StatusCode::FORBIDDEN,
                "workspace_path_forbidden",
            ),
            (
                format!(
                    "/api/room/{room_id}/workspace/git/compare/diff?base={merge_sha}&head=WORKING&path=missing.txt"
                ),
                StatusCode::NOT_FOUND,
                "workspace_file_not_found",
            ),
        ] {
            let (st, err) = get_json(uri.clone()).await;
            assert_eq!(st, expected_status, "uri={uri}");
            assert_eq!(err["code"], expected_code, "uri={uri}");
        }
    }

    #[tokio::test]
    async fn workspace_git_stage2_full_workflow_http_routes() {
        use axum::body::Body;
        use axum::http::{Method, Request};
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use std::process::Command;
        use tempfile::tempdir;

        let run_git = |cwd: &std::path::Path, args: &[&str]| -> String {
            let output = Command::new("git")
                .current_dir(cwd)
                .args(args)
                .output()
                .expect("git must run");
            assert!(
                output.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        };

        let dir = tempdir().unwrap();
        let bare = dir.path().join("origin.git");
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        run_git(dir.path(), &["init", "--bare", "-b", "main", "origin.git"]);
        run_git(&repo, &["init", "-b", "main"]);
        run_git(&repo, &["config", "user.email", "tester@example.com"]);
        run_git(&repo, &["config", "user.name", "Tester"]);
        std::fs::write(repo.join("shared.txt"), "base\nline2\n").unwrap();
        run_git(&repo, &["add", "."]);
        run_git(&repo, &["commit", "-m", "init"]);
        let base_sha = run_git(&repo, &["rev-parse", "HEAD"]);
        run_git(&repo, &["remote", "add", "origin", &bare.to_string_lossy()]);
        run_git(&repo, &["push", "-u", "origin", "main"]);

        let db = dir.path().join("stage2.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage,
        )
        .unwrap();
        let app = crate::build_app(state);

        let send_json = |method: Method, uri: String, body: Option<Value>| {
            let app = app.clone();
            async move {
                let mut builder = Request::builder().method(method).uri(&uri);
                let req = if let Some(b) = body {
                    builder = builder.header(header::CONTENT_TYPE, "application/json");
                    builder.body(Body::from(b.to_string())).unwrap()
                } else {
                    builder.body(Body::empty()).unwrap()
                };
                let resp = app.oneshot(req).await.unwrap();
                let status = resp.status();
                let val: Value = serde_json::from_slice(
                    &axum::body::to_bytes(resp.into_body(), usize::MAX)
                        .await
                        .unwrap(),
                )
                .unwrap();
                (status, val)
            }
        };

        let (st, room) = send_json(
            Method::POST,
            "/api/room".into(),
            Some(json!({"name": "s2-room", "workspacePath": repo.to_string_lossy()})),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let room_id = room["id"].as_str().unwrap().to_string();

        // 1. GET /git/remotes
        let (st, remotes) = send_json(
            Method::GET,
            format!("/api/room/{room_id}/workspace/git/remotes"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(remotes["rootId"], "main");
        assert_eq!(remotes["remotes"][0]["name"], "origin");
        assert!(remotes["remotes"][0]["fetchUrl"].is_string());
        assert!(remotes["remotes"][0]["pushUrl"].is_string());

        // 2. Stash push (-u) -> GET stashes / detail / diff -> apply -> drop
        std::fs::write(repo.join("shared.txt"), "stashed\nline2\n").unwrap();
        std::fs::write(repo.join("extra.txt"), "u1\nu2\n").unwrap();
        let (st, sp) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/stash/push"),
            Some(json!({"message": "wip stash", "includeUntracked": true})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(sp["operation"], "stash-push");

        let (st, stashes) = send_json(
            Method::GET,
            format!("/api/room/{room_id}/workspace/git/stashes"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(stashes["stashes"].as_array().unwrap().len(), 1);
        assert_eq!(stashes["stashes"][0]["index"], 0);
        assert_eq!(stashes["stashes"][0]["selector"], "stash@{0}");
        assert_eq!(stashes["stashes"][0]["parentSha"], base_sha);
        assert_eq!(stashes["stashes"][0]["branchName"], "main");

        let (st, st_detail) = send_json(
            Method::GET,
            format!("/api/room/{room_id}/workspace/git/stashes/0"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(st_detail["totalFiles"], 2);
        assert!(st_detail["files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["path"] == "extra.txt" && f["status"] == "?"));

        let (st, st_diff) = send_json(
            Method::GET,
            format!("/api/room/{room_id}/workspace/git/stashes/0/diff?path=extra.txt"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(st_diff["selector"], "stash@{0}");
        assert_eq!(st_diff["status"], "?");
        assert_eq!(st_diff["modifiedContent"], "u1\nu2\n");

        let (st, applied) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/stash/apply"),
            Some(json!({"index": 0})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(applied["operation"], "stash-apply");

        send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/discard"),
            Some(json!({"paths": ["shared.txt", "extra.txt"]})),
        )
        .await;
        let (st, branched) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/stash/branch"),
            Some(json!({"index": 0, "name": "stash-br"})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(branched["operation"], "stash-branch");
        assert_eq!(branched["headBranch"], "stash-br");

        send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/stash/push"),
            Some(json!({"includeUntracked": true})),
        )
        .await;
        let (st, dropped) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/stash/drop"),
            Some(json!({"index": 0})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(dropped["operation"], "stash-drop");

        send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/checkout"),
            Some(json!({"ref": "main"})),
        )
        .await;

        // 3. Tag create (annotated with slash + push), GET /tag?name=, tag/push, tag/delete (remote)
        let (st, tag_created) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/tags"),
            Some(json!({
                "name": "release/v1.0",
                "targetSha": &base_sha[..8],
                "annotated": true,
                "message": "Release 1.0",
                "push": true,
                "remote": "origin"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(tag_created["operation"], "tag-create");

        let (st, dup_tag) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/tags"),
            Some(json!({"name": "release/v1.0"})),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(dup_tag["code"], "workspace_git_tag_exists");

        let (st, tag_detail) = send_json(
            Method::GET,
            format!("/api/room/{room_id}/workspace/git/tag?name=release%2Fv1.0"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(tag_detail["name"], "release/v1.0");
        assert_eq!(tag_detail["fullName"], "refs/tags/release/v1.0");
        assert_eq!(tag_detail["isAnnotated"], true);
        assert_eq!(tag_detail["targetSha"], base_sha);
        assert_eq!(tag_detail["message"], "Release 1.0");

        let (st, tag_pushed) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/tag/push"),
            Some(json!({"name": "release/v1.0", "remote": "origin"})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(tag_pushed["operation"], "tag-push");

        let (st, tag_deleted) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/tag/delete"),
            Some(json!({"name": "release/v1.0", "deleteRemote": true, "remote": "origin"})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(tag_deleted["operation"], "tag-delete");

        // 4. Add a second commit so amend keeps common ancestor with stash-br, then push forceWithLease.
        std::fs::write(repo.join("second.txt"), "second\n").unwrap();
        run_git(&repo, &["add", "second.txt"]);
        run_git(&repo, &["commit", "-m", "second commit"]);
        run_git(&repo, &["push"]);

        let (st, amended) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/commit"),
            Some(json!({"message": "second amended", "amend": true})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let amended_sha = amended["headSha"].as_str().unwrap().to_string();

        let (st, lease_pushed) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/push"),
            Some(json!({"forceWithLease": true})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(lease_pushed["operation"], "push");

        let (st, detached) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/checkout"),
            Some(json!({"ref": &amended_sha[..8], "detach": true})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert!(detached["headBranch"].is_null());

        send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/checkout"),
            Some(json!({"ref": "main"})),
        )
        .await;

        let (st, renamed) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/branch/rename"),
            Some(json!({"oldName": "stash-br", "newName": "topic-renamed"})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(renamed["operation"], "branch-rename");

        let (st, bp) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/branch/push"),
            Some(json!({"name": "topic-renamed", "remote": "origin", "setUpstream": true})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(bp["operation"], "branch-push");

        let (st, drb) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/remote-branch/delete"),
            Some(json!({"remote": "origin", "branch": "topic-renamed"})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(drb["operation"], "remote-branch-delete");

        // Create a commit on topic-renamed, merge by SHA, revert, then force-delete branch.
        send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/checkout"),
            Some(json!({"ref": "topic-renamed"})),
        )
        .await;
        std::fs::write(repo.join("rev.txt"), "revert me\n").unwrap();
        run_git(&repo, &["add", "rev.txt"]);
        run_git(&repo, &["commit", "-m", "add rev"]);
        let rev_sha = run_git(&repo, &["rev-parse", "HEAD"]);
        send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/checkout"),
            Some(json!({"ref": "main"})),
        )
        .await;
        let (st, merged_sha) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/merge"),
            Some(json!({"ref": &rev_sha})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(merged_sha["operation"], "merge");

        let (st, reverted) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/revert"),
            Some(json!({"sha": &rev_sha})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(reverted["operation"], "revert");

        let (st, force_del) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/branch/delete"),
            Some(json!({"name": "topic-renamed", "force": true})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(force_del["operation"], "branch-delete");

        // Rebase conflict -> resolve -> continue -> reset hard.
        let diverge_sha = run_git(&repo, &["rev-parse", "HEAD"]);
        run_git(&repo, &["checkout", "-b", "rb-side", &diverge_sha]);
        std::fs::write(repo.join("shared.txt"), "side\nline2\n").unwrap();
        run_git(&repo, &["add", "shared.txt"]);
        run_git(&repo, &["commit", "-m", "side shared"]);
        run_git(&repo, &["checkout", "main"]);
        std::fs::write(repo.join("shared.txt"), "main\nline2\n").unwrap();
        run_git(&repo, &["add", "shared.txt"]);
        run_git(&repo, &["commit", "-m", "main shared"]);
        let main_tip = run_git(&repo, &["rev-parse", "HEAD"]);
        run_git(&repo, &["checkout", "rb-side"]);

        let (st, rb_conflict) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/rebase"),
            Some(json!({"ref": "main"})),
        )
        .await;
        assert_eq!(st, StatusCode::CONFLICT);
        assert_eq!(rb_conflict["code"], "workspace_git_conflict");

        std::fs::write(repo.join("shared.txt"), "resolved\nline2\n").unwrap();
        send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/stage"),
            Some(json!({"paths": ["shared.txt"]})),
        )
        .await;
        let (st, cont) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/continue"),
            Some(json!({})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(cont["operation"], "continue");
        assert!(cont["inProgressOp"].is_null());

        let (st, reset_res) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/workspace/git/reset"),
            Some(json!({"sha": &main_tip, "mode": "hard"})),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(reset_res["operation"], "reset");
        assert_eq!(reset_res["headSha"], main_tip);

        // 5. Negative HTTP contracts: 422 / 404 / 409
        for (method, uri, body, expected_status, expected_code) in [
            (
                Method::GET,
                format!("/api/room/{room_id}/workspace/git/stashes/abc"),
                None,
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation_error",
            ),
            (
                Method::GET,
                format!("/api/room/{room_id}/workspace/git/stashes/1000"),
                None,
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation_error",
            ),
            (
                Method::GET,
                format!("/api/room/{room_id}/workspace/git/stashes/0"),
                None,
                StatusCode::NOT_FOUND,
                "workspace_git_stash_not_found",
            ),
            (
                Method::GET,
                format!("/api/room/{room_id}/workspace/git/tag"),
                None,
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation_error",
            ),
            (
                Method::GET,
                format!("/api/room/{room_id}/workspace/git/tag?name=-bad"),
                None,
                StatusCode::UNPROCESSABLE_ENTITY,
                "workspace_git_invalid_ref",
            ),
            (
                Method::POST,
                format!("/api/room/{room_id}/workspace/git/push"),
                Some(json!({"force": true})),
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation_error",
            ),
            (
                Method::POST,
                format!("/api/room/{room_id}/workspace/git/reset"),
                Some(json!({"sha": &main_tip, "mode": "invalid"})),
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation_error",
            ),
            (
                Method::POST,
                format!("/api/room/{room_id}/workspace/git/tags"),
                Some(json!({"name": "no-msg", "annotated": true})),
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation_error",
            ),
            (
                Method::POST,
                format!("/api/room/{room_id}/workspace/git/continue"),
                Some(json!({})),
                StatusCode::CONFLICT,
                "workspace_git_no_op_in_progress",
            ),
        ] {
            let (st, err) = send_json(method, uri.clone(), body).await;
            assert_eq!(st, expected_status, "uri={uri}");
            assert_eq!(err["code"], expected_code, "uri={uri}");
        }
    }

    #[tokio::test]
    async fn workspace_git_checked_out_worktree_metadata_http_contract() {
        use axum::body::Body;
        use axum::http::{Method, Request};
        use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
        use std::process::Command;
        use tempfile::tempdir;

        let run_git = |cwd: &std::path::Path, args: &[&str]| -> String {
            let output = Command::new("git")
                .current_dir(cwd)
                .args(args)
                .output()
                .expect("git must run");
            assert!(
                output.status.success(),
                "git {args:?} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        };

        let dir = tempdir().unwrap();
        let bare = dir.path().join("origin.git");
        let repo = dir.path().join("demo-repo");
        let ext_wt = dir.path().join("ext-wt-dir");
        std::fs::create_dir_all(&repo).unwrap();

        run_git(dir.path(), &["init", "--bare", "-b", "main", "origin.git"]);
        run_git(&repo, &["init", "-b", "main"]);
        run_git(&repo, &["config", "user.email", "tester@example.com"]);
        run_git(&repo, &["config", "user.name", "Tester"]);
        std::fs::write(repo.join("readme.md"), "hello\n").unwrap();
        run_git(&repo, &["add", "."]);
        run_git(&repo, &["commit", "-m", "initial"]);
        let head_sha = run_git(&repo, &["rev-parse", "HEAD"]);
        run_git(&repo, &["remote", "add", "origin", &bare.to_string_lossy()]);
        run_git(&repo, &["push", "-u", "origin", "main"]);
        run_git(&repo, &["tag", "v1.0", &head_sha]);
        run_git(&repo, &["branch", "idle-branch", &head_sha]);
        run_git(
            &repo,
            &[
                "worktree",
                "add",
                "-b",
                "ext-manual",
                &ext_wt.to_string_lossy(),
            ],
        );

        let db = dir.path().join("stage3_wt.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));
        let state = AppState::new(
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static")),
            storage,
        )
        .unwrap();
        let app = crate::build_app(state);

        let send_json = |method: Method, uri: String, body: Option<Value>| {
            let app = app.clone();
            async move {
                let mut builder = Request::builder().method(method).uri(&uri);
                let req = if let Some(b) = body {
                    builder = builder.header(header::CONTENT_TYPE, "application/json");
                    builder.body(Body::from(b.to_string())).unwrap()
                } else {
                    builder.body(Body::empty()).unwrap()
                };
                let resp = app.oneshot(req).await.unwrap();
                let status = resp.status();
                let val: Value = serde_json::from_slice(
                    &axum::body::to_bytes(resp.into_body(), usize::MAX)
                        .await
                        .unwrap(),
                )
                .unwrap();
                (status, val)
            }
        };

        let (st, room) = send_json(
            Method::POST,
            "/api/room".into(),
            Some(json!({"name": "s3-room", "workspacePath": repo.to_string_lossy()})),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let room_id = room["id"].as_str().unwrap().to_string();

        // Create an active Conflua worktree channel.
        let (st, ch) = send_json(
            Method::POST,
            format!("/api/room/{room_id}/channel"),
            Some(json!({
                "name": "UI Collab",
                "useWorktree": true,
                "worktreeName": "ui-collab",
                "baseBranch": "main"
            })),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED);
        let ch_id = ch["id"].as_str().unwrap().to_string();
        let ch_branch = ch["branch"].as_str().unwrap().to_string();
        let ch_root_id = format!("channel:{ch_id}");

        // 1. Main root perspective: GET /git/refs, /git/log, /git/commits/{sha}
        let (st, refs_main) = send_json(
            Method::GET,
            format!("/api/room/{room_id}/workspace/git/refs?root_id=main"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let ref_items = refs_main["refs"].as_array().unwrap();
        let main_item = ref_items.iter().find(|r| r["name"] == "main").unwrap();
        assert_eq!(
            main_item["checkedOutWorktree"],
            json!({
                "rootId": "main",
                "channelId": null,
                "channelName": null,
                "label": "demo-repo",
                "isMain": true,
                "isCurrentRoot": true
            })
        );

        let ch_item = ref_items.iter().find(|r| r["name"] == ch_branch).unwrap();
        assert_eq!(
            ch_item["checkedOutWorktree"],
            json!({
                "rootId": ch_root_id,
                "channelId": ch_id,
                "channelName": "UI Collab",
                "label": "UI Collab",
                "isMain": false,
                "isCurrentRoot": false
            })
        );

        let ext_item = ref_items
            .iter()
            .find(|r| r["name"] == "ext-manual")
            .unwrap();
        assert_eq!(ext_item["checkedOutWorktree"]["channelId"], Value::Null);
        assert_eq!(ext_item["checkedOutWorktree"]["channelName"], Value::Null);
        assert_eq!(ext_item["checkedOutWorktree"]["label"], "ext-wt-dir");
        assert_eq!(ext_item["checkedOutWorktree"]["isMain"], false);
        assert_eq!(ext_item["checkedOutWorktree"]["isCurrentRoot"], false);

        for name in ["idle-branch", "origin/main", "v1.0"] {
            let item = ref_items.iter().find(|r| r["name"] == name).unwrap();
            assert!(
                item.get("checkedOutWorktree").is_none(),
                "ref={name} must omit checkedOutWorktree"
            );
        }

        let (st, log_main) = send_json(
            Method::GET,
            format!("/api/room/{room_id}/workspace/git/log?root_id=main"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let log_refs = log_main["commits"][0]["refs"].as_array().unwrap();
        assert_eq!(
            log_refs.iter().find(|r| r["name"] == ch_branch).unwrap()["checkedOutWorktree"]
                ["channelId"],
            ch_id
        );
        assert!(log_refs
            .iter()
            .find(|r| r["name"] == "origin/main")
            .unwrap()
            .get("checkedOutWorktree")
            .is_none());

        let (st, detail_main) = send_json(
            Method::GET,
            format!("/api/room/{room_id}/workspace/git/commits/{head_sha}?root_id=main"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let detail_refs = detail_main["refs"].as_array().unwrap();
        assert_eq!(
            detail_refs.iter().find(|r| r["name"] == ch_branch).unwrap()["checkedOutWorktree"]
                ["rootId"],
            ch_root_id
        );
        assert!(detail_refs
            .iter()
            .find(|r| r["name"] == "v1.0")
            .unwrap()
            .get("checkedOutWorktree")
            .is_none());

        // 2. Worktree channel perspective flips isCurrentRoot.
        let encoded_root = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("root_id", &ch_root_id)
            .finish();
        let (st, refs_wt) = send_json(
            Method::GET,
            format!("/api/room/{room_id}/workspace/git/refs?{encoded_root}"),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::OK);
        let wt_items = refs_wt["refs"].as_array().unwrap();
        assert_eq!(
            wt_items.iter().find(|r| r["name"] == ch_branch).unwrap()["checkedOutWorktree"]
                ["isCurrentRoot"],
            true
        );
        assert_eq!(
            wt_items.iter().find(|r| r["name"] == "main").unwrap()["checkedOutWorktree"]
                ["isCurrentRoot"],
            false
        );
        assert_eq!(
            wt_items.iter().find(|r| r["name"] == "main").unwrap()["checkedOutWorktree"]["isMain"],
            true
        );
    }
}
