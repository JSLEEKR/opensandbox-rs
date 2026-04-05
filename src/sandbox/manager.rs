//! Sandbox lifecycle manager — create, list, get, pause, resume, delete sandboxes.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use chrono::{Duration, Utc};
use dashmap::DashMap;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::config::Config;
use crate::error::{AppError, AppResult};
use crate::sandbox::isolation;
use crate::sandbox::types::*;

/// The sandbox manager holds all sandbox state and manages their lifecycle.
pub struct SandboxManager {
    sandboxes: DashMap<Uuid, Arc<Mutex<Sandbox>>>,
    config: Config,
    start_time: Instant,
}

impl SandboxManager {
    /// Create a new sandbox manager.
    pub fn new(config: Config) -> AppResult<Self> {
        // Ensure the base directory exists
        std::fs::create_dir_all(&config.sandbox.base_dir).map_err(|e| {
            AppError::Internal(format!(
                "failed to create sandbox base dir {:?}: {}",
                config.sandbox.base_dir, e
            ))
        })?;

        Ok(Self {
            sandboxes: DashMap::new(),
            config,
            start_time: Instant::now(),
        })
    }

    /// Create a new sandbox.
    pub async fn create_sandbox(
        &self,
        request: CreateSandboxRequest,
    ) -> AppResult<CreateSandboxResponse> {
        // Check sandbox count limit
        if self.sandboxes.len() >= self.config.sandbox.max_sandboxes {
            return Err(AppError::BadRequest(format!(
                "maximum sandbox count ({}) reached",
                self.config.sandbox.max_sandboxes
            )));
        }

        let id = Uuid::new_v4();
        let now = Utc::now();

        // Determine timeout
        let timeout_secs = request.timeout.unwrap_or(self.config.sandbox.default_timeout_secs);
        let expires_at = if timeout_secs > 0 {
            Some(now + Duration::seconds(timeout_secs as i64))
        } else {
            None
        };

        // Create sandbox working directory
        let work_dir = self.config.sandbox.base_dir.join(id.to_string());
        std::fs::create_dir_all(&work_dir).map_err(|e| {
            AppError::Internal(format!("failed to create sandbox dir: {}", e))
        })?;

        // Prepare isolation
        isolation::prepare_sandbox_dir(&work_dir)?;

        let sandbox = Sandbox {
            id,
            status: SandboxStatus {
                state: SandboxState::Running,
                reason: Some("created".to_string()),
                message: Some("sandbox is running".to_string()),
                last_transition_at: now,
            },
            metadata: request.metadata,
            env: request.env,
            resource_limits: request.resource_limits,
            entrypoint: request.entrypoint,
            created_at: now,
            updated_at: now,
            expires_at,
            work_dir,
        };

        let response = CreateSandboxResponse::from(&sandbox);
        self.sandboxes
            .insert(id, Arc::new(Mutex::new(sandbox)));

        tracing::info!("Created sandbox {}", id);
        Ok(response)
    }

    /// Get a sandbox by ID.
    pub async fn get_sandbox(&self, id: Uuid) -> AppResult<Sandbox> {
        let entry = self
            .sandboxes
            .get(&id)
            .ok_or_else(|| AppError::SandboxNotFound(id.to_string()))?;

        let sandbox = entry.value().lock().await;
        Ok(sandbox.clone())
    }

