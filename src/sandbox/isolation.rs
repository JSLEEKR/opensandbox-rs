//! Process isolation for sandboxes.
//!
//! On Linux, uses process groups for basic isolation.
//! On Windows, uses job objects concept via process groups.
//! This is a lightweight isolation layer — not container-level.

use std::path::Path;
use std::process::Command;

use crate::error::{AppError, AppResult};

/// Isolation configuration for a sandbox.
#[derive(Debug, Clone)]
pub struct IsolationConfig {
    /// Working directory for the sandbox.
    pub work_dir: std::path::PathBuf,
    /// Environment variables to set.
    pub env: std::collections::HashMap<String, String>,
}

/// Prepare the sandbox working directory with basic isolation structure.
pub fn prepare_sandbox_dir(work_dir: &Path) -> AppResult<()> {
    // Create standard subdirectories
    let subdirs = ["home", "tmp", "workspace"];
    for subdir in &subdirs {
        let dir = work_dir.join(subdir);
        std::fs::create_dir_all(&dir).map_err(|e| {
            AppError::Internal(format!(
                "failed to create sandbox dir {:?}: {}",
                dir, e
            ))
        })?;
    }
    Ok(())
}

/// Configure a Command with sandbox isolation settings.
#[allow(dead_code)]
pub fn configure_command(cmd: &mut Command, config: &IsolationConfig) {
    // Set working directory
    cmd.current_dir(&config.work_dir);

    // Clear environment and set sandbox-specific vars
    cmd.env_clear();

    // Set basic environment
    cmd.env("HOME", config.work_dir.join("home"));
    cmd.env("TMPDIR", config.work_dir.join("tmp"));
    cmd.env("SANDBOX_DIR", &config.work_dir);

    // Platform-specific PATH
    if cfg!(windows) {
        cmd.env(
            "PATH",
            std::env::var("PATH").unwrap_or_default(),
        );
        cmd.env("SYSTEMROOT", std::env::var("SYSTEMROOT").unwrap_or_default());
    } else {
        cmd.env("PATH", "/usr/local/bin:/usr/bin:/bin");
    }

    // Set user-provided environment variables
    for (key, value) in &config.env {
        cmd.env(key, value);
    }

    // On Unix, create new process group for isolation
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }

    // On Windows, create new process group
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x00000200;
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP);
    }
}

/// Clean up the sandbox directory.
pub fn cleanup_sandbox_dir(work_dir: &Path) -> AppResult<()> {
    if work_dir.exists() {
        std::fs::remove_dir_all(work_dir).map_err(|e| {
            AppError::Internal(format!(
                "failed to remove sandbox dir {:?}: {}",
                work_dir, e
            ))
        })?;
    }
    Ok(())
}

/// Validate that a path is within the sandbox boundary.
///
/// For paths that don't exist yet, we normalize and check that the resolved
/// path stays within the work_dir. For existing paths, we canonicalize.
pub fn validate_path(work_dir: &Path, requested: &str) -> AppResult<std::path::PathBuf> {
    let requested_path = if Path::new(requested).is_absolute() {
        Path::new(requested).to_path_buf()
    } else {
        work_dir.join(requested)
    };

    let canonical_work = work_dir
        .canonicalize()
        .map_err(|e| AppError::FileError(format!("failed to canonicalize work_dir: {}", e)))?;

    // If the path exists, canonicalize it for exact checking
    if requested_path.exists() {
        let canonical_requested = requested_path.canonicalize().map_err(|e| {
            AppError::FileError(format!("failed to canonicalize path: {}", e))
        })?;

        if !canonical_requested.starts_with(&canonical_work) {
            return Err(AppError::FileError(format!(
                "path escapes sandbox boundary: {}",
                requested
            )));
        }

        return Ok(canonical_requested);
    }

    // For non-existent paths, walk up to find the nearest existing ancestor,
    // canonicalize it, then append the remaining components.
    let mut existing_ancestor = requested_path.as_path();
    let mut remaining_components = Vec::new();

    loop {
        if existing_ancestor.exists() {
            break;
        }
        if let Some(name) = existing_ancestor.file_name() {
            remaining_components.push(name.to_os_string());
            existing_ancestor = match existing_ancestor.parent() {
                Some(p) => p,
                None => break,
            };
        } else {
            break;
        }
    }

    let canonical_ancestor = if existing_ancestor.exists() {
        existing_ancestor.canonicalize().map_err(|e| {
            AppError::FileError(format!("failed to canonicalize ancestor: {}", e))
        })?
    } else {
        // No ancestor exists — normalize without filesystem access
        normalize_path(&requested_path)
    };

    // Rebuild the full path from the canonical ancestor + remaining components
    let mut resolved = canonical_ancestor;
    for component in remaining_components.into_iter().rev() {
        // Reject ".." components in the remaining path
        if component == ".." {
            return Err(AppError::FileError(format!(
                "path escapes sandbox boundary: {}",
                requested
            )));
        }
        resolved = resolved.join(component);
    }

    // Check containment
    if !resolved.starts_with(&canonical_work) {
        return Err(AppError::FileError(format!(
            "path escapes sandbox boundary: {}",
            requested
        )));
    }

    Ok(resolved)
}

