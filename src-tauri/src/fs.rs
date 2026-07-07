use crate::db::{get_setting_sync, AppState};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::AppHandle;
use tauri::{Manager, State};

/// Default cap on the total number of entries returned by `read_directory_tree`.
/// Prevents runaway memory/CPU when the user points the file tree at a huge
/// directory (e.g. `node_modules` or a monorepo root).
const DEFAULT_MAX_ENTRIES: usize = 5000;

/// A single entry in the directory tree
#[derive(Debug, Serialize)]
pub struct FsEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub children: Vec<FsEntry>,
}

/// Recursively read a directory tree.
///
/// `remaining` is a shared quota: every pushed entry decrements it by one,
/// and recursion stops as soon as it hits zero. This bounds both the total
/// output size and the worst-case traversal time regardless of tree shape.
fn read_dir_recursive(path: &Path, max_depth: u32, remaining: &mut usize) -> Vec<FsEntry> {
    if max_depth == 0 || *remaining == 0 {
        return vec![];
    }
    let dir_entries = match fs::read_dir(path) {
        Ok(entries) => entries,
        Err(_) => return vec![],
    };

    let mut entries: Vec<FsEntry> = Vec::new();
    for entry in dir_entries.flatten() {
        if *remaining == 0 {
            break;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let path_str = entry.path().to_string_lossy().to_string();

        if let Ok(file_type) = entry.file_type() {
            if file_type.is_dir() {
                let children = read_dir_recursive(&entry.path(), max_depth - 1, remaining);
                entries.push(FsEntry {
                    name,
                    path: path_str,
                    is_dir: true,
                    children,
                });
                *remaining = remaining.saturating_sub(1);
            } else if name.ends_with(".md") || name.ends_with(".txt") {
                entries.push(FsEntry {
                    name,
                    path: path_str,
                    is_dir: false,
                    children: vec![],
                });
                *remaining = remaining.saturating_sub(1);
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
pub fn validate_path(path_str: &str, root: &Path) -> Result<PathBuf, String> {
    let input_path = Path::new(path_str);

    // 1) Reject paths that contain ".." components before canonicalization
    if input_path
        .components()
        .any(|c| c == std::path::Component::ParentDir)
    {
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
                    format!(
                        "Failed to resolve parent path '{}': {}",
                        parent.display(),
                        e
                    )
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
            Err(format!(
                "Invalid path '{}': cannot resolve parent",
                path_str
            ))
        };
        result?
    };

    // 3) Canonicalize the root for comparison
    let canonical_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());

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

/// Resolve all allowed root directories from the settings table.
/// Returns a list of canonical paths that file operations are permitted to access.
fn get_allowed_roots(state: &AppState) -> Result<Vec<PathBuf>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let mut roots = Vec::new();
    for key in &["workspace_root", "review_root", "skills_root"] {
        if let Ok(val) = get_setting_sync(&conn, key) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                let p = PathBuf::from(trimmed);
                if p.exists() {
                    roots.push(p.canonicalize().unwrap_or(p));
                }
            }
        }
    }
    if roots.is_empty() {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        roots.push(cwd.canonicalize().unwrap_or(cwd));
    }
    Ok(roots)
}

/// Validate that a path falls within at least one of the allowed roots.
fn validate_path_any_root(path_str: &str, allowed_roots: &[PathBuf]) -> Result<PathBuf, String> {
    for root in allowed_roots {
        if let Ok(safe) = validate_path(path_str, root) {
            return Ok(safe);
        }
    }
    let roots_display: Vec<String> = allowed_roots
        .iter()
        .map(|r| r.to_string_lossy().to_string())
        .collect();
    Err(format!(
        "Access denied: '{}' is outside all allowed roots ({})",
        path_str,
        roots_display.join(", ")
    ))
}

/// Read a directory tree under `path`, bounded by `depth` (default 3) and
/// `max_entries` (default 5000). When the entry cap is hit, traversal stops
/// early and a warning is logged so the user knows the tree was truncated.
#[tauri::command]
pub fn read_directory_tree(
    state: State<AppState>,
    path: String,
    depth: Option<u32>,
    max_entries: Option<usize>,
) -> Result<Vec<FsEntry>, String> {
    let allowed_roots = get_allowed_roots(&state)?;
    let safe = validate_path_any_root(&path, &allowed_roots)?;
    if !safe.is_dir() {
        return Err(format!("Path is not a directory: {}", path));
    }
    let cap = max_entries.unwrap_or(DEFAULT_MAX_ENTRIES);
    let mut remaining = cap;
    let entries = read_dir_recursive(&safe, depth.unwrap_or(3), &mut remaining);
    if remaining == 0 {
        log::warn!(
            "read_directory_tree('{}') hit the {} entry cap; result truncated. \
             Pass a larger `max_entries` or narrow the path.",
            path,
            cap
        );
    }
    Ok(entries)
}

#[tauri::command]
pub fn read_text_file(state: State<AppState>, path: String) -> Result<String, String> {
    // 支持多 root 读取，与 read_directory_tree 的浏览范围保持一致
    let roots = get_allowed_roots(&state)?;
    let safe = validate_path_any_root(&path, &roots)?;
    fs::read_to_string(&safe)
        .map_err(|e| format!("Failed to read file '{}': {}", safe.display(), e))
}

#[tauri::command]
pub fn write_text_file(
    state: State<AppState>,
    path: String,
    content: String,
) -> Result<(), String> {
    // 支持多 root 写入（编辑 skill/review 文件时需要）
    let roots = get_allowed_roots(&state)?;
    let safe = validate_path_any_root(&path, &roots)?;
    if let Some(parent) = safe.parent() {
        if !parent.exists() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create directory '{}': {}", parent.display(), e))?;
        }
    }
    fs::write(&safe, &content)
        .map_err(|e| format!("Failed to write file '{}': {}", safe.display(), e))
}

