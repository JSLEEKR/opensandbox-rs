pub mod python;
pub mod node;
pub mod shell;

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use crate::config::InterpreterConfig;
use crate::error::{AppError, AppResult};
use crate::sandbox::types::{CodeLanguage, CodeResult};

/// Execute code in the appropriate interpreter.
pub async fn execute_code(
    work_dir: &Path,
    code: &str,
    language: CodeLanguage,
    env: &HashMap<String, String>,
    timeout_secs: u64,
    config: &InterpreterConfig,
) -> AppResult<CodeResult> {
    let start = Instant::now();

    let result = match language {
        CodeLanguage::Python => {
            python::execute(work_dir, code, env, timeout_secs, &config.python_path).await
        }
        CodeLanguage::Node => {
            node::execute(work_dir, code, env, timeout_secs, &config.node_path).await
        }
        CodeLanguage::Shell => {
            shell::execute(work_dir, code, env, timeout_secs, &config.shell_path).await
        }
    };

    let elapsed = start.elapsed().as_millis() as u64;

    match result {
        Ok(mut r) => {
            r.execution_time_ms = elapsed;
            Ok(r)
        }
        Err(e) => Err(e),
    }
}

/// Check if a given interpreter is available on the system.
#[allow(dead_code)]
pub fn check_interpreter_available(path: &str) -> bool {
    which::which(path).is_ok()
}

/// Write code to a temporary file in the sandbox and return its path.
pub fn write_temp_code_file(
    work_dir: &Path,
    code: &str,
    extension: &str,
) -> AppResult<std::path::PathBuf> {
    let tmp_dir = work_dir.join("tmp");
    std::fs::create_dir_all(&tmp_dir).map_err(|e| {
        AppError::InterpreterError(format!("failed to create tmp dir: {}", e))
    })?;

    let filename = format!("code_{}.{}", uuid::Uuid::new_v4(), extension);
    let file_path = tmp_dir.join(&filename);

    std::fs::write(&file_path, code).map_err(|e| {
        AppError::InterpreterError(format!("failed to write code file: {}", e))
    })?;

    Ok(file_path)
}

