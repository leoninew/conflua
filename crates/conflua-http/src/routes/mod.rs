pub mod direct;
pub mod members;
pub mod messages;
pub mod misc;
pub mod rooms;
pub mod runtimes;
pub mod tasks;

use axum::extract::{Extension, State};
use axum::Json;
use serde_json::{json, Value};

use crate::state::AppState;

pub async fn get_app_info(
    State(state): State<AppState>,
    remote_ctx: Option<Extension<conflua_remote::RemoteRequestContext>>,
) -> Json<Value> {
    let remote_access_visible = state.config.remote_access_visible
        && state.remote_manager.is_some()
        && remote_ctx.is_none();
    Json(json!({
        "version": state.config.version,
        "sessionNameMaxLength": state.config.session_name_max_length,
        "remoteAccessVisible": remote_access_visible,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use conflua_remote::{AccessMode, RemoteRequestContext};
    use conflua_storage::{migrate_sqlite, open_sqlite_pool, DbPool, Storage};
    use tempfile::tempdir;
    use tower::ServiceExt;

    #[tokio::test]
    async fn app_info_remote_access_visibility_matches_python_contract() {
        let dir = tempdir().unwrap();
        let db = dir.path().join("app_info.db");
        let pool = open_sqlite_pool(Some(&db), 5000, 4).await.unwrap();
        migrate_sqlite(&pool).await.unwrap();
        let storage = Storage::new(DbPool::Sqlite(pool));

        // 1. Without remote_manager mounted -> false even when config flag is true.
        let mut cfg =
            crate::state::AppConfig::new(dir.path().to_path_buf(), dir.path().join("static"));
        cfg.remote_access_visible = true;
        let state_no_mgr = AppState::new(cfg.clone(), storage.clone()).unwrap();
        let app_no_mgr = crate::build_app(state_no_mgr);
        let resp = app_no_mgr
            .oneshot(
                Request::builder()
                    .uri("/api/app")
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
        assert_eq!(body["remoteAccessVisible"], false);

        // 2. With remote_manager mounted (disabled by default: enabled=false, lan_enabled=false):
        // local request sees true so the user can configure & enable remote access!
        let base_state = AppState::new(cfg, storage).unwrap();
        let handle =
            crate::prepare_remote_access(dir.path(), base_state.preferences.clone(), false)
                .await
                .unwrap();
        let state = base_state
            .with_remote_access(handle.port())
            .with_remote_manager(handle.manager().clone());
        let app = crate::build_app(state);

        let local_resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/app")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(local_resp.status(), StatusCode::OK);
        let local_body: Value = serde_json::from_slice(
            &axum::body::to_bytes(local_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(local_body["remoteAccessVisible"], true);

        // 3. Same app with RemoteRequestContext extension (LAN/Gate remote request) -> false!
        let mut remote_req = Request::builder()
            .uri("/api/app")
            .body(Body::empty())
            .unwrap();
        remote_req.extensions_mut().insert(RemoteRequestContext {
            access_mode: AccessMode::Lan,
        });
        let remote_resp = app.oneshot(remote_req).await.unwrap();
        assert_eq!(remote_resp.status(), StatusCode::OK);
        let remote_body: Value = serde_json::from_slice(
            &axum::body::to_bytes(remote_resp.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(remote_body["remoteAccessVisible"], false);
    }
}
