// System / CLI / Git / Settings Tauri commands.

use crate::db::AppState;
use serde::Serialize;
use tauri::State;

// ═══════ SYSTEM / CLI / GIT ═══════

#[derive(Debug, Serialize)]
pub struct CliToolInfo {
    pub name: String,
    pub found: bool,
    pub path: String,
    pub version: Option<String>,
}

/// Detect whether a CLI tool is installed; returns path + version if found.
#[tauri::command]
pub fn detect_cli_tool(name: String) -> Result<CliToolInfo, String> {
    let which_cmd = if cfg!(windows) { "where" } else { "which" };
    let path_output = std::process::Command::new(which_cmd)
        .arg(&name)
        .output()
        .ok();
    let found = path_output.as_ref().is_some_and(|o| o.status.success());
    let path_str = path_output
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let version = if found {
        std::process::Command::new(&name)
            .arg("--version")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
    } else {
        None
    };
    Ok(CliToolInfo {
        name,
        found,
        path: path_str,
        version,
    })
}

#[derive(Debug, Serialize)]
pub struct GitStatus {
    pub branch: String,
    pub changes: i32,
    pub ahead: i32,
    pub behind: i32,
    pub last_commit: String,
}

#[tauri::command]
pub fn git_status(repo_path: String) -> Result<GitStatus, String> {
    let dir = std::path::Path::new(&repo_path);
    let branch = std::process::Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(dir)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "unknown".into());
    let changes = std::process::Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(dir)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().count() as i32)
        .unwrap_or(0);
    let last_commit = std::process::Command::new("git")
        .args(["log", "-1", "--format=%s (%ar)"])
        .current_dir(dir)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "none".into());
    Ok(GitStatus {
        branch,
        changes,
        ahead: 0,
        behind: 0,
        last_commit,
    })
}

/// Stage all changes, commit with `message`, then push. Returns stdout on
/// success or a descriptive error on failure.
#[tauri::command]
pub fn git_commit_push(repo_path: String, message: String) -> Result<String, String> {
    let dir = std::path::Path::new(&repo_path);
    std::process::Command::new("git")
        .args(["add", "."])
        .current_dir(dir)
        .output()
        .map_err(|e| format!("git add failed: {}", e))?;
    let commit = std::process::Command::new("git")
        .args(["commit", "-m", &message])
        .current_dir(dir)
        .output()
        .map_err(|e| format!("git commit failed: {}", e))?;
    if !commit.status.success() {
        let stderr = String::from_utf8_lossy(&commit.stderr);
        if stderr.contains("nothing to commit") {
            return Ok("nothing to commit".into());
        }
        return Err(format!("git commit: {}", stderr));
    }
    let push = std::process::Command::new("git")
        .args(["push"])
        .current_dir(dir)
        .output()
        .map_err(|e| format!("git push failed: {}", e))?;
    if push.status.success() {
        Ok(String::from_utf8_lossy(&push.stdout).to_string())
    } else {
        Err(String::from_utf8_lossy(&push.stderr).to_string())
    }
}

// ═══════ SETTINGS ═══════

#[tauri::command]
pub fn get_setting(state: State<AppState>, key: String) -> Result<String, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.query_row(
        "SELECT value FROM settings WHERE key=?1",
        rusqlite::params![key],
        |row| row.get(0),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_setting(state: State<AppState>, key: String, value: String) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value=?2",
        rusqlite::params![key, value],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

// ═══════ APP CONTEXT ═══════

#[derive(Debug, Serialize)]
pub struct AppContext {
    pub active_module: String,
    pub active_file: Option<String>,
    pub active_project: Option<String>,
    pub git_branch: Option<String>,
    pub platform: String,
}

/// Snapshot the current workspace context (active module/project + git branch
/// + platform) for the AI agent.
#[tauri::command]
pub fn get_context(state: State<AppState>) -> Result<AppContext, String> {
    let (mut active_module, mut active_project) = ("projects".to_string(), None);
    if let Ok(db) = state.db.lock() {
        if let Ok(v) = db.query_row(
            "SELECT value FROM settings WHERE key='active_module'",
            [],
            |r| r.get::<_, String>(0),
        ) {
            active_module = v;
        }
        if let Ok(v) = db.query_row(
            "SELECT value FROM settings WHERE key='active_project'",
            [],
            |r| r.get::<_, String>(0),
        ) {
            active_project = Some(v);
        }
    }
    let git_branch = std::process::Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty());
    Ok(AppContext {
        active_module,
        active_file: None,
        active_project,
        git_branch,
        platform: std::env::consts::OS.to_string(),
    })
}