    /// List sandboxes with optional filtering.
    pub async fn list_sandboxes(
        &self,
        state_filter: Option<&str>,
        metadata_key: Option<&str>,
        metadata_value: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> AppResult<Vec<Sandbox>> {
        let mut results = Vec::new();

        for entry in self.sandboxes.iter() {
            let sandbox = entry.value().lock().await;

            // Filter by state
            if let Some(state) = state_filter {
                if sandbox.status.state.to_string() != state {
                    continue;
                }
            }

            // Filter by metadata
            if let (Some(key), Some(value)) = (metadata_key, metadata_value) {
                match sandbox.metadata.get(key) {
                    Some(v) if v == value => {}
                    _ => continue,
                }
            }

            results.push(sandbox.clone());
        }

        // Sort by creation time (newest first)
        results.sort_by(|a, b| b.created_at.cmp(&a.created_at));

        // Apply pagination
        let effective_limit = if limit == 0 { 50 } else { limit };
        let paginated: Vec<Sandbox> = results
            .into_iter()
            .skip(offset)
            .take(effective_limit)
            .collect();

        Ok(paginated)
    }

    /// Pause a sandbox.
    pub async fn pause_sandbox(&self, id: Uuid) -> AppResult<Sandbox> {
        self.transition_sandbox(id, SandboxState::Pausing, SandboxState::Paused)
            .await
    }

    /// Resume a paused sandbox.
    pub async fn resume_sandbox(&self, id: Uuid) -> AppResult<Sandbox> {
        let entry = self
            .sandboxes
            .get(&id)
            .ok_or_else(|| AppError::SandboxNotFound(id.to_string()))?;

        let mut sandbox = entry.value().lock().await;
        let current = sandbox.status.state;

        if !current.can_transition_to(SandboxState::Running) {
            return Err(AppError::InvalidState {
                current: current.to_string(),
                expected: "paused".to_string(),
            });
        }

        let now = Utc::now();
        sandbox.status.state = SandboxState::Running;
        sandbox.status.reason = Some("resumed".to_string());
        sandbox.status.message = Some("sandbox resumed".to_string());
        sandbox.status.last_transition_at = now;
        sandbox.updated_at = now;

        Ok(sandbox.clone())
    }

    /// Delete a sandbox.
    pub async fn delete_sandbox(&self, id: Uuid) -> AppResult<()> {
        let entry = self
            .sandboxes
            .get(&id)
            .ok_or_else(|| AppError::SandboxNotFound(id.to_string()))?;

        let mut sandbox = entry.value().lock().await;

        // Transition to stopping, then terminated
        let now = Utc::now();
        sandbox.status.state = SandboxState::Stopping;
        sandbox.status.last_transition_at = now;
        sandbox.updated_at = now;

        // Clean up working directory
        let work_dir = sandbox.work_dir.clone();
        sandbox.status.state = SandboxState::Terminated;
        sandbox.status.reason = Some("deleted".to_string());
        sandbox.status.message = Some("sandbox terminated".to_string());
        sandbox.status.last_transition_at = Utc::now();

        drop(sandbox);
        drop(entry);

        // Remove from map and clean up filesystem
        self.sandboxes.remove(&id);
        if let Err(e) = isolation::cleanup_sandbox_dir(&work_dir) {
            tracing::warn!("Failed to clean up sandbox {} directory: {}", id, e);
        }

        tracing::info!("Deleted sandbox {}", id);
        Ok(())
    }

    /// Renew sandbox expiration.
    pub async fn renew_expiration(&self, id: Uuid, timeout_secs: u64) -> AppResult<Sandbox> {
        let entry = self
            .sandboxes
            .get(&id)
            .ok_or_else(|| AppError::SandboxNotFound(id.to_string()))?;

        let mut sandbox = entry.value().lock().await;

        if sandbox.status.state.is_terminal() {
            return Err(AppError::InvalidState {
                current: sandbox.status.state.to_string(),
                expected: "non-terminal state".to_string(),
            });
        }

        let now = Utc::now();
        sandbox.expires_at = if timeout_secs > 0 {
            Some(now + Duration::seconds(timeout_secs as i64))
        } else {
            None
        };
        sandbox.updated_at = now;

        Ok(sandbox.clone())
    }

    /// Get the working directory for a sandbox.
    pub async fn get_work_dir(&self, id: Uuid) -> AppResult<PathBuf> {
        let entry = self
            .sandboxes
            .get(&id)
            .ok_or_else(|| AppError::SandboxNotFound(id.to_string()))?;

        let sandbox = entry.value().lock().await;
        Ok(sandbox.work_dir.clone())
    }

    /// Get the environment variables for a sandbox.
    pub async fn get_sandbox_env(&self, id: Uuid) -> AppResult<HashMap<String, String>> {
        let entry = self
            .sandboxes
            .get(&id)
            .ok_or_else(|| AppError::SandboxNotFound(id.to_string()))?;

        let sandbox = entry.value().lock().await;
        Ok(sandbox.env.clone())
    }

    /// Check if a sandbox is in an executable state.
    pub async fn ensure_executable(&self, id: Uuid) -> AppResult<()> {
        let entry = self
            .sandboxes
            .get(&id)
            .ok_or_else(|| AppError::SandboxNotFound(id.to_string()))?;

        let sandbox = entry.value().lock().await;
        if !sandbox.status.state.is_executable() {
            return Err(AppError::InvalidState {
                current: sandbox.status.state.to_string(),
                expected: "running".to_string(),
            });
        }

        // Check expiration
        if let Some(expires_at) = sandbox.expires_at {
            if Utc::now() > expires_at {
                return Err(AppError::Timeout("sandbox has expired".to_string()));
            }
        }

        Ok(())
    }

    /// Get the number of active sandboxes.
    pub fn sandbox_count(&self) -> usize {
        self.sandboxes.len()
    }

    /// Get the server uptime in seconds.
    pub fn uptime_secs(&self) -> u64 {
        self.start_time.elapsed().as_secs()
    }

    /// Get the default command timeout.
    pub fn command_timeout(&self) -> u64 {
        self.config.sandbox.command_timeout_secs
    }

    /// Get a reference to the config.
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Remove expired sandboxes. Called periodically.
    pub async fn cleanup_expired(&self) -> Vec<Uuid> {
        let now = Utc::now();
        let mut expired = Vec::new();

        for entry in self.sandboxes.iter() {
            let sandbox = entry.value().lock().await;
            if let Some(expires_at) = sandbox.expires_at {
                if now > expires_at && !sandbox.status.state.is_terminal() {
                    expired.push(*entry.key());
                }
            }
        }

        for id in &expired {
            if let Err(e) = self.delete_sandbox(*id).await {
                tracing::warn!("Failed to delete expired sandbox {}: {}", id, e);
            }
        }

        expired
    }

    /// Helper to transition a sandbox through intermediate and final states.
    async fn transition_sandbox(
        &self,
        id: Uuid,
        intermediate: SandboxState,
        final_state: SandboxState,
    ) -> AppResult<Sandbox> {
        let entry = self
            .sandboxes
            .get(&id)
            .ok_or_else(|| AppError::SandboxNotFound(id.to_string()))?;

        let mut sandbox = entry.value().lock().await;
        let current = sandbox.status.state;

        if !current.can_transition_to(intermediate) {
            return Err(AppError::InvalidState {
                current: current.to_string(),
                expected: format!("state that can transition to {}", intermediate),
            });
        }

        let now = Utc::now();

        // Transition to intermediate state
        sandbox.status.state = intermediate;
        sandbox.status.last_transition_at = now;
        sandbox.updated_at = now;

        // Transition to final state
        sandbox.status.state = final_state;
        sandbox.status.reason = Some(format!("transitioned to {}", final_state));
        sandbox.status.message = Some(format!("sandbox is {}", final_state));
        sandbox.status.last_transition_at = Utc::now();
        sandbox.updated_at = Utc::now();

        Ok(sandbox.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> Config {
        let mut config = Config::default();
        let tmp_dir = tempfile::TempDir::new().unwrap();
        config.sandbox.base_dir = tmp_dir.keep();
        config.sandbox.max_sandboxes = 10;
        config.sandbox.default_timeout_secs = 60;
        config
    }

    fn basic_request() -> CreateSandboxRequest {
        CreateSandboxRequest {
            entrypoint: vec![],
            timeout: None,
            env: HashMap::new(),
            metadata: HashMap::new(),
            resource_limits: ResourceLimits::default(),
            working_dir: None,
        }
    }

    #[tokio::test]
    async fn test_create_sandbox() {
        let manager = SandboxManager::new(test_config()).unwrap();
        let response = manager.create_sandbox(basic_request()).await.unwrap();

        assert_eq!(response.status.state, SandboxState::Running);
        assert!(response.expires_at.is_some());
    }

    #[tokio::test]
    async fn test_get_sandbox() {
        let manager = SandboxManager::new(test_config()).unwrap();
        let response = manager.create_sandbox(basic_request()).await.unwrap();

        let sandbox = manager.get_sandbox(response.id).await.unwrap();
        assert_eq!(sandbox.id, response.id);
        assert_eq!(sandbox.status.state, SandboxState::Running);
    }

    #[tokio::test]
    async fn test_get_nonexistent_sandbox() {
        let manager = SandboxManager::new(test_config()).unwrap();
        let result = manager.get_sandbox(Uuid::new_v4()).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_list_sandboxes() {
        let manager = SandboxManager::new(test_config()).unwrap();

        manager.create_sandbox(basic_request()).await.unwrap();
        manager.create_sandbox(basic_request()).await.unwrap();
        manager.create_sandbox(basic_request()).await.unwrap();

        let sandboxes = manager
            .list_sandboxes(None, None, None, 50, 0)
            .await
            .unwrap();
        assert_eq!(sandboxes.len(), 3);
    }

    #[tokio::test]
    async fn test_list_sandboxes_with_state_filter() {
        let manager = SandboxManager::new(test_config()).unwrap();

        let r1 = manager.create_sandbox(basic_request()).await.unwrap();
        manager.create_sandbox(basic_request()).await.unwrap();

        manager.pause_sandbox(r1.id).await.unwrap();

        let running = manager
            .list_sandboxes(Some("running"), None, None, 50, 0)
            .await
            .unwrap();
        assert_eq!(running.len(), 1);

        let paused = manager
            .list_sandboxes(Some("paused"), None, None, 50, 0)
            .await
            .unwrap();
        assert_eq!(paused.len(), 1);
    }

    #[tokio::test]
    async fn test_list_sandboxes_with_metadata_filter() {
        let manager = SandboxManager::new(test_config()).unwrap();

        let mut req1 = basic_request();
        req1.metadata.insert("project".to_string(), "alpha".to_string());
        manager.create_sandbox(req1).await.unwrap();

        let mut req2 = basic_request();
        req2.metadata.insert("project".to_string(), "beta".to_string());
        manager.create_sandbox(req2).await.unwrap();

        let results = manager
            .list_sandboxes(None, Some("project"), Some("alpha"), 50, 0)
            .await
            .unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].metadata.get("project").unwrap(), "alpha");
    }

    #[tokio::test]
    async fn test_list_sandboxes_pagination() {
        let manager = SandboxManager::new(test_config()).unwrap();

        for _ in 0..5 {
            manager.create_sandbox(basic_request()).await.unwrap();
        }

        let page1 = manager
            .list_sandboxes(None, None, None, 2, 0)
            .await
            .unwrap();
        assert_eq!(page1.len(), 2);

        let page2 = manager
            .list_sandboxes(None, None, None, 2, 2)
            .await
            .unwrap();
        assert_eq!(page2.len(), 2);

        let page3 = manager
            .list_sandboxes(None, None, None, 2, 4)
            .await
            .unwrap();
        assert_eq!(page3.len(), 1);
    }

    #[tokio::test]
    async fn test_pause_sandbox() {
        let manager = SandboxManager::new(test_config()).unwrap();
        let response = manager.create_sandbox(basic_request()).await.unwrap();

        let paused = manager.pause_sandbox(response.id).await.unwrap();
        assert_eq!(paused.status.state, SandboxState::Paused);
    }

    #[tokio::test]
    async fn test_resume_sandbox() {
        let manager = SandboxManager::new(test_config()).unwrap();
        let response = manager.create_sandbox(basic_request()).await.unwrap();

        manager.pause_sandbox(response.id).await.unwrap();
        let resumed = manager.resume_sandbox(response.id).await.unwrap();
        assert_eq!(resumed.status.state, SandboxState::Running);
    }

    #[tokio::test]
    async fn test_pause_already_paused_fails() {
        let manager = SandboxManager::new(test_config()).unwrap();
        let response = manager.create_sandbox(basic_request()).await.unwrap();

        manager.pause_sandbox(response.id).await.unwrap();
        let result = manager.pause_sandbox(response.id).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_resume_running_fails() {
        let manager = SandboxManager::new(test_config()).unwrap();
        let response = manager.create_sandbox(basic_request()).await.unwrap();

        let result = manager.resume_sandbox(response.id).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_delete_sandbox() {
        let manager = SandboxManager::new(test_config()).unwrap();
        let response = manager.create_sandbox(basic_request()).await.unwrap();

        manager.delete_sandbox(response.id).await.unwrap();

        let result = manager.get_sandbox(response.id).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_delete_nonexistent_sandbox() {
        let manager = SandboxManager::new(test_config()).unwrap();
        let result = manager.delete_sandbox(Uuid::new_v4()).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_renew_expiration() {
        let manager = SandboxManager::new(test_config()).unwrap();
        let response = manager.create_sandbox(basic_request()).await.unwrap();

        let sandbox = manager
            .renew_expiration(response.id, 3600)
            .await
            .unwrap();
        assert!(sandbox.expires_at.is_some());
    }

    #[tokio::test]
    async fn test_renew_expiration_remove() {
        let manager = SandboxManager::new(test_config()).unwrap();
        let response = manager.create_sandbox(basic_request()).await.unwrap();

        let sandbox = manager
            .renew_expiration(response.id, 0)
            .await
            .unwrap();
        assert!(sandbox.expires_at.is_none());
    }

    #[tokio::test]
    async fn test_max_sandbox_limit() {
        let mut config = test_config();
        config.sandbox.max_sandboxes = 2;
        let manager = SandboxManager::new(config).unwrap();

        manager.create_sandbox(basic_request()).await.unwrap();
        manager.create_sandbox(basic_request()).await.unwrap();

        let result = manager.create_sandbox(basic_request()).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("maximum"));
    }

    #[tokio::test]
    async fn test_sandbox_count() {
        let manager = SandboxManager::new(test_config()).unwrap();
        assert_eq!(manager.sandbox_count(), 0);

        manager.create_sandbox(basic_request()).await.unwrap();
        assert_eq!(manager.sandbox_count(), 1);

        let r2 = manager.create_sandbox(basic_request()).await.unwrap();
        assert_eq!(manager.sandbox_count(), 2);

        manager.delete_sandbox(r2.id).await.unwrap();
        assert_eq!(manager.sandbox_count(), 1);
    }

    #[tokio::test]
    async fn test_ensure_executable_running() {
        let manager = SandboxManager::new(test_config()).unwrap();
        let response = manager.create_sandbox(basic_request()).await.unwrap();

        let result = manager.ensure_executable(response.id).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_ensure_executable_paused() {
        let manager = SandboxManager::new(test_config()).unwrap();
        let response = manager.create_sandbox(basic_request()).await.unwrap();

        manager.pause_sandbox(response.id).await.unwrap();
        let result = manager.ensure_executable(response.id).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_get_work_dir() {
        let manager = SandboxManager::new(test_config()).unwrap();
        let response = manager.create_sandbox(basic_request()).await.unwrap();

        let work_dir = manager.get_work_dir(response.id).await.unwrap();
        assert!(work_dir.exists());
    }

    #[tokio::test]
    async fn test_uptime() {
        let manager = SandboxManager::new(test_config()).unwrap();
        assert!(manager.uptime_secs() < 2);
    }

    #[tokio::test]
    async fn test_create_with_metadata() {
        let manager = SandboxManager::new(test_config()).unwrap();

        let mut request = basic_request();
        request
            .metadata
            .insert("project".to_string(), "test".to_string());
        request.env.insert("FOO".to_string(), "bar".to_string());

        let response = manager.create_sandbox(request).await.unwrap();
        let sandbox = manager.get_sandbox(response.id).await.unwrap();

        assert_eq!(sandbox.metadata.get("project").unwrap(), "test");
        assert_eq!(sandbox.env.get("FOO").unwrap(), "bar");
    }

    #[tokio::test]
    async fn test_create_with_custom_timeout() {
        let manager = SandboxManager::new(test_config()).unwrap();

        let mut request = basic_request();
        request.timeout = Some(300);

        let response = manager.create_sandbox(request).await.unwrap();
        assert!(response.expires_at.is_some());
    }

    #[tokio::test]
    async fn test_create_with_no_timeout() {
        let mut config = test_config();
        config.sandbox.default_timeout_secs = 0;
        let manager = SandboxManager::new(config).unwrap();

        let mut request = basic_request();
        request.timeout = Some(0);

        let response = manager.create_sandbox(request).await.unwrap();
        assert!(response.expires_at.is_none());
    }

    #[tokio::test]
    async fn test_cleanup_expired() {
        let mut config = test_config();
        config.sandbox.default_timeout_secs = 1;
        let manager = SandboxManager::new(config).unwrap();

        manager.create_sandbox(basic_request()).await.unwrap();
        manager.create_sandbox(basic_request()).await.unwrap();

        // Wait for expiration
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;

        let expired = manager.cleanup_expired().await;
        assert_eq!(expired.len(), 2);
        assert_eq!(manager.sandbox_count(), 0);
    }
}