/// Execute a process with timeout and collect output.
pub async fn run_interpreter_process(
    program: &str,
    args: &[&str],
    work_dir: &Path,
    env: &HashMap<String, String>,
    timeout_secs: u64,
) -> AppResult<CodeResult> {
    use std::process::Stdio;
    use tokio::io::AsyncReadExt;
    use tokio::process::Command;

    let mut cmd = Command::new(program);
    for arg in args {
        cmd.arg(arg);
    }

    cmd.current_dir(work_dir);
    cmd.env_clear();

    // Set basic env
    if cfg!(windows) {
        cmd.env("PATH", std::env::var("PATH").unwrap_or_default());
        cmd.env("SYSTEMROOT", std::env::var("SYSTEMROOT").unwrap_or_default());
        if let Ok(val) = std::env::var("PATHEXT") {
            cmd.env("PATHEXT", val);
        }
    } else {
        cmd.env("PATH", "/usr/local/bin:/usr/bin:/bin");
    }

    cmd.env("HOME", work_dir.join("home"));
    cmd.env("TMPDIR", work_dir.join("tmp"));

    for (k, v) in env {
        cmd.env(k, v);
    }

    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());

    let mut child = cmd.spawn().map_err(|e| {
        AppError::InterpreterError(format!("failed to spawn {}: {}", program, e))
    })?;

    let result = if timeout_secs > 0 {
        tokio::time::timeout(
            std::time::Duration::from_secs(timeout_secs),
            async {
                let mut stdout_buf = Vec::new();
                let mut stderr_buf = Vec::new();

                if let Some(mut stdout) = child.stdout.take() {
                    stdout.read_to_end(&mut stdout_buf).await.ok();
                }
                if let Some(mut stderr) = child.stderr.take() {
                    stderr.read_to_end(&mut stderr_buf).await.ok();
                }

                let status = child.wait().await.map_err(|e| {
                    AppError::InterpreterError(format!("process wait failed: {}", e))
                })?;

                Ok::<_, AppError>((
                    status.code().unwrap_or(-1),
                    String::from_utf8_lossy(&stdout_buf).to_string(),
                    String::from_utf8_lossy(&stderr_buf).to_string(),
                ))
            },
        )
        .await
        .map_err(|_| {
            let _ = child.start_kill();
            AppError::Timeout(format!("code execution timed out after {} seconds", timeout_secs))
        })?
    } else {
        let mut stdout_buf = Vec::new();
        let mut stderr_buf = Vec::new();

        if let Some(mut stdout) = child.stdout.take() {
            stdout.read_to_end(&mut stdout_buf).await.ok();
        }
        if let Some(mut stderr) = child.stderr.take() {
            stderr.read_to_end(&mut stderr_buf).await.ok();
        }

        let status = child.wait().await.map_err(|e| {
            AppError::InterpreterError(format!("process wait failed: {}", e))
        })?;

        Ok((
            status.code().unwrap_or(-1),
            String::from_utf8_lossy(&stdout_buf).to_string(),
            String::from_utf8_lossy(&stderr_buf).to_string(),
        ))
    }?;

    Ok(CodeResult {
        stdout: result.1,
        stderr: result.2,
        exit_code: result.0,
        result: None,
        execution_time_ms: 0, // Will be set by caller
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::isolation;
    use tempfile::TempDir;

    #[test]
    fn test_write_temp_code_file() {
        let tmp = TempDir::new().unwrap();
        let work_dir = tmp.path();
        isolation::prepare_sandbox_dir(work_dir).unwrap();

        let path = write_temp_code_file(work_dir, "print('hello')", "py").unwrap();
        assert!(path.exists());
        assert!(path.to_string_lossy().ends_with(".py"));

        let content = std::fs::read_to_string(&path).unwrap();
        assert_eq!(content, "print('hello')");
    }

    #[test]
    fn test_write_temp_code_file_js() {
        let tmp = TempDir::new().unwrap();
        let work_dir = tmp.path();
        isolation::prepare_sandbox_dir(work_dir).unwrap();

        let path = write_temp_code_file(work_dir, "console.log('hi')", "js").unwrap();
        assert!(path.exists());
        assert!(path.to_string_lossy().ends_with(".js"));
    }

    #[test]
    fn test_write_temp_code_file_sh() {
        let tmp = TempDir::new().unwrap();
        let work_dir = tmp.path();
        isolation::prepare_sandbox_dir(work_dir).unwrap();

        let path = write_temp_code_file(work_dir, "echo hello", "sh").unwrap();
        assert!(path.exists());
    }

    #[test]
    fn test_check_interpreter_available() {
        // cmd/sh should be available on any system
        if cfg!(windows) {
            assert!(check_interpreter_available("cmd"));
        } else {
            assert!(check_interpreter_available("sh"));
        }
        // This should not be available
        assert!(!check_interpreter_available("nonexistent_interpreter_xyz"));
    }

    #[tokio::test]
    async fn test_execute_shell_code() {
        let tmp = TempDir::new().unwrap();
        let work_dir = tmp.path();
        isolation::prepare_sandbox_dir(work_dir).unwrap();

        let config = InterpreterConfig::default();
        let env = HashMap::new();

        let code = if cfg!(windows) {
            "echo hello_from_shell"
        } else {
            "echo hello_from_shell"
        };

        let result = execute_code(work_dir, code, CodeLanguage::Shell, &env, 10, &config).await;
        assert!(result.is_ok());
        let result = result.unwrap();
        assert_eq!(result.exit_code, 0);
        assert!(result.stdout.contains("hello_from_shell"));
        assert!(result.execution_time_ms > 0 || result.execution_time_ms == 0); // Just runs
    }
}
