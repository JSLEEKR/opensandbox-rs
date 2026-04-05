//! Command and code execution API endpoints.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::Json;
use futures::stream::Stream;
use tokio_stream::wrappers::ReceiverStream;
use uuid::Uuid;

use crate::error::AppResult;
use crate::interpreter;
use crate::sandbox::executor;
use crate::sandbox::manager::SandboxManager;
use crate::sandbox::types::*;

/// POST /v1/sandboxes/:id/command — Execute a command.
pub async fn run_command(
    State(manager): State<Arc<SandboxManager>>,
    Path(id): Path<Uuid>,
    Json(request): Json<RunCommandRequest>,
) -> AppResult<Json<CommandResult>> {
    manager.ensure_executable(id).await?;

    let work_dir = manager.get_work_dir(id).await?;
    let env = manager.get_sandbox_env(id).await?;
    let timeout = manager.command_timeout();

    let result = executor::execute_command(&work_dir, &request, &env, timeout).await?;
    Ok(Json(result))
}

/// POST /v1/sandboxes/:id/command/stream — Execute a command with SSE streaming.
pub async fn run_command_stream(
    State(manager): State<Arc<SandboxManager>>,
    Path(id): Path<Uuid>,
    Json(request): Json<RunCommandRequest>,
) -> AppResult<Sse<impl Stream<Item = Result<Event, std::convert::Infallible>>>> {
    manager.ensure_executable(id).await?;

    let work_dir = manager.get_work_dir(id).await?;
    let env = manager.get_sandbox_env(id).await?;
    let timeout = manager.command_timeout();

    let (tx, rx) = tokio::sync::mpsc::channel::<StreamEvent>(100);

    // Spawn the command execution in the background
    tokio::spawn(async move {
        let _ = executor::execute_command_streaming(&work_dir, &request, &env, timeout, tx).await;
    });

    // Convert the receiver into an SSE stream
    let stream = ReceiverStream::new(rx).map(|event| {
        let data = serde_json::to_string(&event).unwrap_or_default();
        let event_type = match event.event_type {
            StreamEventType::Init => "init",
            StreamEventType::Stdout => "stdout",
            StreamEventType::Stderr => "stderr",
            StreamEventType::Status => "status",
            StreamEventType::Result => "result",
            StreamEventType::Error => "error",
            StreamEventType::ExecutionComplete => "execution_complete",
            StreamEventType::Ping => "ping",
        };
        Ok(Event::default().event(event_type).data(data))
    });

    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

/// POST /v1/sandboxes/:id/code — Execute code in an interpreter.
pub async fn run_code(
    State(manager): State<Arc<SandboxManager>>,
    Path(id): Path<Uuid>,
    Json(request): Json<RunCodeRequest>,
) -> AppResult<Json<CodeResult>> {
    manager.ensure_executable(id).await?;

    let work_dir = manager.get_work_dir(id).await?;
    let env = manager.get_sandbox_env(id).await?;
    let timeout = request.timeout.unwrap_or(manager.command_timeout());
    let config = manager.config().interpreter.clone();

    let result = interpreter::execute_code(
        &work_dir,
        &request.code,
        request.language,
        &env,
        timeout,
        &config,
    )
    .await?;

    Ok(Json(result))
}

// We need to use the tokio_stream StreamExt for map
use tokio_stream::StreamExt;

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

    async fn create_running_sandbox(manager: &Arc<SandboxManager>) -> Uuid {
        let request = CreateSandboxRequest {
            entrypoint: vec![],
            timeout: Some(300),
            env: HashMap::new(),
            metadata: HashMap::new(),
            resource_limits: ResourceLimits::default(),
            working_dir: None,
        };
        manager.create_sandbox(request).await.unwrap().id
    }

    #[tokio::test]
    async fn test_run_command_endpoint() {
        let manager = test_manager();
        let id = create_running_sandbox(&manager).await;

        let request = RunCommandRequest {
            command: "echo test_output".to_string(),
            cwd: None,
            background: false,
            timeout: Some(10),
            envs: HashMap::new(),
        };

        let Json(result) = run_command(State(manager), Path(id), Json(request))
            .await
            .unwrap();

        assert_eq!(result.exit_code, 0);
        assert!(result.stdout.contains("test_output"));
    }

    #[tokio::test]
    async fn test_run_command_on_nonexistent_sandbox() {
        let manager = test_manager();
        let request = RunCommandRequest {
            command: "echo test".to_string(),
            cwd: None,
            background: false,
            timeout: Some(10),
            envs: HashMap::new(),
        };

        let result = run_command(State(manager), Path(Uuid::new_v4()), Json(request)).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_run_command_on_paused_sandbox() {
        let manager = test_manager();
        let id = create_running_sandbox(&manager).await;
        manager.pause_sandbox(id).await.unwrap();

        let request = RunCommandRequest {
            command: "echo test".to_string(),
            cwd: None,
            background: false,
            timeout: Some(10),
            envs: HashMap::new(),
        };

        let result = run_command(State(manager), Path(id), Json(request)).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_run_code_shell_endpoint() {
        let manager = test_manager();
        let id = create_running_sandbox(&manager).await;

        let request = RunCodeRequest {
            code: "echo hello_from_code".to_string(),
            language: CodeLanguage::Shell,
            context_id: None,
            timeout: Some(10),
        };

        let Json(result) = run_code(State(manager), Path(id), Json(request))
            .await
            .unwrap();

        assert_eq!(result.exit_code, 0);
        assert!(result.stdout.contains("hello_from_code"));
    }

    #[tokio::test]
    async fn test_run_command_with_env() {
        let manager = test_manager();
        let id = create_running_sandbox(&manager).await;

        let mut envs = HashMap::new();
        envs.insert("CMD_ENV_TEST".to_string(), "cmd_env_val".to_string());

        let request = RunCommandRequest {
            command: if cfg!(windows) {
                "echo %CMD_ENV_TEST%".to_string()
            } else {
                "echo $CMD_ENV_TEST".to_string()
            },
            cwd: None,
            background: false,
            timeout: Some(10),
            envs,
        };

        let Json(result) = run_command(State(manager), Path(id), Json(request))
            .await
            .unwrap();

        assert_eq!(result.exit_code, 0);
        assert!(result.stdout.contains("cmd_env_val"));
    }
}
