//! Sandbox filesystem operations — upload, download, list, search, move, delete.

use std::path::Path;

use chrono::{DateTime, Utc};

use crate::error::{AppError, AppResult};
use crate::sandbox::isolation;
use crate::sandbox::types::FileInfo;

/// Get file/directory metadata.
pub fn get_file_info(work_dir: &Path, path: &str) -> AppResult<FileInfo> {
    let resolved = isolation::validate_path(work_dir, path)?;

    let metadata = std::fs::metadata(&resolved).map_err(|e| {
        AppError::FileError(format!("failed to get metadata for {:?}: {}", resolved, e))
    })?;

    let modified: DateTime<Utc> = metadata
        .modified()
        .map(|t| t.into())
        .unwrap_or_else(|_| Utc::now());

    let created: DateTime<Utc> = metadata
        .created()
        .map(|t| t.into())
        .unwrap_or_else(|_| Utc::now());

    // Strip the work_dir prefix for the response path
    let display_path = resolved
        .strip_prefix(work_dir)
        .unwrap_or(&resolved)
        .to_string_lossy()
        .to_string();

    Ok(FileInfo {
        path: display_path,
        size: metadata.len(),
        is_dir: metadata.is_dir(),
        modified_at: modified,
        created_at: created,
        mode: get_file_mode(&metadata),
    })
}

/// Read file contents as bytes.
pub fn read_file(work_dir: &Path, path: &str) -> AppResult<Vec<u8>> {
    let resolved = isolation::validate_path(work_dir, path)?;

    if !resolved.exists() {
        return Err(AppError::FileError(format!("file not found: {}", path)));
    }

    if resolved.is_dir() {
        return Err(AppError::FileError(format!("path is a directory: {}", path)));
    }

    std::fs::read(&resolved)
        .map_err(|e| AppError::FileError(format!("failed to read file {:?}: {}", resolved, e)))
}

/// Write file contents.
pub fn write_file(work_dir: &Path, path: &str, contents: &[u8]) -> AppResult<()> {
    let resolved = isolation::validate_path(work_dir, path)?;

    // Create parent directories if needed
    if let Some(parent) = resolved.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            AppError::FileError(format!("failed to create parent dirs: {}", e))
        })?;
    }

    std::fs::write(&resolved, contents)
        .map_err(|e| AppError::FileError(format!("failed to write file {:?}: {}", resolved, e)))
}

/// Delete a file.
pub fn delete_file(work_dir: &Path, path: &str) -> AppResult<()> {
    let resolved = isolation::validate_path(work_dir, path)?;

    if !resolved.exists() {
        return Err(AppError::FileError(format!("file not found: {}", path)));
    }

    if resolved.is_dir() {
        return Err(AppError::FileError(format!(
            "path is a directory, use delete_directory: {}",
            path
        )));
    }

    std::fs::remove_file(&resolved)
        .map_err(|e| AppError::FileError(format!("failed to delete file {:?}: {}", resolved, e)))
}

/// Create a directory (and parents).
pub fn create_directory(work_dir: &Path, path: &str) -> AppResult<()> {
    let resolved = isolation::validate_path(work_dir, path)?;

    std::fs::create_dir_all(&resolved).map_err(|e| {
        AppError::FileError(format!("failed to create directory {:?}: {}", resolved, e))
    })
}

/// Delete a directory recursively.
pub fn delete_directory(work_dir: &Path, path: &str) -> AppResult<()> {
    let resolved = isolation::validate_path(work_dir, path)?;

    if !resolved.exists() {
        return Err(AppError::FileError(format!("directory not found: {}", path)));
    }

    if !resolved.is_dir() {
        return Err(AppError::FileError(format!(
            "path is not a directory: {}",
            path
        )));
    }

    // Safety: prevent deleting the work_dir itself
    let canonical_work = work_dir
        .canonicalize()
        .map_err(|e| AppError::FileError(format!("failed to canonicalize work_dir: {}", e)))?;
    let canonical_resolved = resolved
        .canonicalize()
        .map_err(|e| AppError::FileError(format!("failed to canonicalize path: {}", e)))?;

    if canonical_resolved == canonical_work {
        return Err(AppError::FileError(
            "cannot delete the sandbox root directory".to_string(),
        ));
    }

    std::fs::remove_dir_all(&resolved).map_err(|e| {
        AppError::FileError(format!(
            "failed to delete directory {:?}: {}",
            resolved, e
        ))
    })
}

