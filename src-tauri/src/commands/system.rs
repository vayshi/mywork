// System / CLI / Git / Settings Tauri commands.

use crate::db::AppState;
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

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
    log::info!("[system] git_commit_push: start repo_path={}", repo_path);
    let dir = std::path::Path::new(&repo_path);
    std::process::Command::new("git")
        .args(["add", "."])
        .current_dir(dir)
        .output()
        .map_err(|e| {
            log::error!(
                "[system] git_commit_push git add failed: repo_path={} error={}",
                repo_path,
                e
            );
            format!("git add failed: {}", e)
        })?;
    let commit = std::process::Command::new("git")
        .args(["commit", "-m", &message])
        .current_dir(dir)
        .output()
        .map_err(|e| {
            log::error!(
                "[system] git_commit_push git commit failed: repo_path={} error={}",
                repo_path,
                e
            );
            format!("git commit failed: {}", e)
        })?;
    if !commit.status.success() {
        let stderr = String::from_utf8_lossy(&commit.stderr);
        if stderr.contains("nothing to commit") {
            return Ok("nothing to commit".into());
        }
        log::error!(
            "[system] git_commit_push git commit non-success: repo_path={} stderr={}",
            repo_path,
            stderr
        );
        return Err(format!("git commit: {}", stderr));
    }
    let push = std::process::Command::new("git")
        .args(["push"])
        .current_dir(dir)
        .output()
        .map_err(|e| {
            log::error!(
                "[system] git_commit_push git push failed: repo_path={} error={}",
                repo_path,
                e
            );
            format!("git push failed: {}", e)
        })?;
    if push.status.success() {
        Ok(String::from_utf8_lossy(&push.stdout).to_string())
    } else {
        let stderr = String::from_utf8_lossy(&push.stderr).to_string();
        log::error!(
            "[system] git_commit_push git push non-success: repo_path={} stderr={}",
            repo_path,
            stderr
        );
        Err(stderr)
    }
}

// ═══════ SETTINGS ═══════

#[tauri::command]
pub fn get_setting(state: State<AppState>, key: String) -> Result<String, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[system] get_setting db lock failed: key={} error={}",
            key,
            e
        );
        e.to_string()
    })?;
    db.query_row(
        "SELECT value FROM settings WHERE key=?1",
        rusqlite::params![key],
        |row| row.get(0),
    )
    .map_err(|e| {
        log::error!("[system] get_setting query failed: key={} error={}", key, e);
        e.to_string()
    })
}

#[tauri::command]
pub fn set_setting(state: State<AppState>, key: String, value: String) -> Result<(), String> {
    log::info!("[system] set_setting: key={}", key);
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[system] set_setting db lock failed: key={} error={}",
            key,
            e
        );
        e.to_string()
    })?;
    db.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value=?2",
        rusqlite::params![key, value],
    )
    .map_err(|e| {
        log::error!(
            "[system] set_setting execute failed: key={} error={}",
            key,
            e
        );
        e.to_string()
    })?;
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
    } else {
        log::warn!("[system] get_context db lock failed");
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

// ═══════ AI PROVIDER CONFIG ═══════

use crate::adapter::{
    first_available_provider, list_provider_presets, HttpProtocol, HttpProvider,
    HttpProviderConfig, ProviderPreset,
};
use serde::Deserialize;

/// settings 表中存储 provider 配置的 key。
const PROVIDER_CONFIG_KEY: &str = "ai_provider_config";

/// Provider 配置（用户在设置页填写并保存到 settings 表）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderConfig {
    /// 供应商 ID（对应 ProviderPreset.id，如 "anthropic"、"openai"）
    pub provider: String,
    /// API Key
    #[serde(default)]
    pub api_key: String,
    /// 模型名（留空用供应商默认）
    #[serde(default)]
    pub model: String,
    /// Base URL（留空用供应商官方端点）
    #[serde(default)]
    pub base_url: String,
}

/// 列出所有预置供应商（供设置页下拉框使用）。
#[tauri::command]
pub fn list_ai_providers() -> Vec<ProviderPreset> {
    list_provider_presets()
}

