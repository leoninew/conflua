pub mod members;
pub mod messages;
pub mod misc;
pub mod rooms;
pub mod runtimes;
pub mod tasks;

use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};

use crate::state::AppState;

pub async fn get_app_info(State(state): State<AppState>) -> Json<Value> {
    Json(json!({
        "version": state.config.version,
        "sessionNameMaxLength": state.config.session_name_max_length,
        "remoteAccessVisible": state.config.remote_access_visible && state.remote_access.is_enabled(),
    }))
}

pub(crate) fn normalize_ws_path(raw: &str) -> String {
    let trimmed = raw.trim().replace('\\', "/");
    let stripped = trimmed.trim_end_matches('/');
    if stripped.is_empty() {
        "/".to_string()
    } else if stripped.len() == 2 && stripped.as_bytes()[1] == b':' {
        format!("{stripped}/")
    } else {
        stripped.to_string()
    }
}
