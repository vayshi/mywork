use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::AppHandle;
use tauri::Manager;

/// A single entry in the directory tree
#[derive(Debug, Serialize)]
pub struct FsEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub children: Vec<FsEntry>,
}

/// Recursively read a directory tree
fn read_dir_recursive(path: &Path, max_depth: u32) -> Vec<FsEntry> {
    if max_depth == 0 {
        return vec![];
    }
    let dir_entries = match fs::read_dir(path) {
        Ok(entries) => entries,
        Err(_) => return vec![],
    };

    let mut entries: Vec<FsEntry> = Vec::new();
    for entry in dir_entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let path_str = entry.path().to_string_lossy().to_string();

        if let Ok(file_type) = entry.file_type() {
            if file_type.is_dir() {
                let children = read_dir_recursive(&entry.path(), max_depth - 1);
                entries.push(FsEntry {
                    name,
                    path: path_str,
                    is_dir: true,
                    children,
                });
            } else if name.ends_with(".md") || name.ends_with(".txt") {
                entries.push(FsEntry {
                    name,
                    path: path_str,
                    is_dir: false,
                    children: vec![],
                });
            }
        }
    }

    // Sort: directories first, then files, alphabetically
    entries.sort_by(|a, b| {
        if a.is_dir != b.is_dir {
            b.is_dir.cmp(&a.is_dir)
        } else {
            a.name.cmp(&b.name)
        }
    });

    entries
}

// ── Tauri Commands ──────────────────────────────────────

/// Canonicalize a path and verify it is within an allowed root directory.
/// Returns the canonicalized absolute path on success, or an error string
/// if the path is outside the root or contains dangerous patterns.
fn validate_path(path_str: &str, root: &Path) -> Result<PathBuf, String> {
    let input_path = Path::new(path_str);

    // 1) Reject paths that contain ".." components before canonicalization
    if input_path.components().any(|c| c == std::path::Component::ParentDir) {
        return Err(format!(
            "Path traversal blocked: '..' not allowed in '{}'",
            path_str
        ));
    }

    // 2) Canonicalize the path (resolves symlinks, relative segments)
    let canonical: PathBuf = {
        let result: Result<PathBuf, String> = if input_path.exists() {
            input_path
                .canonicalize()
                .map_err(|e| format!("Failed to resolve path '{}': {}", path_str, e))
        } else if let Some(parent) = input_path.parent() {
            if parent.exists() {
                let mut canonical_parent = parent.canonicalize().map_err(|e| {
                    format!("Failed to resolve parent path '{}': {}", parent.display(), e)
                })?;
                if let Some(name) = input_path.file_name() {
                    canonical_parent.push(name);
                    Ok(canonical_parent)
                } else {
                    Err(format!("Invalid path '{}': no file name", path_str))
                }
            } else {
                let canon_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
                let joined = canon_root.join(input_path);
                Ok(joined)
            }
        } else {
            Err(format!("Invalid path '{}': cannot resolve parent", path_str))
        };
        result?
    };

    // 3) Canonicalize the root for comparison
    let canonical_root = root
        .canonicalize()
        .unwrap_or_else(|_| root.to_path_buf());

    // 4) Ensure the resulting path starts with the allowed root
    if !canonical.starts_with(&canonical_root) {
        return Err(format!(
            "Access denied: '{}' resolves outside workspace '{}'",
            canonical.display(),
            canonical_root.display()
        ));
    }

    Ok(canonical)
}

#[tauri::command]
pub fn read_directory_tree(path: String, depth: Option<u32>) -> Result<Vec<FsEntry>, String> {
    let root = Path::new(&path);
    if !root.exists() {
        return Err(format!("Path does not exist: {}", path));
    }
    if !root.is_dir() {
        return Err(format!("Path is not a directory: {}", path));
    }
    Ok(read_dir_recursive(root, depth.unwrap_or(3)))
}

#[tauri::command]
pub fn read_text_file(path: String) -> Result<String, String> {
    let root = get_workspace_root_or_default();
    let safe = validate_path(&path, &root)?;
    fs::read_to_string(&safe).map_err(|e| format!("Failed to read file '{}': {}", safe.display(), e))
}

#[tauri::command]
pub fn write_text_file(path: String, content: String) -> Result<(), String> {
    let root = get_workspace_root_or_default();
    let safe = validate_path(&path, &root)?;
    if let Some(parent) = safe.parent() {
        if !parent.exists() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create directory '{}': {}", parent.display(), e))?;
        }
    }
    fs::write(&safe, &content).map_err(|e| format!("Failed to write file '{}': {}", safe.display(), e))
}

#[tauri::command]
pub fn create_directory(path: String) -> Result<(), String> {
    let root = get_workspace_root_or_default();
    let safe = validate_path(&path, &root)?;
    fs::create_dir_all(&safe).map_err(|e| format!("Failed to create directory '{}': {}", safe.display(), e))
}

#[tauri::command]
pub fn delete_file(path: String) -> Result<(), String> {
    let root = get_workspace_root_or_default();
    let safe = validate_path(&path, &root)?;
    if safe.is_dir() {
        fs::remove_dir_all(&safe).map_err(|e| format!("Failed to delete directory '{}': {}", safe.display(), e))
    } else {
        fs::remove_file(&safe).map_err(|e| format!("Failed to delete file '{}': {}", safe.display(), e))
    }
}

#[tauri::command]
pub fn rename_file(old_path: String, new_path: String) -> Result<(), String> {
    let root = get_workspace_root_or_default();
    let safe_old = validate_path(&old_path, &root)?;
    let safe_new = validate_path(&new_path, &root)?;
    fs::rename(&safe_old, &safe_new)
        .map_err(|e| format!("Failed to rename '{}' to '{}': {}", safe_old.display(), safe_new.display(), e))
}

/// Parse YAML frontmatter from a markdown file content.
/// Internal function (no Tauri wrapper) for reuse by other modules.
/// Returns (frontmatter_json, body).
pub fn parse_frontmatter_internal(content: &str) -> (String, String) {
    let content_trimmed = content.trim_start();
    if !content_trimmed.starts_with("---") {
        return ("{}".into(), content.to_string());
    }

    let after_first = content_trimmed
        .strip_prefix("---")
        .unwrap_or(content_trimmed);
    let end_idx = after_first.find("---").unwrap_or(0);

    if end_idx == 0 {
        return ("{}".into(), content.to_string());
    }

    let frontmatter_raw = &after_first[..end_idx];
    let body = after_first[end_idx + 3..].trim_start().to_string();

    let mut map = serde_json::Map::new();
    for line in frontmatter_raw.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(pos) = line.find(':') {
            let key = line[..pos].trim().to_string();
            let value = line[pos + 1..].trim().trim_matches('"').to_string();
            map.insert(key, serde_json::Value::String(value));
        }
    }

    let json = serde_json::Value::Object(map).to_string();
    (json, body)
}

#[tauri::command]
pub fn parse_frontmatter(content: String) -> Result<(String, String), String> {
    Ok(parse_frontmatter_internal(&content))
}

/// Get the app's data directory for storing user data
#[tauri::command]
pub fn get_app_data_dir(app: AppHandle) -> Result<String, String> {
    let path = app.path().app_data_dir().map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().to_string())
}

/// Fallback workspace root — uses current directory.
/// In production the frontend should set workspace_root via the settings API.
fn get_workspace_root_or_default() -> PathBuf {
    // Try current directory first; this covers the common use case where
    // the app is launched from the workspace root.
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    // Canonicalize so path comparisons work
    cwd.canonicalize().unwrap_or(cwd)
}
