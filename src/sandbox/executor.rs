//! Command execution within sandboxes.

use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use chrono::Utc;
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::sandbox::isolation::{self, IsolationConfig};
use crate::sandbox::types::{CommandResult, RunCommandRequest, StreamEvent, StreamEventType};

/// Execute a command within a sandbox directory.
pub async fn execute_command(
    work_dir: &Path,
    request: &RunCommandRequest,
    env: &HashMap<String, String>,
    default_timeout: u64,
) -> AppResult<CommandResult> {
    let cmd_id = Uuid::new_v4();
    let started_at = Utc::now();
    let timeout_secs = request.timeout.unwrap_or(default_timeout);

    // Determine the effective working directory
    let effective_cwd = match &request.cwd {
        Some(cwd) => isolation::validate_path(work_dir, cwd)?,
        None => work_dir.to_path_buf(),
    };

    // Build the command
    let (shell, shell_arg) = get_shell_args();
    let mut cmd = Command::new(shell);
    cmd.arg(shell_arg);
    cmd.arg(&request.command);

    // Merge environment variables
    let mut merged_env = env.clone();
    for (k, v) in &request.envs {
        merged_env.insert(k.clone(), v.clone());
    }

    let config = IsolationConfig {
        work_dir: effective_cwd,
        env: merged_env,
    };

    // Convert to std::process::Command temporarily for configure_command
    // then recreate as tokio Command — or we inline the logic
    configure_tokio_command(&mut cmd, &config);

    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|e| {
        AppError::ExecutionError(format!("failed to spawn command: {}", e))
    })?;

    // Apply timeout
    let result = if timeout_secs > 0 {
        tokio::time::timeout(
            Duration::from_secs(timeout_secs),
            wait_for_output(&mut child),
        )
        .await
        .map_err(|_| {
            // Kill the process on timeout
            let _ = child.start_kill();
            AppError::Timeout(format!(
                "command timed out after {} seconds",
                timeout_secs
            ))
        })?
    } else {
        wait_for_output(&mut child).await
    }?;

    let finished_at = Utc::now();

    Ok(CommandResult {
        id: cmd_id,
        exit_code: result.0,
        stdout: result.1,
        stderr: result.2,
        started_at,
        finished_at,
    })
}

/// Execute a command and stream output events.
pub async fn execute_command_streaming(
    work_dir: &Path,
    request: &RunCommandRequest,
    env: &HashMap<String, String>,
    default_timeout: u64,
    event_tx: tokio::sync::mpsc::Sender<StreamEvent>,
) -> AppResult<i32> {
    let timeout_secs = request.timeout.unwrap_or(default_timeout);

    let effective_cwd = match &request.cwd {
        Some(cwd) => isolation::validate_path(work_dir, cwd)?,
        None => work_dir.to_path_buf(),
    };

    let (shell, shell_arg) = get_shell_args();
    let mut cmd = Command::new(shell);
    cmd.arg(shell_arg);
    cmd.arg(&request.command);

    let mut merged_env = env.clone();
    for (k, v) in &request.envs {
        merged_env.insert(k.clone(), v.clone());
    }

    let config = IsolationConfig {
        work_dir: effective_cwd,
        env: merged_env,
    };

    configure_tokio_command(&mut cmd, &config);

    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|e| {
        AppError::ExecutionError(format!("failed to spawn command: {}", e))
    })?;

    // Send init event
    let _ = event_tx
        .send(StreamEvent {
            event_type: StreamEventType::Init,
            text: Some("command started".to_string()),
            exit_code: None,
            error: None,
        })
        .await;

    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();

    let stdout_tx = event_tx.clone();
    let stderr_tx = event_tx.clone();

    // Stream stdout
    let stdout_handle = tokio::spawn(async move {
        let mut buf = vec![0u8; 4096];
        loop {
            match stdout.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => {
                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                    let _ = stdout_tx
                        .send(StreamEvent {
                            event_type: StreamEventType::Stdout,
                            text: Some(text),
                            exit_code: None,
                            error: None,
                        })
                        .await;
                }
                Err(_) => break,
            }
        }
    });

    // Stream stderr
    let stderr_handle = tokio::spawn(async move {
        let mut buf = vec![0u8; 4096];
        loop {
            match stderr.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => {
                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                    let _ = stderr_tx
                        .send(StreamEvent {
                            event_type: StreamEventType::Stderr,
                            text: Some(text),
                            exit_code: None,
                            error: None,
                        })
                        .await;
                }
                Err(_) => break,
            }
        }
    });

    // Wait for completion with timeout
    let exit_code = if timeout_secs > 0 {
        match tokio::time::timeout(Duration::from_secs(timeout_secs), child.wait()).await {
            Ok(Ok(status)) => status.code().unwrap_or(-1),
            Ok(Err(e)) => {
                let _ = event_tx
                    .send(StreamEvent {
                        event_type: StreamEventType::Error,
                        text: None,
                        exit_code: None,
                        error: Some(format!("process error: {}", e)),
                    })
                    .await;
                -1
            }
            Err(_) => {
                let _ = child.start_kill();
                let _ = event_tx
                    .send(StreamEvent {
                        event_type: StreamEventType::Error,
                        text: None,
                        exit_code: None,
                        error: Some(format!("timeout after {} seconds", timeout_secs)),
                    })
                    .await;
                -1
            }
        }
    } else {
        match child.wait().await {
            Ok(status) => status.code().unwrap_or(-1),
            Err(e) => {
                let _ = event_tx
                    .send(StreamEvent {
                        event_type: StreamEventType::Error,
                        text: None,
                        exit_code: None,
                        error: Some(format!("process error: {}", e)),
                    })
                    .await;
                -1
            }
        }
    };

    // Wait for output streams to finish
    let _ = stdout_handle.await;
    let _ = stderr_handle.await;

    // Send completion event
    let _ = event_tx
        .send(StreamEvent {
            event_type: StreamEventType::ExecutionComplete,
            text: None,
            exit_code: Some(exit_code),
            error: None,
        })
        .await;

    Ok(exit_code)
}

