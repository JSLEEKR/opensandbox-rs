pub mod execution;
pub mod files;
pub mod health;
pub mod sandbox;

use std::sync::Arc;

use axum::routing::{delete, get, post};
use axum::Router;
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;

use crate::sandbox::manager::SandboxManager;

/// Build the full API router.
pub fn build_router(manager: Arc<SandboxManager>) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    // Auth middleware (reserved for future use)
    let _auth_enabled = manager.config().auth.enabled;
    let _api_key = manager.config().auth.api_key.clone();

    let v1_routes = Router::new()
        // Sandbox CRUD
        .route("/sandboxes", post(sandbox::create_sandbox))
        .route("/sandboxes", get(sandbox::list_sandboxes))
        .route("/sandboxes/{id}", get(sandbox::get_sandbox))
        .route("/sandboxes/{id}", delete(sandbox::delete_sandbox))
        .route("/sandboxes/{id}/pause", post(sandbox::pause_sandbox))
        .route("/sandboxes/{id}/resume", post(sandbox::resume_sandbox))
        .route(
            "/sandboxes/{id}/renew-expiration",
            post(sandbox::renew_expiration),
        )
        // Command execution
        .route("/sandboxes/{id}/command", post(execution::run_command))
        .route(
            "/sandboxes/{id}/command/stream",
            post(execution::run_command_stream),
        )
        // Code execution
        .route("/sandboxes/{id}/code", post(execution::run_code))
        // File operations
        .route("/sandboxes/{id}/files/info", get(files::get_file_info))
        .route(
            "/sandboxes/{id}/files/download",
            get(files::download_file),
        )
        .route("/sandboxes/{id}/files/upload", post(files::upload_file))
        .route("/sandboxes/{id}/files", delete(files::delete_file))
        .route("/sandboxes/{id}/files/mv", post(files::move_file))
        .route(
            "/sandboxes/{id}/files/replace",
            post(files::replace_in_file),
        )
        .route("/sandboxes/{id}/files/search", get(files::search_files))
        .route("/sandboxes/{id}/files/list", get(files::list_files))
        // Directory operations
        .route(
            "/sandboxes/{id}/directories",
            post(files::create_directory),
        )
        .route(
            "/sandboxes/{id}/directories",
            delete(files::delete_directory),
        );

    Router::new()
        .route("/ping", get(health::ping))
        .route("/health", get(health::health_check))
        .route("/metrics", get(health::get_metrics))
        .nest("/v1", v1_routes)
        .layer(cors)
        .layer(TraceLayer::new_for_http())
        .with_state(manager)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    fn test_manager() -> Arc<SandboxManager> {
        let mut config = Config::default();
        let tmp = tempfile::TempDir::new().unwrap();
        config.sandbox.base_dir = tmp.keep();
        Arc::new(SandboxManager::new(config).unwrap())
    }

    #[tokio::test]
    async fn test_ping_route() {
        let manager = test_manager();
        let app = build_router(manager);

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/ping")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_health_route() {
        let manager = test_manager();
        let app = build_router(manager);

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_metrics_route() {
        let manager = test_manager();
        let app = build_router(manager);

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/metrics")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_create_sandbox_route() {
        let manager = test_manager();
        let app = build_router(manager);

        let body = serde_json::json!({
            "entrypoint": [],
            "timeout": 300,
            "env": {},
            "metadata": {}
        });

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/v1/sandboxes")
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_string(&body).unwrap()))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::ACCEPTED);
    }

    #[tokio::test]
    async fn test_list_sandboxes_route() {
        let manager = test_manager();
        let app = build_router(manager);

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/v1/sandboxes")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_get_nonexistent_sandbox_route() {
        let manager = test_manager();
        let app = build_router(manager);

        let fake_id = uuid::Uuid::new_v4();
        let response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/v1/sandboxes/{}", fake_id))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn test_404_for_unknown_route() {
        let manager = test_manager();
        let app = build_router(manager);

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/v1/nonexistent")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
}
