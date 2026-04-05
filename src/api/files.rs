//! File operation API endpoints.

use std::sync::Arc;

use axum::extract::{Multipart, Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::sandbox::filesystem;
use crate::sandbox::manager::SandboxManager;
use crate::sandbox::types::*;

/// Query parameters for file info and download.
#[derive(Debug, serde::Deserialize)]
pub struct FilePathQuery {
    pub path: String,
}

/// GET /v1/sandboxes/:id/files/info — Get file metadata.
pub async fn get_file_info(
    State(manager): State<Arc<SandboxManager>>,
    Path(id): Path<Uuid>,
    Query(query): Query<FilePathQuery>,
) -> AppResult<Json<FileInfo>> {
    manager.ensure_executable(id).await?;
    let work_dir = manager.get_work_dir(id).await?;
    let info = filesystem::get_file_info(&work_dir, &query.path)?;
    Ok(Json(info))
}

/// GET /v1/sandboxes/:id/files/download — Download a file.
pub async fn download_file(
    State(manager): State<Arc<SandboxManager>>,
    Path(id): Path<Uuid>,
    Query(query): Query<FilePathQuery>,
) -> AppResult<impl IntoResponse> {
    manager.ensure_executable(id).await?;
    let work_dir = manager.get_work_dir(id).await?;
    let contents = filesystem::read_file(&work_dir, &query.path)?;

    let filename = std::path::Path::new(&query.path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "download".to_string());

    Ok((
        [
            (
                header::CONTENT_TYPE,
                "application/octet-stream".to_string(),
            ),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{}\"", filename),
            ),
        ],
        contents,
    ))
}

/// POST /v1/sandboxes/:id/files/upload — Upload a file via multipart.
pub async fn upload_file(
    State(manager): State<Arc<SandboxManager>>,
    Path(id): Path<Uuid>,
    mut multipart: Multipart,
) -> AppResult<StatusCode> {
    manager.ensure_executable(id).await?;
    let work_dir = manager.get_work_dir(id).await?;

    let mut file_path: Option<String> = None;
    let mut file_data: Option<Vec<u8>> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| AppError::BadRequest(format!("multipart error: {}", e)))?
    {
        let name = field.name().unwrap_or("").to_string();

        match name.as_str() {
            "path" => {
                let text = field
                    .text()
                    .await
                    .map_err(|e| AppError::BadRequest(format!("failed to read path: {}", e)))?;
                file_path = Some(text);
            }
            "file" => {
                let data = field
                    .bytes()
                    .await
                    .map_err(|e| AppError::BadRequest(format!("failed to read file: {}", e)))?;
                file_data = Some(data.to_vec());
            }
            _ => {}
        }
    }

    let path = file_path.ok_or_else(|| AppError::BadRequest("missing 'path' field".to_string()))?;
    let data = file_data.ok_or_else(|| AppError::BadRequest("missing 'file' field".to_string()))?;

    filesystem::write_file(&work_dir, &path, &data)?;

    Ok(StatusCode::CREATED)
}

/// DELETE /v1/sandboxes/:id/files — Delete a file.
pub async fn delete_file(
    State(manager): State<Arc<SandboxManager>>,
    Path(id): Path<Uuid>,
    Query(query): Query<FilePathQuery>,
) -> AppResult<StatusCode> {
    manager.ensure_executable(id).await?;
    let work_dir = manager.get_work_dir(id).await?;
    filesystem::delete_file(&work_dir, &query.path)?;
    Ok(StatusCode::NO_CONTENT)
}

/// POST /v1/sandboxes/:id/files/mv — Move/rename a file.
pub async fn move_file(
    State(manager): State<Arc<SandboxManager>>,
    Path(id): Path<Uuid>,
    Json(request): Json<MoveFileRequest>,
) -> AppResult<StatusCode> {
    manager.ensure_executable(id).await?;
    let work_dir = manager.get_work_dir(id).await?;
    filesystem::move_file(&work_dir, &request.src, &request.dest)?;
    Ok(StatusCode::OK)
}

