pub mod desktop_routes;
pub mod error;
pub mod ports;
pub mod routes;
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
        .with_state(state.clone());

    let mut app = Router::new()
        .route("/healthz", get(healthz).with_state(state.clone()))
        .nest("/api", api);

    if let (Some(desktop_svc), Some(token)) = (&state.desktop, &state.desktop_token) {
        app = app.nest(
            "/local/desktop",
            desktop_routes::desktop_router(desktop_svc.clone(), token.clone()),
        );
    }

    let static_dir = &state.config.static_dir;
    if static_dir.is_dir() {
        let index_file = static_dir.join("index.html");
        let serve = ServeDir::new(static_dir).not_found_service(ServeFile::new(index_file));
        app = app
            .nest_service("/static", serve.clone())
            .fallback_service(serve);
    }

    app.layer(middleware::from_fn(request_id_middleware))
}
