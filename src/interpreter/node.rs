//! Node.js code execution.

use std::collections::HashMap;
use std::path::Path;

use crate::error::AppResult;
use crate::sandbox::types::CodeResult;
use super::{run_interpreter_process, write_temp_code_file};

/// Execute Node.js code in the sandbox.
pub async fn execute(
    work_dir: &Path,
    code: &str,
    env: &HashMap<String, String>,
    timeout_secs: u64,
    node_path: &str,
) -> AppResult<CodeResult> {
    let code_file = write_temp_code_file(work_dir, code, "js")?;
    let code_path = code_file.to_string_lossy().to_string();

    let result = run_interpreter_process(
        node_path,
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

    fn has_node() -> bool {
        super::super::check_interpreter_available("node")
    }

    #[tokio::test]
    async fn test_node_hello_world() {
        if !has_node() {
            eprintln!("SKIP: node not available");
            return;
        }
        let tmp = TempDir::new().unwrap();
        isolation::prepare_sandbox_dir(tmp.path()).unwrap();

        let result = execute(
            tmp.path(),
            "console.log('hello from node')",
            &HashMap::new(),
            10,
            "node",
        )
        .await
        .unwrap();

        assert_eq!(result.exit_code, 0);
        assert!(result.stdout.contains("hello from node"));
    }

    #[tokio::test]
    async fn test_node_arithmetic() {
        if !has_node() {
            eprintln!("SKIP: node not available");
            return;
        }
        let tmp = TempDir::new().unwrap();
        isolation::prepare_sandbox_dir(tmp.path()).unwrap();

        let result = execute(
            tmp.path(),
            "console.log(10 * 20)",
            &HashMap::new(),
            10,
            "node",
        )
        .await
        .unwrap();

        assert_eq!(result.exit_code, 0);
        assert!(result.stdout.trim().contains("200"));
    }

    #[tokio::test]
    async fn test_node_error() {
        if !has_node() {
            eprintln!("SKIP: node not available");
            return;
        }
        let tmp = TempDir::new().unwrap();
        isolation::prepare_sandbox_dir(tmp.path()).unwrap();

        let result = execute(
            tmp.path(),
            "throw new Error('test error')",
            &HashMap::new(),
            10,
            "node",
        )
        .await
        .unwrap();

        assert_ne!(result.exit_code, 0);
        assert!(result.stderr.contains("Error"));
    }

    #[tokio::test]
    async fn test_node_env_vars() {
        if !has_node() {
            eprintln!("SKIP: node not available");
            return;
        }
        let tmp = TempDir::new().unwrap();
        isolation::prepare_sandbox_dir(tmp.path()).unwrap();

        let mut env = HashMap::new();
        env.insert("NODE_TEST".to_string(), "node_value".to_string());

        let result = execute(
            tmp.path(),
            "console.log(process.env.NODE_TEST)",
            &env,
            10,
            "node",
        )
        .await
        .unwrap();

        assert_eq!(result.exit_code, 0);
        assert!(result.stdout.contains("node_value"));
    }

    #[tokio::test]
    async fn test_node_json_output() {
        if !has_node() {
            eprintln!("SKIP: node not available");
            return;
        }
        let tmp = TempDir::new().unwrap();
        isolation::prepare_sandbox_dir(tmp.path()).unwrap();

        let result = execute(
            tmp.path(),
            "console.log(JSON.stringify({name: 'test', value: 42}))",
            &HashMap::new(),
            10,
            "node",
        )
        .await
        .unwrap();

        assert_eq!(result.exit_code, 0);
        assert!(result.stdout.contains("\"name\""));
    }

    #[tokio::test]
    async fn test_node_async() {
        if !has_node() {
            eprintln!("SKIP: node not available");
            return;
        }
        let tmp = TempDir::new().unwrap();
        isolation::prepare_sandbox_dir(tmp.path()).unwrap();

        let code = r#"
async function main() {
    const result = await Promise.resolve(42);
    console.log(`result: ${result}`);
}
main();
"#;
        let result = execute(
            tmp.path(),
            code,
            &HashMap::new(),
            10,
            "node",
        )
        .await
        .unwrap();

        assert_eq!(result.exit_code, 0);
        assert!(result.stdout.contains("result: 42"));
    }

    #[tokio::test]
    async fn test_node_file_operations() {
        if !has_node() {
            eprintln!("SKIP: node not available");
            return;
        }
        let tmp = TempDir::new().unwrap();
        isolation::prepare_sandbox_dir(tmp.path()).unwrap();

        let code = r#"
const fs = require('fs');
fs.writeFileSync('node_test.txt', 'written by node');
const content = fs.readFileSync('node_test.txt', 'utf8');
console.log(content);
"#;
        let result = execute(
            tmp.path(),
            code,
            &HashMap::new(),
            10,
            "node",
        )
        .await
        .unwrap();

        assert_eq!(result.exit_code, 0);
        assert!(result.stdout.contains("written by node"));
    }
}