/// Move/rename a file or directory.
pub fn move_file(work_dir: &Path, src: &str, dest: &str) -> AppResult<()> {
    let src_resolved = isolation::validate_path(work_dir, src)?;
    let dest_resolved = isolation::validate_path(work_dir, dest)?;

    if !src_resolved.exists() {
        return Err(AppError::FileError(format!("source not found: {}", src)));
    }

    // Create parent directory of destination if needed
    if let Some(parent) = dest_resolved.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            AppError::FileError(format!("failed to create dest parent dirs: {}", e))
        })?;
    }

    std::fs::rename(&src_resolved, &dest_resolved).map_err(|e| {
        AppError::FileError(format!(
            "failed to move {:?} to {:?}: {}",
            src_resolved, dest_resolved, e
        ))
    })
}

/// List files in a directory.
pub fn list_files(work_dir: &Path, path: &str) -> AppResult<Vec<FileInfo>> {
    let resolved = isolation::validate_path(work_dir, path)?;

    if !resolved.exists() {
        return Err(AppError::FileError(format!("directory not found: {}", path)));
    }

    if !resolved.is_dir() {
        return Err(AppError::FileError(format!(
            "path is not a directory: {}",
            path
        )));
    }

    let mut files = Vec::new();
    let entries = std::fs::read_dir(&resolved).map_err(|e| {
        AppError::FileError(format!("failed to read directory {:?}: {}", resolved, e))
    })?;

    for entry in entries {
        let entry = entry.map_err(|e| {
            AppError::FileError(format!("failed to read dir entry: {}", e))
        })?;

        let metadata = entry.metadata().map_err(|e| {
            AppError::FileError(format!("failed to get entry metadata: {}", e))
        })?;

        let modified: DateTime<Utc> = metadata
            .modified()
            .map(|t| t.into())
            .unwrap_or_else(|_| Utc::now());

        let created: DateTime<Utc> = metadata
            .created()
            .map(|t| t.into())
            .unwrap_or_else(|_| Utc::now());

        let display_path = entry
            .path()
            .strip_prefix(work_dir)
            .unwrap_or(&entry.path())
            .to_string_lossy()
            .to_string();

        files.push(FileInfo {
            path: display_path,
            size: metadata.len(),
            is_dir: metadata.is_dir(),
            modified_at: modified,
            created_at: created,
            mode: get_file_mode(&metadata),
        });
    }

    // Sort by path for deterministic output
    files.sort_by(|a, b| a.path.cmp(&b.path));

    Ok(files)
}

/// Search for files matching a glob pattern.
pub fn search_files(work_dir: &Path, pattern: &str, subpath: Option<&str>) -> AppResult<Vec<FileInfo>> {
    let base = match subpath {
        Some(p) => isolation::validate_path(work_dir, p)?,
        None => work_dir.to_path_buf(),
    };

    let full_pattern = base.join(pattern).to_string_lossy().to_string();
    // Normalize separators for glob
    let normalized_pattern = full_pattern.replace('\\', "/");

    let mut results = Vec::new();

    let paths = glob::glob(&normalized_pattern).map_err(|e| {
        AppError::FileError(format!("invalid glob pattern: {}", e))
    })?;

    for entry in paths {
        match entry {
            Ok(path) => {
                // Verify the path is within the sandbox
                let path_str = path.to_string_lossy().to_string();
                if isolation::validate_path(work_dir, &path_str).is_ok() {
                    if let Ok(metadata) = std::fs::metadata(&path) {
                        let modified: DateTime<Utc> = metadata
                            .modified()
                            .map(|t| t.into())
                            .unwrap_or_else(|_| Utc::now());

                        let created: DateTime<Utc> = metadata
                            .created()
                            .map(|t| t.into())
                            .unwrap_or_else(|_| Utc::now());

                        let display_path = path
                            .strip_prefix(work_dir)
                            .unwrap_or(&path)
                            .to_string_lossy()
                            .to_string();

                        results.push(FileInfo {
                            path: display_path,
                            size: metadata.len(),
                            is_dir: metadata.is_dir(),
                            modified_at: modified,
                            created_at: created,
                            mode: get_file_mode(&metadata),
                        });
                    }
                }
            }
            Err(_) => continue,
        }
    }

    results.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(results)
}

/// Replace text in a file.
pub fn replace_in_file(work_dir: &Path, path: &str, old: &str, new: &str) -> AppResult<usize> {
    let resolved = isolation::validate_path(work_dir, path)?;

    let content = std::fs::read_to_string(&resolved).map_err(|e| {
        AppError::FileError(format!("failed to read file {:?}: {}", resolved, e))
    })?;

    let count = content.matches(old).count();
    if count == 0 {
        return Ok(0);
    }

    let new_content = content.replace(old, new);
    std::fs::write(&resolved, new_content).map_err(|e| {
        AppError::FileError(format!("failed to write file {:?}: {}", resolved, e))
    })?;

    Ok(count)
}

