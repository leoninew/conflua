pub mod desktop_routes;
pub mod error;
pub mod ports;
pub mod remote_routes;
pub mod routes;
pub mod runtime_adapter;
pub mod state;

use axum::middleware;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;
use tower_http::services::{ServeDir, ServeFile};

pub use error::{request_id_middleware, AppError, RequestId};
pub use ports::{
    NoopRemoteAccessPort, NoopRuntimeAdapterPort, RemoteAccessPort, RuntimeAdapterPort,
};
pub use remote_routes::{
    prepare_remote_access, reject_remote_local_access, LiveRemoteAccessPort, RemoteAccessHandle,
};
pub use runtime_adapter::{start_live_runtimes, LiveRuntimeAdapter, RuntimeBackgroundHandle};
pub use state::{AppConfig, AppState};

async fn healthz(
    axum::extract::State(state): axum::extract::State<AppState>,
) -> Json<serde_json::Value> {
    Json(json!({
        "status": "ok",
        "version": state.config.version,
    }))
}

/// Build the full core Conflua Axum application (REST API + `/local/desktop/*` + static `web/dist`).
pub fn build_app(state: AppState) -> Router {
    let api = Router::new()
        .route("/app", get(routes::get_app_info))
        .merge(routes::rooms::router())
        .merge(routes::members::router())
        .merge(routes::messages::router())
        .merge(routes::tasks::router())
        .merge(routes::misc::router())
        .merge(routes::runtimes::router())
        .with_state(state.clone());

    let mut app = Router::new()
        .route("/healthz", get(healthz).with_state(state.clone()))
        .nest("/api", api);

    if let (Some(desktop_svc), Some(token)) = (&state.desktop, &state.desktop_token) {
        app = app.nest(
            "/local/desktop",
            desktop_routes::desktop_router(desktop_svc.clone(), token.clone())
                .layer(middleware::from_fn(reject_remote_local_access)),
        );
    }

    if let Some(remote_mgr) = &state.remote_manager {
        app = app
            .nest(
                "/local/remote-access",
                remote_routes::local_remote_access_router(remote_mgr.clone()),
            )
            .nest(
                "/local/remote-peers",
                remote_routes::local_remote_peers_router(remote_mgr.clone(), state.clone()),
            )
            .nest(
                "/local/remote-proxy",
                remote_routes::local_remote_proxy_router(remote_mgr.clone()),
            );
    }

    let static_dir = &state.config.static_dir;
    if static_dir.is_dir() {
        let index_file = static_dir.join("index.html");
        let serve = ServeDir::new(static_dir).fallback(ServeFile::new(index_file));
        app = app
            .route(
                "/",
                get(|| async { axum::response::Redirect::temporary("/static/") }),
            )
            .nest_service("/static", serve);
    }

    app.layer(middleware::from_fn(request_id_middleware))
}