/// Wait for a child process and collect its output.
async fn wait_for_output(
    child: &mut tokio::process::Child,
) -> AppResult<(i32, String, String)> {
    let mut stdout_buf = Vec::new();
    let mut stderr_buf = Vec::new();

    if let Some(mut stdout) = child.stdout.take() {
        stdout.read_to_end(&mut stdout_buf).await.map_err(|e| {
            AppError::ExecutionError(format!("failed to read stdout: {}", e))
        })?;
    }

    if let Some(mut stderr) = child.stderr.take() {
        stderr.read_to_end(&mut stderr_buf).await.map_err(|e| {
            AppError::ExecutionError(format!("failed to read stderr: {}", e))
        })?;
    }

    let status = child.wait().await.map_err(|e| {
        AppError::ExecutionError(format!("failed to wait for process: {}", e))
    })?;

    let exit_code = status.code().unwrap_or(-1);
    let stdout_str = String::from_utf8_lossy(&stdout_buf).to_string();
    let stderr_str = String::from_utf8_lossy(&stderr_buf).to_string();

    Ok((exit_code, stdout_str, stderr_str))
}

/// Get the appropriate shell and argument flag for the current platform.
fn get_shell_args() -> (&'static str, &'static str) {
    if cfg!(windows) {
        ("cmd", "/C")
    } else {
        ("sh", "-c")
    }
}