/// POST /v1/sandboxes/:id/files/replace — Replace text in files.
pub async fn replace_in_file(
    State(manager): State<Arc<SandboxManager>>,
    Path(id): Path<Uuid>,
    Query(query): Query<FilePathQuery>,
    Json(request): Json<ReplaceRequest>,
) -> AppResult<Json<ReplaceResponse>> {
    manager.ensure_executable(id).await?;
    let work_dir = manager.get_work_dir(id).await?;
    let count = filesystem::replace_in_file(&work_dir, &query.path, &request.old, &request.new)?;
    Ok(Json(ReplaceResponse { replacements: count }))
}

/// GET /v1/sandboxes/:id/files/search — Search files by glob pattern.
pub async fn search_files(
    State(manager): State<Arc<SandboxManager>>,
    Path(id): Path<Uuid>,
    Query(query): Query<SearchFilesRequest>,
) -> AppResult<Json<Vec<FileInfo>>> {
    manager.ensure_executable(id).await?;
    let work_dir = manager.get_work_dir(id).await?;
    let results = filesystem::search_files(
        &work_dir,
        &query.pattern,
        query.path.as_deref(),
    )?;
    Ok(Json(results))
}

/// GET /v1/sandboxes/:id/files/list — List files in a directory.
pub async fn list_files(
    State(manager): State<Arc<SandboxManager>>,
    Path(id): Path<Uuid>,
    Query(query): Query<FilePathQuery>,
) -> AppResult<Json<Vec<FileInfo>>> {
    manager.ensure_executable(id).await?;
    let work_dir = manager.get_work_dir(id).await?;
    let files = filesystem::list_files(&work_dir, &query.path)?;
    Ok(Json(files))
}

/// POST /v1/sandboxes/:id/directories — Create a directory.
pub async fn create_directory(
    State(manager): State<Arc<SandboxManager>>,
    Path(id): Path<Uuid>,
    Query(query): Query<FilePathQuery>,
) -> AppResult<StatusCode> {
    manager.ensure_executable(id).await?;
    let work_dir = manager.get_work_dir(id).await?;
    filesystem::create_directory(&work_dir, &query.path)?;
    Ok(StatusCode::CREATED)
}

