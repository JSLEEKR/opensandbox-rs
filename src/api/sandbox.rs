//! Sandbox CRUD API endpoints.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use uuid::Uuid;

use crate::error::AppResult;
use crate::sandbox::manager::SandboxManager;
use crate::sandbox::types::*;

/// POST /v1/sandboxes — Create a new sandbox.
pub async fn create_sandbox(
    State(manager): State<Arc<SandboxManager>>,
    Json(request): Json<CreateSandboxRequest>,
) -> AppResult<(StatusCode, Json<CreateSandboxResponse>)> {
    let response = manager.create_sandbox(request).await?;
    Ok((StatusCode::ACCEPTED, Json(response)))
}

/// GET /v1/sandboxes — List sandboxes.
pub async fn list_sandboxes(
    State(manager): State<Arc<SandboxManager>>,
    Query(query): Query<ListSandboxesQuery>,
) -> AppResult<Json<Vec<Sandbox>>> {
    let sandboxes = manager
        .list_sandboxes(
            query.state.as_deref(),
            query.metadata_key.as_deref(),
            query.metadata_value.as_deref(),
            query.limit,
            query.offset,
        )
        .await?;
    Ok(Json(sandboxes))
}

/// GET /v1/sandboxes/:id — Get sandbox details.
pub async fn get_sandbox(
    State(manager): State<Arc<SandboxManager>>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Sandbox>> {
    let sandbox = manager.get_sandbox(id).await?;
    Ok(Json(sandbox))
}

/// DELETE /v1/sandboxes/:id — Delete a sandbox.
pub async fn delete_sandbox(
    State(manager): State<Arc<SandboxManager>>,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    manager.delete_sandbox(id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// POST /v1/sandboxes/:id/pause — Pause a sandbox.
pub async fn pause_sandbox(
    State(manager): State<Arc<SandboxManager>>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Sandbox>> {
    let sandbox = manager.pause_sandbox(id).await?;
    Ok(Json(sandbox))
}

/// POST /v1/sandboxes/:id/resume — Resume a sandbox.
pub async fn resume_sandbox(
    State(manager): State<Arc<SandboxManager>>,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Sandbox>> {
    let sandbox = manager.resume_sandbox(id).await?;
    Ok(Json(sandbox))
}

/// POST /v1/sandboxes/:id/renew-expiration — Renew sandbox expiration.
pub async fn renew_expiration(
    State(manager): State<Arc<SandboxManager>>,
    Path(id): Path<Uuid>,
    Json(request): Json<RenewExpirationRequest>,
) -> AppResult<Json<Sandbox>> {
    let sandbox = manager.renew_expiration(id, request.timeout).await?;
    Ok(Json(sandbox))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use std::collections::HashMap;

    fn test_manager() -> Arc<SandboxManager> {
        let mut config = Config::default();
        let tmp = tempfile::TempDir::new().unwrap();
        config.sandbox.base_dir = tmp.keep();
        config.sandbox.max_sandboxes = 10;
        Arc::new(SandboxManager::new(config).unwrap())
    }

    fn basic_request() -> CreateSandboxRequest {
        CreateSandboxRequest {
            entrypoint: vec![],
            timeout: Some(300),
            env: HashMap::new(),
            metadata: HashMap::new(),
            resource_limits: ResourceLimits::default(),
            working_dir: None,
        }
    }

    #[tokio::test]
    async fn test_create_sandbox_endpoint() {
        let manager = test_manager();
        let (status, Json(response)) = create_sandbox(
            State(manager.clone()),
            Json(basic_request()),
        )
        .await
        .unwrap();

        assert_eq!(status, StatusCode::ACCEPTED);
        assert_eq!(response.status.state, SandboxState::Running);
    }

    #[tokio::test]
    async fn test_list_sandboxes_endpoint() {
        let manager = test_manager();

        create_sandbox(State(manager.clone()), Json(basic_request()))
            .await
            .unwrap();
        create_sandbox(State(manager.clone()), Json(basic_request()))
            .await
            .unwrap();

        let query = ListSandboxesQuery {
            state: None,
            metadata_key: None,
            metadata_value: None,
            limit: 50,
            offset: 0,
        };

        let Json(sandboxes) = list_sandboxes(State(manager), Query(query))
            .await
            .unwrap();
        assert_eq!(sandboxes.len(), 2);
    }

    #[tokio::test]
    async fn test_get_sandbox_endpoint() {
        let manager = test_manager();
        let (_, Json(created)) = create_sandbox(
            State(manager.clone()),
            Json(basic_request()),
        )
        .await
        .unwrap();

        let Json(sandbox) = get_sandbox(State(manager), Path(created.id))
            .await
            .unwrap();
        assert_eq!(sandbox.id, created.id);
    }

    #[tokio::test]
    async fn test_get_nonexistent_sandbox_endpoint() {
        let manager = test_manager();
        let result = get_sandbox(State(manager), Path(Uuid::new_v4())).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_delete_sandbox_endpoint() {
        let manager = test_manager();
        let (_, Json(created)) = create_sandbox(
            State(manager.clone()),
            Json(basic_request()),
        )
        .await
        .unwrap();

        let status = delete_sandbox(State(manager.clone()), Path(created.id))
            .await
            .unwrap();
        assert_eq!(status, StatusCode::NO_CONTENT);

        let result = get_sandbox(State(manager), Path(created.id)).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_pause_resume_endpoint() {
        let manager = test_manager();
        let (_, Json(created)) = create_sandbox(
            State(manager.clone()),
            Json(basic_request()),
        )
        .await
        .unwrap();

        let Json(paused) = pause_sandbox(State(manager.clone()), Path(created.id))
            .await
            .unwrap();
        assert_eq!(paused.status.state, SandboxState::Paused);

        let Json(resumed) = resume_sandbox(State(manager), Path(created.id))
            .await
            .unwrap();
        assert_eq!(resumed.status.state, SandboxState::Running);
    }

    #[tokio::test]
    async fn test_renew_expiration_endpoint() {
        let manager = test_manager();
        let (_, Json(created)) = create_sandbox(
            State(manager.clone()),
            Json(basic_request()),
        )
        .await
        .unwrap();

        let Json(renewed) = renew_expiration(
            State(manager),
            Path(created.id),
            Json(RenewExpirationRequest { timeout: 7200 }),
        )
        .await
        .unwrap();

        assert!(renewed.expires_at.is_some());
    }

    #[tokio::test]
    async fn test_list_with_state_filter() {
        let manager = test_manager();

        let (_, Json(s1)) = create_sandbox(State(manager.clone()), Json(basic_request()))
            .await
            .unwrap();
        create_sandbox(State(manager.clone()), Json(basic_request()))
            .await
            .unwrap();

        pause_sandbox(State(manager.clone()), Path(s1.id))
            .await
            .unwrap();

        let query = ListSandboxesQuery {
            state: Some("paused".to_string()),
            metadata_key: None,
            metadata_value: None,
            limit: 50,
            offset: 0,
        };

        let Json(sandboxes) = list_sandboxes(State(manager), Query(query))
            .await
            .unwrap();
        assert_eq!(sandboxes.len(), 1);
        assert_eq!(sandboxes[0].status.state, SandboxState::Paused);
    }
}
