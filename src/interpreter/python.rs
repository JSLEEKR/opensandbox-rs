//! Python code execution.

use std::collections::HashMap;
use std::path::Path;

use crate::error::AppResult;
use crate::sandbox::types::CodeResult;
use super::{run_interpreter_process, write_temp_code_file};

/// Execute Python code in the sandbox.
pub async fn execute(
    work_dir: &Path,
    code: &str,
    env: &HashMap<String, String>,
    timeout_secs: u64,
    python_path: &str,
) -> AppResult<CodeResult> {
    let code_file = write_temp_code_file(work_dir, code, "py")?;
    let code_path = code_file.to_string_lossy().to_string();

    let result = run_interpreter_process(
        python_path,
        &[&code_path],
        work_dir,
        env,
        timeout_secs,
    )
    .await;

    // Clean up temp file (best effort)
    let _ = std::fs::remove_file(&code_file);

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::isolation;
    use tempfile::TempDir;

    fn has_python() -> bool {
        super::super::check_interpreter_available("python")
            || super::super::check_interpreter_available("python3")
    }

    fn python_path() -> String {
        // On Windows, prefer "python" because "python3" may be a Microsoft Store stub
        if cfg!(windows) {
            if super::super::check_interpreter_available("python") {
                return "python".to_string();
            }
        }
        if super::super::check_interpreter_available("python3") {
            "python3".to_string()
        } else {
            "python".to_string()
        }
    }

    #[tokio::test]
    async fn test_python_hello_world() {
        if !has_python() {
            eprintln!("SKIP: python not available");
            return;
        }
        let tmp = TempDir::new().unwrap();
        isolation::prepare_sandbox_dir(tmp.path()).unwrap();

        let result = execute(
            tmp.path(),
            "print('hello from python')",
            &HashMap::new(),
            10,
            &python_path(),
        )
        .await
        .unwrap();

        assert_eq!(result.exit_code, 0);
        assert!(result.stdout.contains("hello from python"));
    }

    #[tokio::test]
    async fn test_python_arithmetic() {
        if !has_python() {
            eprintln!("SKIP: python not available");
            return;
        }
        let tmp = TempDir::new().unwrap();
        isolation::prepare_sandbox_dir(tmp.path()).unwrap();

        let result = execute(
            tmp.path(),
            "print(2 + 3)",
            &HashMap::new(),
            10,
            &python_path(),
        )
        .await
        .unwrap();

        assert_eq!(result.exit_code, 0);
        assert!(result.stdout.trim().contains("5"));
    }

    #[tokio::test]
    async fn test_python_error() {
        if !has_python() {
            eprintln!("SKIP: python not available");
            return;
        }
        let tmp = TempDir::new().unwrap();
        isolation::prepare_sandbox_dir(tmp.path()).unwrap();

        let result = execute(
            tmp.path(),
            "raise ValueError('test error')",
            &HashMap::new(),
            10,
            &python_path(),
        )
        .await
        .unwrap();

        assert_ne!(result.exit_code, 0);
        assert!(result.stderr.contains("ValueError"));
    }

    #[tokio::test]
    async fn test_python_env_vars() {
        if !has_python() {
            eprintln!("SKIP: python not available");
            return;
        }
        let tmp = TempDir::new().unwrap();
        isolation::prepare_sandbox_dir(tmp.path()).unwrap();

        let mut env = HashMap::new();
        env.insert("TEST_VAR".to_string(), "from_env".to_string());

        let result = execute(
            tmp.path(),
            "import os; print(os.environ.get('TEST_VAR', 'missing'))",
            &env,
            10,
            &python_path(),
        )
        .await
        .unwrap();

        assert_eq!(result.exit_code, 0);
        assert!(result.stdout.contains("from_env"));
    }

    #[tokio::test]
    async fn test_python_multiline() {
        if !has_python() {
            eprintln!("SKIP: python not available");
            return;
        }
        let tmp = TempDir::new().unwrap();
        isolation::prepare_sandbox_dir(tmp.path()).unwrap();

        let code = r#"
for i in range(3):
    print(f"line {i}")
"#;
        let result = execute(
            tmp.path(),
            code,
            &HashMap::new(),
            10,
            &python_path(),
        )
        .await
        .unwrap();

        assert_eq!(result.exit_code, 0);
        assert!(result.stdout.contains("line 0"));
        assert!(result.stdout.contains("line 1"));
        assert!(result.stdout.contains("line 2"));
    }

    #[tokio::test]
    async fn test_python_file_operations() {
        if !has_python() {
            eprintln!("SKIP: python not available");
            return;
        }
        let tmp = TempDir::new().unwrap();
        isolation::prepare_sandbox_dir(tmp.path()).unwrap();

        // Write and read a file within the sandbox
        let code = r#"
with open('test_output.txt', 'w') as f:
    f.write('written by python')
with open('test_output.txt', 'r') as f:
    print(f.read())
"#;
        let result = execute(
            tmp.path(),
            code,
            &HashMap::new(),
            10,
            &python_path(),
        )
        .await
        .unwrap();

        assert_eq!(result.exit_code, 0);
        assert!(result.stdout.contains("written by python"));
    }
}