/// Configure a tokio Command with isolation settings.
fn configure_tokio_command(cmd: &mut Command, config: &IsolationConfig) {
    cmd.current_dir(&config.work_dir);
    cmd.env_clear();

    cmd.env("HOME", config.work_dir.join("home"));
    cmd.env("TMPDIR", config.work_dir.join("tmp"));
    cmd.env("SANDBOX_DIR", &config.work_dir);

    if cfg!(windows) {
        cmd.env("PATH", std::env::var("PATH").unwrap_or_default());
        cmd.env(
            "SYSTEMROOT",
            std::env::var("SYSTEMROOT").unwrap_or_default(),
        );
        // These are needed for many Windows programs
        if let Ok(val) = std::env::var("PATHEXT") {
            cmd.env("PATHEXT", val);
        }
    } else {
        cmd.env("PATH", "/usr/local/bin:/usr/bin:/bin");
    }

    for (key, value) in &config.env {
        cmd.env(key, value);
    }

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }

    #[cfg(windows)]
    {
        // Process group isolation on Windows is handled at spawn time
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn make_env() -> HashMap<String, String> {
        HashMap::new()
    }

    #[tokio::test]
    async fn test_execute_echo_command() {
        let tmp = TempDir::new().unwrap();
        let work_dir = tmp.path();
        isolation::prepare_sandbox_dir(work_dir).unwrap();

        let request = RunCommandRequest {
            command: if cfg!(windows) {
                "echo hello".to_string()
            } else {
                "echo hello".to_string()
            },
            cwd: None,
            background: false,
            timeout: Some(10),
            envs: HashMap::new(),
        };

        let result = execute_command(work_dir, &request, &make_env(), 30).await;
        assert!(result.is_ok());
        let result = result.unwrap();
        assert_eq!(result.exit_code, 0);
        assert!(result.stdout.contains("hello"));
    }

    #[tokio::test]
    async fn test_execute_command_with_exit_code() {
        let tmp = TempDir::new().unwrap();
        let work_dir = tmp.path();
        isolation::prepare_sandbox_dir(work_dir).unwrap();

        let request = RunCommandRequest {
            command: if cfg!(windows) {
                "exit /b 42".to_string()
            } else {
                "exit 42".to_string()
            },
            cwd: None,
            background: false,
            timeout: Some(10),
            envs: HashMap::new(),
        };

        let result = execute_command(work_dir, &request, &make_env(), 30).await.unwrap();
        assert_eq!(result.exit_code, 42);
    }

    #[tokio::test]
    async fn test_execute_command_with_stderr() {
        let tmp = TempDir::new().unwrap();
        let work_dir = tmp.path();
        isolation::prepare_sandbox_dir(work_dir).unwrap();

        let request = RunCommandRequest {
            command: if cfg!(windows) {
                "echo error_msg 1>&2".to_string()
            } else {
                "echo error_msg >&2".to_string()
            },
            cwd: None,
            background: false,
            timeout: Some(10),
            envs: HashMap::new(),
        };

        let result = execute_command(work_dir, &request, &make_env(), 30).await.unwrap();
        assert!(result.stderr.contains("error_msg"));
    }

    #[tokio::test]
    async fn test_execute_command_with_env() {
        let tmp = TempDir::new().unwrap();
        let work_dir = tmp.path();
        isolation::prepare_sandbox_dir(work_dir).unwrap();

        let mut envs = HashMap::new();
        envs.insert("MY_TEST_VAR".to_string(), "test_value_123".to_string());

        let request = RunCommandRequest {
            command: if cfg!(windows) {
                "echo %MY_TEST_VAR%".to_string()
            } else {
                "echo $MY_TEST_VAR".to_string()
            },
            cwd: None,
            background: false,
            timeout: Some(10),
            envs,
        };

        let result = execute_command(work_dir, &request, &make_env(), 30).await.unwrap();
        assert!(result.stdout.contains("test_value_123"));
    }

    #[tokio::test]
    async fn test_execute_command_timeout() {
        let tmp = TempDir::new().unwrap();
        let work_dir = tmp.path();
        isolation::prepare_sandbox_dir(work_dir).unwrap();

        let request = RunCommandRequest {
            command: if cfg!(windows) {
                "ping -n 30 127.0.0.1".to_string()
            } else {
                "sleep 30".to_string()
            },
            cwd: None,
            background: false,
            timeout: Some(1),
            envs: HashMap::new(),
        };

        let result = execute_command(work_dir, &request, &make_env(), 30).await;
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("timed out"));
    }

    #[tokio::test]
    async fn test_execute_command_custom_cwd() {
        let tmp = TempDir::new().unwrap();
        let work_dir = tmp.path();
        isolation::prepare_sandbox_dir(work_dir).unwrap();

        let request = RunCommandRequest {
            command: if cfg!(windows) {
                "cd".to_string()
            } else {
                "pwd".to_string()
            },
            cwd: Some("workspace".to_string()),
            background: false,
            timeout: Some(10),
            envs: HashMap::new(),
        };

        let result = execute_command(work_dir, &request, &make_env(), 30).await.unwrap();
        assert!(result.stdout.contains("workspace"));
    }

    #[tokio::test]
    async fn test_execute_command_streaming() {
        let tmp = TempDir::new().unwrap();
        let work_dir = tmp.path();
        isolation::prepare_sandbox_dir(work_dir).unwrap();

        let (tx, mut rx) = tokio::sync::mpsc::channel(100);

        let request = RunCommandRequest {
            command: "echo streaming_test".to_string(),
            cwd: None,
            background: false,
            timeout: Some(10),
            envs: HashMap::new(),
        };

        let exit_code =
            execute_command_streaming(work_dir, &request, &make_env(), 30, tx).await.unwrap();
        assert_eq!(exit_code, 0);

        // Collect events
        let mut events = Vec::new();
        while let Ok(event) = rx.try_recv() {
            events.push(event);
        }

        // Should have init and execution_complete events at minimum
        assert!(events.iter().any(|e| matches!(e.event_type, StreamEventType::Init)));
        assert!(events
            .iter()
            .any(|e| matches!(e.event_type, StreamEventType::ExecutionComplete)));
    }

    #[test]
    fn test_get_shell_args() {
        let (shell, arg) = get_shell_args();
        if cfg!(windows) {
            assert_eq!(shell, "cmd");
            assert_eq!(arg, "/C");
        } else {
            assert_eq!(shell, "sh");
            assert_eq!(arg, "-c");
        }
    }

    #[tokio::test]
    async fn test_execute_multiline_output() {
        let tmp = TempDir::new().unwrap();
        let work_dir = tmp.path();
        isolation::prepare_sandbox_dir(work_dir).unwrap();

        let request = RunCommandRequest {
            command: if cfg!(windows) {
                "echo line1 & echo line2 & echo line3".to_string()
            } else {
                "echo line1; echo line2; echo line3".to_string()
            },
            cwd: None,
            background: false,
            timeout: Some(10),
            envs: HashMap::new(),
        };

        let result = execute_command(work_dir, &request, &make_env(), 30).await.unwrap();
        assert!(result.stdout.contains("line1"));
        assert!(result.stdout.contains("line2"));
        assert!(result.stdout.contains("line3"));
    }
}
