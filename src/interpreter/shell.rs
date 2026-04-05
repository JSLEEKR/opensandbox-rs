//! Shell code execution.

use std::collections::HashMap;
use std::path::Path;

use crate::error::AppResult;
use crate::sandbox::types::CodeResult;
use super::run_interpreter_process;

/// Execute shell code in the sandbox.
pub async fn execute(
    work_dir: &Path,
    code: &str,
    env: &HashMap<String, String>,
    timeout_secs: u64,
    shell_path: &str,
) -> AppResult<CodeResult> {
    let (program, args) = if cfg!(windows) {
        ("cmd", vec!["/C", code])
    } else {
        (shell_path, vec!["-c", code])
    };

    let arg_refs: Vec<&str> = args.iter().map(|s| s.as_ref()).collect();
    run_interpreter_process(program, &arg_refs, work_dir, env, timeout_secs).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::isolation;
    use tempfile::TempDir;

    fn default_shell() -> String {
        if cfg!(windows) {
            "cmd".to_string()
        } else {
            "/bin/sh".to_string()
        }
    }

    #[tokio::test]
    async fn test_shell_echo() {
        let tmp = TempDir::new().unwrap();
        isolation::prepare_sandbox_dir(tmp.path()).unwrap();

        let result = execute(
            tmp.path(),
            "echo hello_shell",
            &HashMap::new(),
            10,
            &default_shell(),
        )
        .await
        .unwrap();

        assert_eq!(result.exit_code, 0);
        assert!(result.stdout.contains("hello_shell"));
    }

    #[tokio::test]
    async fn test_shell_exit_code() {
        let tmp = TempDir::new().unwrap();
        isolation::prepare_sandbox_dir(tmp.path()).unwrap();

        let code = if cfg!(windows) {
            "exit /b 7"
        } else {
            "exit 7"
        };

        let result = execute(
            tmp.path(),
            code,
            &HashMap::new(),
            10,
            &default_shell(),
        )
        .await
        .unwrap();

        assert_eq!(result.exit_code, 7);
    }

    #[tokio::test]
    async fn test_shell_env_var() {
        let tmp = TempDir::new().unwrap();
        isolation::prepare_sandbox_dir(tmp.path()).unwrap();

        let mut env = HashMap::new();
        env.insert("SHELL_TEST".to_string(), "shell_val".to_string());

        let code = if cfg!(windows) {
            "echo %SHELL_TEST%"
        } else {
            "echo $SHELL_TEST"
        };

        let result = execute(
            tmp.path(),
            code,
            &env,
            10,
            &default_shell(),
        )
        .await
        .unwrap();

        assert_eq!(result.exit_code, 0);
        assert!(result.stdout.contains("shell_val"));
    }

    #[tokio::test]
    async fn test_shell_multiline() {
        let tmp = TempDir::new().unwrap();
        isolation::prepare_sandbox_dir(tmp.path()).unwrap();

        let code = if cfg!(windows) {
            "echo first & echo second & echo third"
        } else {
            "echo first; echo second; echo third"
        };

        let result = execute(
            tmp.path(),
            code,
            &HashMap::new(),
            10,
            &default_shell(),
        )
        .await
        .unwrap();

        assert_eq!(result.exit_code, 0);
        assert!(result.stdout.contains("first"));
        assert!(result.stdout.contains("second"));
        assert!(result.stdout.contains("third"));
    }

    #[tokio::test]
    async fn test_shell_stderr() {
        let tmp = TempDir::new().unwrap();
        isolation::prepare_sandbox_dir(tmp.path()).unwrap();

        let code = if cfg!(windows) {
            "echo err_msg 1>&2"
        } else {
            "echo err_msg >&2"
        };

        let result = execute(
            tmp.path(),
            code,
            &HashMap::new(),
            10,
            &default_shell(),
        )
        .await
        .unwrap();

        assert!(result.stderr.contains("err_msg"));
    }

    #[tokio::test]
    async fn test_shell_file_creation() {
        let tmp = TempDir::new().unwrap();
        isolation::prepare_sandbox_dir(tmp.path()).unwrap();

        let code = if cfg!(windows) {
            "echo test_content > test_file.txt && type test_file.txt"
        } else {
            "echo test_content > test_file.txt && cat test_file.txt"
        };

        let result = execute(
            tmp.path(),
            code,
            &HashMap::new(),
            10,
            &default_shell(),
        )
        .await
        .unwrap();

        assert_eq!(result.exit_code, 0);
        assert!(result.stdout.contains("test_content"));
    }

    #[tokio::test]
    async fn test_shell_pipe() {
        if cfg!(windows) {
            return; // Pipe semantics differ on Windows
        }
        let tmp = TempDir::new().unwrap();
        isolation::prepare_sandbox_dir(tmp.path()).unwrap();

        let result = execute(
            tmp.path(),
            "echo 'hello world' | wc -w",
            &HashMap::new(),
            10,
            &default_shell(),
        )
        .await
        .unwrap();

        assert_eq!(result.exit_code, 0);
        assert!(result.stdout.trim().contains("2"));
    }
}