/// 读取当前保存的 provider 配置。
#[tauri::command]
pub fn get_provider_config(state: State<AppState>) -> Result<ProviderConfig, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[system] get_provider_config db lock failed: error={}", e);
        e.to_string()
    })?;
    let json: String = db
        .query_row(
            "SELECT value FROM settings WHERE key=?1",
            rusqlite::params![PROVIDER_CONFIG_KEY],
            |r| r.get(0),
        )
        .unwrap_or_else(|e| {
            log::warn!("[system] get_provider_config query failed: error={}", e);
            String::new()
        });
    if json.is_empty() {
        return Ok(ProviderConfig {
            provider: String::new(),
            api_key: String::new(),
            model: String::new(),
            base_url: String::new(),
        });
    }
    serde_json::from_str(&json).map_err(|e| {
        log::error!("[system] get_provider_config parse failed: error={}", e);
        e.to_string()
    })
}

/// 保存 provider 配置到 settings 表。
#[tauri::command]
pub fn set_provider_config(state: State<AppState>, config: ProviderConfig) -> Result<(), String> {
    log::info!("[system] set_provider_config: provider={}", config.provider);
    let json = serde_json::to_string(&config).map_err(|e| {
        log::error!("[system] set_provider_config serialize failed: error={}", e);
        format!("序列化失败: {}", e)
    })?;
    let db = state.db.lock().map_err(|e| {
        log::error!("[system] set_provider_config db lock failed: error={}", e);
        e.to_string()
    })?;
    db.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value=?2",
        rusqlite::params![PROVIDER_CONFIG_KEY, json],
    )
    .map_err(|e| {
        log::error!("[system] set_provider_config execute failed: error={}", e);
        e.to_string()
    })?;
    Ok(())
}

/// 测试 provider 连通性。
///
/// 优先用传入的 ProviderConfig 构造 HttpProvider 发起真实 HTTP ping；
/// 若 HTTP 配置不完整（api_key/model 为空），回退到检测本地 CLI。
#[tauri::command]
pub async fn test_provider_connection(config: ProviderConfig) -> Result<String, String> {
    // 若配置了 api_key + model，走 HTTP ping
    if !config.api_key.is_empty() && !config.model.is_empty() {
        // 通过 provider id 查找 preset 获取 protocol
        let protocol = list_provider_presets()
            .into_iter()
            .find(|p| p.id == config.provider)
            .and_then(|p| HttpProtocol::from_str(&p.protocol));
        if let Some(protocol) = protocol {
            let base_url = if config.base_url.is_empty() {
                list_provider_presets()
                    .into_iter()
                    .find(|p| p.id == config.provider)
                    .map(|p| p.base_url)
                    .unwrap_or_default()
            } else {
                config.base_url.clone()
            };
            let http_cfg = HttpProviderConfig {
                provider_id: config.provider.clone(),
                protocol,
                api_key: config.api_key.clone(),
                model: config.model.clone(),
                base_url,
            };
            let http = HttpProvider::new(http_cfg).map_err(|e| {
                log::error!(
                    "[system] test_provider_connection HttpProvider::new failed: error={}",
                    e
                );
                format!("构造 HTTP Provider 失败: {}", e)
            })?;
            return http.ping().await.map_err(|e| {
                log::error!(
                    "[system] test_provider_connection ping failed: provider={} error={}",
                    config.provider,
                    e
                );
                format!("❌ {} 连接失败: {}", config.provider, e)
            });
        }
        return Err(format!(
            "未知 provider: {}（无法确定协议）",
            config.provider
        ));
    }
    // 回退到 CLI 检测
    log::info!("[system] test_provider_connection fallback to CLI");
    if let Some(p) = first_available_provider() {
        Ok(format!(
            "✅ 本地 CLI 可用：{}（{}）",
            p.display_name(),
            p.name()
        ))
    } else {
        log::error!("[system] test_provider_connection no ai provider found");
        Err("未检测到可用的本地 AI CLI（claude/codex/opencode/gemini）。请安装其一并确保在 PATH 中。".into())
    }
}

// ═══════ LOG FILE ACCESS ═══════

/// 返回当前应用日志文件的绝对路径。
///
/// 供前端"导出日志给 AI 排障"使用：前端读取该路径下的文件内容，
/// 打包发送给 AI 即可让 AI 快速理解报错上下文。
/// 失败时回退到 `<temp_dir>/personal-os-logs/app.log`（早期日志目录）。
#[tauri::command]
pub fn get_log_file_path(app: AppHandle) -> Result<String, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("解析 app_data_dir 失败: {}", e))?;
    let log_path = dir.join("logs").join("app.log");
    log::info!("[system] get_log_file_path -> {}", log_path.display());
    Ok(log_path.to_string_lossy().to_string())
}