#[cfg(unix)]
fn get_file_mode(metadata: &std::fs::Metadata) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    Some(metadata.permissions().mode())
}

#[cfg(not(unix))]
fn get_file_mode(_metadata: &std::fs::Metadata) -> Option<u32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn setup_sandbox() -> TempDir {
        let tmp = TempDir::new().unwrap();
        isolation::prepare_sandbox_dir(tmp.path()).unwrap();
        tmp
    }

    #[test]
    fn test_write_and_read_file() {
        let tmp = setup_sandbox();
        let work_dir = tmp.path();

        write_file(work_dir, "test.txt", b"hello world").unwrap();
        let contents = read_file(work_dir, "test.txt").unwrap();
        assert_eq!(contents, b"hello world");
    }

    #[test]
    fn test_write_file_with_subdirectory() {
        let tmp = setup_sandbox();
        let work_dir = tmp.path();

        write_file(work_dir, "subdir/nested/test.txt", b"nested content").unwrap();
        let contents = read_file(work_dir, "subdir/nested/test.txt").unwrap();
        assert_eq!(contents, b"nested content");
    }

    #[test]
    fn test_read_nonexistent_file() {
        let tmp = setup_sandbox();
        let result = read_file(tmp.path(), "nonexistent.txt");
        assert!(result.is_err());
    }

    #[test]
    fn test_read_directory_as_file() {
        let tmp = setup_sandbox();
        let result = read_file(tmp.path(), "workspace");
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("directory"));
    }

    #[test]
    fn test_delete_file() {
        let tmp = setup_sandbox();
        let work_dir = tmp.path();

        write_file(work_dir, "to_delete.txt", b"delete me").unwrap();
        assert!(work_dir.join("to_delete.txt").exists());

        delete_file(work_dir, "to_delete.txt").unwrap();
        assert!(!work_dir.join("to_delete.txt").exists());
    }

    #[test]
    fn test_delete_nonexistent_file() {
        let tmp = setup_sandbox();
        let result = delete_file(tmp.path(), "nonexistent.txt");
        assert!(result.is_err());
    }

    #[test]
    fn test_delete_directory_as_file() {
        let tmp = setup_sandbox();
        let result = delete_file(tmp.path(), "workspace");
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("directory"));
    }

    #[test]
    fn test_create_directory() {
        let tmp = setup_sandbox();
        let work_dir = tmp.path();

        create_directory(work_dir, "new_dir/sub_dir").unwrap();
        assert!(work_dir.join("new_dir/sub_dir").exists());
        assert!(work_dir.join("new_dir/sub_dir").is_dir());
    }

    #[test]
    fn test_delete_directory() {
        let tmp = setup_sandbox();
        let work_dir = tmp.path();

        create_directory(work_dir, "dir_to_delete/sub").unwrap();
        write_file(work_dir, "dir_to_delete/sub/file.txt", b"content").unwrap();

        delete_directory(work_dir, "dir_to_delete").unwrap();
        assert!(!work_dir.join("dir_to_delete").exists());
    }

    #[test]
    fn test_delete_sandbox_root_prevented() {
        let tmp = setup_sandbox();
        let result = delete_directory(tmp.path(), ".");
        assert!(result.is_err());
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("sandbox root"));
    }

    #[test]
    fn test_move_file() {
        let tmp = setup_sandbox();
        let work_dir = tmp.path();

        write_file(work_dir, "original.txt", b"content").unwrap();
        move_file(work_dir, "original.txt", "moved.txt").unwrap();

        assert!(!work_dir.join("original.txt").exists());
        let contents = read_file(work_dir, "moved.txt").unwrap();
        assert_eq!(contents, b"content");
    }

    #[test]
    fn test_move_file_to_subdirectory() {
        let tmp = setup_sandbox();
        let work_dir = tmp.path();

        write_file(work_dir, "file.txt", b"content").unwrap();
        move_file(work_dir, "file.txt", "subdir/file.txt").unwrap();

        assert!(!work_dir.join("file.txt").exists());
        assert!(work_dir.join("subdir/file.txt").exists());
    }

    #[test]
    fn test_move_nonexistent_file() {
        let tmp = setup_sandbox();
        let result = move_file(tmp.path(), "nonexistent.txt", "dest.txt");
        assert!(result.is_err());
    }

    #[test]
    fn test_get_file_info() {
        let tmp = setup_sandbox();
        let work_dir = tmp.path();

        write_file(work_dir, "info_test.txt", b"hello").unwrap();
        let info = get_file_info(work_dir, "info_test.txt").unwrap();

        assert!(info.path.contains("info_test.txt"));
        assert_eq!(info.size, 5);
        assert!(!info.is_dir);
    }

    #[test]
    fn test_get_directory_info() {
        let tmp = setup_sandbox();
        let work_dir = tmp.path();

        let info = get_file_info(work_dir, "workspace").unwrap();
        assert!(info.is_dir);
    }

    #[test]
    fn test_list_files() {
        let tmp = setup_sandbox();
        let work_dir = tmp.path();

        write_file(work_dir, "workspace/a.txt", b"a").unwrap();
        write_file(work_dir, "workspace/b.txt", b"bb").unwrap();
        write_file(work_dir, "workspace/c.txt", b"ccc").unwrap();

        let files = list_files(work_dir, "workspace").unwrap();
        assert_eq!(files.len(), 3);
        assert!(files[0].path.contains("a.txt"));
        assert!(files[1].path.contains("b.txt"));
        assert!(files[2].path.contains("c.txt"));
    }

    #[test]
    fn test_list_files_empty_directory() {
        let tmp = setup_sandbox();
        let work_dir = tmp.path();

        create_directory(work_dir, "empty_dir").unwrap();
        let files = list_files(work_dir, "empty_dir").unwrap();
        assert!(files.is_empty());
    }

    #[test]
    fn test_list_files_nonexistent_directory() {
        let tmp = setup_sandbox();
        let result = list_files(tmp.path(), "nonexistent_dir");
        assert!(result.is_err());
    }

    #[test]
    fn test_search_files() {
        let tmp = setup_sandbox();
        let work_dir = tmp.path();

        write_file(work_dir, "workspace/test1.txt", b"a").unwrap();
        write_file(work_dir, "workspace/test2.txt", b"b").unwrap();
        write_file(work_dir, "workspace/data.json", b"{}").unwrap();

        let results = search_files(work_dir, "*.txt", Some("workspace")).unwrap();
        assert_eq!(results.len(), 2);
    }

    #[test]
    fn test_search_files_recursive() {
        let tmp = setup_sandbox();
        let work_dir = tmp.path();

        write_file(work_dir, "workspace/a.txt", b"a").unwrap();
        write_file(work_dir, "workspace/sub/b.txt", b"b").unwrap();

        let results = search_files(work_dir, "**/*.txt", Some("workspace")).unwrap();
        assert!(results.len() >= 1);
    }

    #[test]
    fn test_search_files_no_match() {
        let tmp = setup_sandbox();
        let work_dir = tmp.path();

        write_file(work_dir, "workspace/test.txt", b"a").unwrap();

        let results = search_files(work_dir, "*.json", Some("workspace")).unwrap();
        assert!(results.is_empty());
    }

    #[test]
    fn test_replace_in_file() {
        let tmp = setup_sandbox();
        let work_dir = tmp.path();

        write_file(work_dir, "replace.txt", b"hello world, hello rust").unwrap();
        let count = replace_in_file(work_dir, "replace.txt", "hello", "goodbye").unwrap();
        assert_eq!(count, 2);

        let contents = read_file(work_dir, "replace.txt").unwrap();
        assert_eq!(
            String::from_utf8(contents).unwrap(),
            "goodbye world, goodbye rust"
        );
    }

    #[test]
    fn test_replace_in_file_no_match() {
        let tmp = setup_sandbox();
        let work_dir = tmp.path();

        write_file(work_dir, "no_match.txt", b"hello world").unwrap();
        let count = replace_in_file(work_dir, "no_match.txt", "xyz", "abc").unwrap();
        assert_eq!(count, 0);
    }

    #[test]
    fn test_write_binary_file() {
        let tmp = setup_sandbox();
        let work_dir = tmp.path();

        let binary_data: Vec<u8> = (0..256).map(|i| i as u8).collect();
        write_file(work_dir, "binary.bin", &binary_data).unwrap();
        let contents = read_file(work_dir, "binary.bin").unwrap();
        assert_eq!(contents, binary_data);
    }

    #[test]
    fn test_write_empty_file() {
        let tmp = setup_sandbox();
        let work_dir = tmp.path();

        write_file(work_dir, "empty.txt", b"").unwrap();
        let contents = read_file(work_dir, "empty.txt").unwrap();
        assert!(contents.is_empty());
    }

    #[test]
    fn test_overwrite_file() {
        let tmp = setup_sandbox();
        let work_dir = tmp.path();

        write_file(work_dir, "overwrite.txt", b"original").unwrap();
        write_file(work_dir, "overwrite.txt", b"new content").unwrap();
        let contents = read_file(work_dir, "overwrite.txt").unwrap();
        assert_eq!(contents, b"new content");
    }
}