/// Normalize a path by resolving `.` and `..` components without filesystem access.
fn normalize_path(path: &Path) -> std::path::PathBuf {
    let mut components = Vec::new();
    for component in path.components() {
        match component {
            std::path::Component::ParentDir => {
                components.pop();
            }
            std::path::Component::CurDir => {}
            other => {
                components.push(other);
            }
        }
    }
    components.iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_prepare_sandbox_dir() {
        let tmp = TempDir::new().unwrap();
        let work_dir = tmp.path().join("sandbox");
        std::fs::create_dir_all(&work_dir).unwrap();
        prepare_sandbox_dir(&work_dir).unwrap();

        assert!(work_dir.join("home").exists());
        assert!(work_dir.join("tmp").exists());
        assert!(work_dir.join("workspace").exists());
    }

    #[test]
    fn test_cleanup_sandbox_dir() {
        let tmp = TempDir::new().unwrap();
        let work_dir = tmp.path().join("sandbox");
        std::fs::create_dir_all(&work_dir).unwrap();
        prepare_sandbox_dir(&work_dir).unwrap();
        cleanup_sandbox_dir(&work_dir).unwrap();
        assert!(!work_dir.exists());
    }

    #[test]
    fn test_cleanup_nonexistent_dir() {
        let result = cleanup_sandbox_dir(Path::new("/nonexistent/sandbox"));
        assert!(result.is_ok());
    }

    #[test]
    fn test_validate_path_within_sandbox() {
        let tmp = TempDir::new().unwrap();
        let work_dir = tmp.path();
        std::fs::create_dir_all(work_dir.join("subdir")).unwrap();
        std::fs::write(work_dir.join("subdir/file.txt"), "test").unwrap();

        let result = validate_path(work_dir, "subdir/file.txt");
        assert!(result.is_ok());
    }

    #[test]
    fn test_validate_path_escape_attempt() {
        let tmp = TempDir::new().unwrap();
        let work_dir = tmp.path();

        let result = validate_path(work_dir, "../../etc/passwd");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("escapes sandbox boundary"));
    }

    #[test]
    fn test_validate_path_absolute_within() {
        let tmp = TempDir::new().unwrap();
        let work_dir = tmp.path();
        let file_path = work_dir.join("test.txt");
        std::fs::write(&file_path, "test").unwrap();

        let abs_path = file_path.to_string_lossy().to_string();
        let result = validate_path(work_dir, &abs_path);
        assert!(result.is_ok());
    }

    #[test]
    fn test_validate_path_nonexistent_file_in_sandbox() {
        let tmp = TempDir::new().unwrap();
        let work_dir = tmp.path();

        // A non-existent file within the sandbox should be fine
        let result = validate_path(work_dir, "new_file.txt");
        assert!(result.is_ok());
    }

    #[test]
    fn test_normalize_path() {
        let path = Path::new("/a/b/../c/./d");
        let normalized = normalize_path(path);
        assert_eq!(normalized, Path::new("/a/c/d"));
    }

    #[test]
    fn test_normalize_path_no_changes() {
        let path = Path::new("/a/b/c");
        let normalized = normalize_path(path);
        assert_eq!(normalized, Path::new("/a/b/c"));
    }

    #[test]
    fn test_configure_command_sets_work_dir() {
        let tmp = TempDir::new().unwrap();
        let config = IsolationConfig {
            work_dir: tmp.path().to_path_buf(),
            env: std::collections::HashMap::new(),
        };

        let mut cmd = Command::new("echo");
        configure_command(&mut cmd, &config);
        // We can't easily inspect Command internals, but this should not panic
    }

    #[test]
    fn test_configure_command_with_env() {
        let tmp = TempDir::new().unwrap();
        let mut env = std::collections::HashMap::new();
        env.insert("MY_VAR".to_string(), "my_value".to_string());

        let config = IsolationConfig {
            work_dir: tmp.path().to_path_buf(),
            env,
        };

        let mut cmd = Command::new("echo");
        configure_command(&mut cmd, &config);
    }

    #[test]
    fn test_validate_path_nonexistent_nested_in_sandbox() {
        let tmp = TempDir::new().unwrap();
        let work_dir = tmp.path();
        prepare_sandbox_dir(work_dir).unwrap();

        // Deep non-existent path within sandbox
        let result = validate_path(work_dir, "subdir/nested/deep/file.txt");
        assert!(result.is_ok());
    }

    #[test]
    fn test_validate_path_dot_component() {
        let tmp = TempDir::new().unwrap();
        let work_dir = tmp.path();
        prepare_sandbox_dir(work_dir).unwrap();

        let result = validate_path(work_dir, "./workspace/test.txt");
        assert!(result.is_ok());
    }

    #[test]
    fn test_validate_path_dotdot_in_middle_staying_in_sandbox() {
        let tmp = TempDir::new().unwrap();
        let work_dir = tmp.path();
        prepare_sandbox_dir(work_dir).unwrap();

        // workspace/../home should still be in sandbox
        let result = validate_path(work_dir, "workspace/../home");
        assert!(result.is_ok());
    }

    #[test]
    fn test_isolation_config_clone() {
        let config = IsolationConfig {
            work_dir: std::path::PathBuf::from("/tmp/test"),
            env: std::collections::HashMap::new(),
        };
        let cloned = config.clone();
        assert_eq!(cloned.work_dir, config.work_dir);
    }

    #[test]
    fn test_prepare_sandbox_dir_idempotent() {
        let tmp = TempDir::new().unwrap();
        let work_dir = tmp.path();
        prepare_sandbox_dir(work_dir).unwrap();
        // Calling again should not fail
        prepare_sandbox_dir(work_dir).unwrap();
        assert!(work_dir.join("home").exists());
    }
}