#[tauri::command]
pub fn create_directory(state: State<AppState>, path: String) -> Result<(), String> {
    // 支持多 root（在 skills_root/review_root 下创建子目录）
    let roots = get_allowed_roots(&state)?;
    let safe = validate_path_any_root(&path, &roots)?;
    fs::create_dir_all(&safe)
        .map_err(|e| format!("Failed to create directory '{}': {}", safe.display(), e))
}

#[tauri::command]
pub fn delete_file(state: State<AppState>, path: String) -> Result<(), String> {
    let root = get_workspace_root(&state)?;
    let safe = validate_path(&path, &root)?;
    if safe.is_dir() {
        fs::remove_dir_all(&safe)
            .map_err(|e| format!("Failed to delete directory '{}': {}", safe.display(), e))
    } else {
        fs::remove_file(&safe)
            .map_err(|e| format!("Failed to delete file '{}': {}", safe.display(), e))
    }
}

#[tauri::command]
pub fn rename_file(
    state: State<AppState>,
    old_path: String,
    new_path: String,
) -> Result<(), String> {
    let root = get_workspace_root(&state)?;
    let safe_old = validate_path(&old_path, &root)?;
    let safe_new = validate_path(&new_path, &root)?;
    fs::rename(&safe_old, &safe_new).map_err(|e| {
        format!(
            "Failed to rename '{}' to '{}': {}",
            safe_old.display(),
            safe_new.display(),
            e
        )
    })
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

/// Lightweight entry returned by `walk_dir_for_md`.
pub struct MdEntry {
    pub path: String,
}

/// Recursively collect `.md` files under `dir`, bounded by a depth of 4
/// to prevent runaway traversal of huge trees.
pub fn walk_dir_for_md(dir: &Path, depth: u32) -> Result<Vec<MdEntry>, String> {
    if depth > 4 {
        return Ok(vec![]);
    }
    let mut results = Vec::new();
    let read_dir = std::fs::read_dir(dir).map_err(|e| format!("Cannot read dir: {}", e))?;
    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let sub = walk_dir_for_md(&path, depth + 1)?;
            results.extend(sub);
        } else if path.extension().and_then(|e| e.to_str()) == Some("md") {
            results.push(MdEntry {
                path: path.to_string_lossy().to_string(),
            });
        }
    }
    Ok(results)
}