/// DELETE /v1/sandboxes/:id/directories — Delete a directory.
pub async fn delete_directory(
    State(manager): State<Arc<SandboxManager>>,
    Path(id): Path<Uuid>,
    Query(query): Query<FilePathQuery>,
) -> AppResult<StatusCode> {
    manager.ensure_executable(id).await?;
    let work_dir = manager.get_work_dir(id).await?;
    filesystem::delete_directory(&work_dir, &query.path)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Replace text request body.
#[derive(Debug, serde::Deserialize)]
pub struct ReplaceRequest {
    pub old: String,
    pub new: String,
}

/// Replace text response.
#[derive(Debug, serde::Serialize)]
pub struct ReplaceResponse {
    pub replacements: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::sandbox::types::CreateSandboxRequest;
    use std::collections::HashMap;

    fn test_manager() -> Arc<SandboxManager> {
        let mut config = Config::default();
        let tmp = tempfile::TempDir::new().unwrap();
        config.sandbox.base_dir = tmp.keep();
        config.sandbox.max_sandboxes = 10;
        Arc::new(SandboxManager::new(config).unwrap())
    }

    async fn create_sandbox_with_files(manager: &Arc<SandboxManager>) -> Uuid {
        let request = CreateSandboxRequest {
            entrypoint: vec![],
            timeout: Some(300),
            env: HashMap::new(),
            metadata: HashMap::new(),
            resource_limits: ResourceLimits::default(),
            working_dir: None,
        };
        let id = manager.create_sandbox(request).await.unwrap().id;

        // Write a test file
        let work_dir = manager.get_work_dir(id).await.unwrap();
        filesystem::write_file(&work_dir, "test.txt", b"hello world").unwrap();
        filesystem::write_file(&work_dir, "workspace/data.json", b"{\"key\":\"value\"}").unwrap();

        id
    }

    #[tokio::test]
    async fn test_get_file_info_endpoint() {
        let manager = test_manager();
        let id = create_sandbox_with_files(&manager).await;

        let Json(info) = get_file_info(
            State(manager),
            Path(id),
            Query(FilePathQuery {
                path: "test.txt".to_string(),
            }),
        )
        .await
        .unwrap();

        assert_eq!(info.size, 11);
        assert!(!info.is_dir);
    }

    #[tokio::test]
    async fn test_download_file_endpoint() {
        let manager = test_manager();
        let id = create_sandbox_with_files(&manager).await;

        let response = download_file(
            State(manager),
            Path(id),
            Query(FilePathQuery {
                path: "test.txt".to_string(),
            }),
        )
        .await
        .unwrap();

        let response = response.into_response();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_delete_file_endpoint() {
        let manager = test_manager();
        let id = create_sandbox_with_files(&manager).await;

        let status = delete_file(
            State(manager.clone()),
            Path(id),
            Query(FilePathQuery {
                path: "test.txt".to_string(),
            }),
        )
        .await
        .unwrap();

        assert_eq!(status, StatusCode::NO_CONTENT);

        // Verify file is gone
        let result = get_file_info(
            State(manager),
            Path(id),
            Query(FilePathQuery {
                path: "test.txt".to_string(),
            }),
        )
        .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_move_file_endpoint() {
        let manager = test_manager();
        let id = create_sandbox_with_files(&manager).await;

        let status = move_file(
            State(manager.clone()),
            Path(id),
            Json(MoveFileRequest {
                src: "test.txt".to_string(),
                dest: "moved.txt".to_string(),
            }),
        )
        .await
        .unwrap();

        assert_eq!(status, StatusCode::OK);

        // Verify moved file exists
        let Json(info) = get_file_info(
            State(manager),
            Path(id),
            Query(FilePathQuery {
                path: "moved.txt".to_string(),
            }),
        )
        .await
        .unwrap();
        assert_eq!(info.size, 11);
    }

    #[tokio::test]
    async fn test_list_files_endpoint() {
        let manager = test_manager();
        let id = create_sandbox_with_files(&manager).await;

        let Json(files) = list_files(
            State(manager),
            Path(id),
            Query(FilePathQuery {
                path: "workspace".to_string(),
            }),
        )
        .await
        .unwrap();

        assert_eq!(files.len(), 1);
        assert!(files[0].path.contains("data.json"));
    }

    #[tokio::test]
    async fn test_create_directory_endpoint() {
        let manager = test_manager();
        let id = create_sandbox_with_files(&manager).await;

        let status = create_directory(
            State(manager.clone()),
            Path(id),
            Query(FilePathQuery {
                path: "new_dir/sub".to_string(),
            }),
        )
        .await
        .unwrap();

        assert_eq!(status, StatusCode::CREATED);

        let Json(info) = get_file_info(
            State(manager),
            Path(id),
            Query(FilePathQuery {
                path: "new_dir/sub".to_string(),
            }),
        )
        .await
        .unwrap();
        assert!(info.is_dir);
    }

    #[tokio::test]
    async fn test_delete_directory_endpoint() {
        let manager = test_manager();
        let id = create_sandbox_with_files(&manager).await;

        // Create a directory first
        create_directory(
            State(manager.clone()),
            Path(id),
            Query(FilePathQuery {
                path: "dir_to_delete".to_string(),
            }),
        )
        .await
        .unwrap();

        let status = delete_directory(
            State(manager),
            Path(id),
            Query(FilePathQuery {
                path: "dir_to_delete".to_string(),
            }),
        )
        .await
        .unwrap();

        assert_eq!(status, StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn test_replace_in_file_endpoint() {
        let manager = test_manager();
        let id = create_sandbox_with_files(&manager).await;

        let Json(result) = replace_in_file(
            State(manager.clone()),
            Path(id),
            Query(FilePathQuery {
                path: "test.txt".to_string(),
            }),
            Json(ReplaceRequest {
                old: "hello".to_string(),
                new: "goodbye".to_string(),
            }),
        )
        .await
        .unwrap();

        assert_eq!(result.replacements, 1);

        // Verify the content changed
        let work_dir = manager.get_work_dir(id).await.unwrap();
        let content = filesystem::read_file(&work_dir, "test.txt").unwrap();
        assert_eq!(String::from_utf8(content).unwrap(), "goodbye world");
    }

    #[tokio::test]
    async fn test_search_files_endpoint() {
        let manager = test_manager();
        let id = create_sandbox_with_files(&manager).await;

        let Json(results) = search_files(
            State(manager),
            Path(id),
            Query(SearchFilesRequest {
                pattern: "*.json".to_string(),
                path: Some("workspace".to_string()),
            }),
        )
        .await
        .unwrap();

        assert_eq!(results.len(), 1);
        assert!(results[0].path.contains("data.json"));
    }
}
