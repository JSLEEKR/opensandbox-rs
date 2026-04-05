//! Health check and metrics endpoints.

use std::sync::Arc;

use axum::extract::State;
use axum::Json;

use crate::metrics;
use crate::sandbox::manager::SandboxManager;
use crate::sandbox::types::{HealthResponse, SystemMetrics};

/// GET /health — Health check endpoint.
pub async fn health_check(
    State(manager): State<Arc<SandboxManager>>,
) -> Json<HealthResponse> {
    Json(HealthResponse {
        status: "ok".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        uptime_secs: manager.uptime_secs(),
        sandbox_count: manager.sandbox_count(),
    })
}

/// GET /metrics — System metrics endpoint.
pub async fn get_metrics(
    State(manager): State<Arc<SandboxManager>>,
) -> Json<SystemMetrics> {
    Json(metrics::collect_metrics(manager.sandbox_count()))
}

/// GET /ping — Simple ping endpoint.
pub async fn ping() -> &'static str {
    "pong"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn test_manager() -> Arc<SandboxManager> {
        let mut config = Config::default();
        let tmp = tempfile::TempDir::new().unwrap();
        config.sandbox.base_dir = tmp.keep();
        Arc::new(SandboxManager::new(config).unwrap())
    }

    #[tokio::test]
    async fn test_health_check() {
        let manager = test_manager();
        let response = health_check(State(manager)).await;
        assert_eq!(response.status, "ok");
        assert_eq!(response.version, env!("CARGO_PKG_VERSION"));
    }

    #[tokio::test]
    async fn test_get_metrics() {
        let manager = test_manager();
        let response = get_metrics(State(manager)).await;
        assert_eq!(response.sandbox_count, 0);
        assert!(response.cpu_count >= 1);
    }

    #[tokio::test]
    async fn test_ping() {
        let result = ping().await;
        assert_eq!(result, "pong");
    }
}