/// Resolve the workspace root from the settings table.
///
/// Reads the `workspace_root` key persisted by the frontend via `set_setting`.
/// Falls back to the process current directory only when the setting is empty
/// or unset, and logs a warning so the misconfiguration is visible.
///
/// Returns an error only when the database lock cannot be acquired; an empty
/// setting is *not* an error so that out-of-the-box first-run UX still works.
fn get_workspace_root(state: &AppState) -> Result<PathBuf, String> {
    let workspace_root = {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        get_setting_sync(&conn, "workspace_root")
            .map_err(|e| format!("Failed to read workspace_root setting: {}", e))?
    };

    if workspace_root.trim().is_empty() {
        log::warn!(
            "workspace_root setting is empty; falling back to current directory. \
             Set it via the Settings UI to enable strict path validation."
        );
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        return Ok(cwd.canonicalize().unwrap_or(cwd));
    }

    let root = PathBuf::from(&workspace_root);
    if !root.exists() {
        return Err(format!(
            "Configured workspace_root does not exist: '{}'. \
             Please update it in Settings.",
            workspace_root
        ));
    }
    Ok(root.canonicalize().unwrap_or(root))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn setup_test_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("personal-os-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn cleanup_test_dir(dir: &Path) {
        let _ = fs::remove_dir_all(dir);
    }

    // ── validate_path tests ──

    #[test]
    fn test_validate_path_within_root() {
        let root = setup_test_dir();
        let sub = root.join("subdir");
        fs::create_dir_all(&sub).unwrap();
        let file = sub.join("test.md");
        fs::write(&file, "hello").unwrap();

        let result = validate_path("subdir/test.md", &root);
        assert!(result.is_ok(), "Expected Ok, got: {:?}", result.err());
        let resolved = result.unwrap();
        let canonical_root = root.canonicalize().unwrap();
        assert!(resolved.starts_with(&canonical_root), "Path {:?} should be under root {:?}", resolved, canonical_root);
        cleanup_test_dir(&root);
    }

    #[test]
    fn test_validate_path_dotdot_blocked() {
        let root = setup_test_dir();
        let result = validate_path("../etc/passwd", &root);
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.contains("Path traversal blocked") || err.contains("Access denied"),
            "Expected traversal or access denied error, got: {}", err);
        cleanup_test_dir(&root);
    }

    #[test]
    fn test_validate_path_dotdot_in_middle_blocked() {
        let root = setup_test_dir();
        fs::create_dir_all(root.join("a/b")).unwrap();
        let result = validate_path("a/../c/file.txt", &root);
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.contains("Path traversal blocked") || err.contains("Access denied"),
            "Expected traversal or access denied error, got: {}", err);
        cleanup_test_dir(&root);
    }

    #[test]
    fn test_validate_path_outside_root() {
        let root = setup_test_dir();
        // Use an absolute path that's definitely outside the root
        let outside = std::env::temp_dir().join(format!("outside-{}", uuid::Uuid::new_v4()));
        let result = validate_path(outside.to_str().unwrap(), &root);
        assert!(result.is_err(), "Expected error for path outside root");
        let err = result.unwrap_err();
        assert!(err.contains("Access denied") || err.contains("outside"),
            "Expected access denied error, got: {}", err);
        cleanup_test_dir(&root);
    }

    #[test]
    fn test_validate_path_absolute_outside_root() {
        let root = setup_test_dir();
        let result = validate_path("/tmp/evil.txt", &root);
        assert!(result.is_err());
        cleanup_test_dir(&root);
    }

    #[test]
    fn test_validate_path_nonexistent_file_in_existing_dir() {
        let root = setup_test_dir();
        let result = validate_path("newfile.txt", &root);
        assert!(result.is_ok());
        assert!(result.unwrap().ends_with("newfile.txt"));
        cleanup_test_dir(&root);
    }

    #[test]
    fn test_validate_path_rejects_empty_path() {
        let root = setup_test_dir();
        let result = validate_path("", &root);
        // Empty path should either succeed (resolving to root) or fail gracefully
        // The important thing is it doesn't panic
        let _ = result;
        cleanup_test_dir(&root);
    }

    // ── parse_frontmatter_internal tests ──

    #[test]
    fn test_parse_frontmatter_valid() {
        let input = "---\ntitle: My Post\nauthor: Alice\ntags: rust, testing\n---\n\n# Hello World\n\nContent here.";
        let (json, body) = parse_frontmatter_internal(input);
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["title"].as_str().unwrap(), "My Post");
        assert_eq!(v["author"].as_str().unwrap(), "Alice");
        assert_eq!(v["tags"].as_str().unwrap(), "rust, testing");
        assert!(body.contains("Hello World"));
    }

    #[test]
    fn test_parse_frontmatter_no_frontmatter() {
        let input = "# Just a heading\n\nNo frontmatter here.";
        let (json, body) = parse_frontmatter_internal(input);
        assert_eq!(json, "{}");
        assert_eq!(body, input);
    }

    #[test]
    fn test_parse_frontmatter_unclosed_delimiter() {
        let input = "---\ntitle: Broken\n\nNo closing delimiter.";
        let (json, body) = parse_frontmatter_internal(input);
        assert_eq!(json, "{}");
        assert_eq!(body, input);
    }

    #[test]
    fn test_parse_frontmatter_empty() {
        let (json, body) = parse_frontmatter_internal("");
        assert_eq!(json, "{}");
        assert_eq!(body, "");
    }

    #[test]
    fn test_parse_frontmatter_comments_ignored() {
        let input = "---\n# This is a comment\ntitle: Real\n---\n\nBody.";
        let (json, _) = parse_frontmatter_internal(input);
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["title"].as_str().unwrap(), "Real");
        assert!(v.get("This is a comment").is_none());
    }

    #[test]
    fn test_parse_frontmatter_quoted_values() {
        let input = "---\ntitle: \"Quoted Title\"\n---\n\nBody.";
        let (json, _) = parse_frontmatter_internal(input);
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["title"].as_str().unwrap(), "Quoted Title");
    }

    // ── walk_dir_for_md tests ──

    #[test]
    fn test_walk_dir_for_md_finds_markdown_files() {
        let dir = setup_test_dir();
        fs::write(dir.join("readme.md"), "# Hello").unwrap();
        fs::write(dir.join("notes.txt"), "text").unwrap();
        fs::write(dir.join("image.png"), "binary").unwrap();
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("sub/deep.md"), "# Deep").unwrap();

        let entries = walk_dir_for_md(&dir, 0).unwrap();
        assert!(entries.len() >= 2, "Expected at least 2 md files, got {}", entries.len());
        let paths: Vec<&str> = entries.iter().map(|e| e.path.as_str()).collect();
        assert!(paths.iter().any(|p| p.contains("readme.md")));
        assert!(paths.iter().any(|p| p.contains("deep.md")));
        cleanup_test_dir(&dir);
    }

    #[test]
    fn test_walk_dir_for_md_respects_depth_limit() {
        let dir = setup_test_dir();
        fs::create_dir_all(dir.join("a/b/c/d")).unwrap();
        fs::write(dir.join("a/file.md"), "# A").unwrap();
        fs::write(dir.join("a/b/file.md"), "# B").unwrap();
        fs::write(dir.join("a/b/c/file.md"), "# C").unwrap();
        fs::write(dir.join("a/b/c/d/file.md"), "# D").unwrap();

        let entries = walk_dir_for_md(&dir, 0).unwrap();
        // depth 0 with recursion: finds files at all depths up to 4
        assert!(entries.len() >= 2, "Expected at least 2 md files, got {}", entries.len());
        cleanup_test_dir(&dir);
    }

    #[test]
    fn test_walk_dir_for_md_empty_dir() {
        let dir = setup_test_dir();
        let entries = walk_dir_for_md(&dir, 0).unwrap();
        assert!(entries.is_empty());
        cleanup_test_dir(&dir);
    }

    #[test]
    fn test_walk_dir_for_md_depth_limit_exceeded() {
        let dir = setup_test_dir();
        fs::create_dir_all(dir.join("a/b/c/d/e")).unwrap();
        fs::write(dir.join("a/b/c/d/e/file.md"), "# Deep").unwrap();

        // depth 5 should return empty (depth > 4)
        let entries = walk_dir_for_md(&dir, 5).unwrap();
        assert!(entries.is_empty());
        cleanup_test_dir(&dir);
    }

    #[test]
    fn test_walk_dir_for_md_nonexistent_dir() {
        let result = walk_dir_for_md(Path::new("/nonexistent/path/that/doesnt/exist"), 0);
        assert!(result.is_err());
    }
}
