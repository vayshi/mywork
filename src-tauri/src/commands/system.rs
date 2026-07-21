// System / CLI / Git / Settings Tauri commands.

use crate::db::AppState;
use crate::fs::{get_allowed_roots, validate_path_any_root};
use serde::Serialize;
use std::path::Path;
use tauri::{AppHandle, Manager, State};

// ═══════ SYSTEM / CLI / GIT ═══════

/// CLI 工具白名单（仅允许检测这些工具，防止前端通过 IPC 启动任意进程）。
/// 添加新工具需在此扩展并同步前端类型。
const ALLOWED_CLI_TOOLS: &[&str] = &[
    // AI CLI
    "claude", "codex", "opencode", "gemini", // 版本控制
    "git",    // Node 生态
    "node", "npm", "npx", "pnpm", // Python 生态
    "python", "python3", "pip", // 搜索/文件工具
    "rg", "fd", "where", "which",
];

/// 校验 CLI 工具名：必须在白名单内，且不含路径分隔符/空格/绝对路径。
/// 防止前端通过 `detect_cli_tool("../../../bin/evil")` 等方式启动任意可执行文件。
fn validate_cli_tool_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("CLI tool name cannot be empty".to_string());
    }
    // 拒绝路径分隔符和空格（防止注入路径）
    if name.contains('/') || name.contains('\\') || name.contains(' ') {
        return Err(format!(
            "CLI tool name contains forbidden characters: '{}'",
            name
        ));
    }
    // 拒绝 Windows 绝对路径（如 C:evil.exe）
    if name.len() >= 2 && name.as_bytes()[1] == b':' {
        return Err(format!("Absolute path not allowed: '{}'", name));
    }
    if !ALLOWED_CLI_TOOLS.contains(&name) {
        return Err(format!(
            "CLI tool '{}' not in whitelist. Allowed: {:?}",
            name, ALLOWED_CLI_TOOLS
        ));
    }
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct CliToolInfo {
    pub name: String,
    pub found: bool,
    pub path: String,
    pub version: Option<String>,
}

/// Detect whether a CLI tool is installed; returns path + version if found.
///
/// 安全约束：`name` 必须在白名单 `ALLOWED_CLI_TOOLS` 内，且不得含路径分隔符或空格。
/// 这防止前端 IPC 调用演变为「任意可执行文件启动」原语。
#[tauri::command]
pub fn detect_cli_tool(name: String) -> Result<CliToolInfo, String> {
    validate_cli_tool_name(&name)?;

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
pub fn git_status(state: State<AppState>, repo_path: String) -> Result<GitStatus, String> {
    // 安全校验：repo_path 必须落在允许的根目录内，防止越权访问任意目录
    let allowed_roots = get_allowed_roots(&state)?;
    let _validated = validate_path_any_root(&repo_path, &allowed_roots)?;
    let dir = Path::new(&repo_path);

    // 禁用仓库钩子路径，防止指向恶意仓库时钩子被执行（RCE 风险）
    let hooks_disable = ["-c", "core.hooksPath=/dev/null"];

    let branch = std::process::Command::new("git")
        .args(hooks_disable)
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(dir)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "unknown".into());
    let changes = std::process::Command::new("git")
        .args(hooks_disable)
        .args(["status", "--porcelain"])
        .current_dir(dir)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).lines().count() as i32)
        .unwrap_or(0);
    let last_commit = std::process::Command::new("git")
        .args(hooks_disable)
        .args(["log", "-1", "--format=%s (%ar)"])
        .current_dir(dir)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "none".into());

    // 真实计算 ahead/behind（与 upstream 比较）
    let (ahead, behind) = if branch != "unknown" && !branch.is_empty() {
        let ab = std::process::Command::new("git")
            .args(hooks_disable)
            .args([
                "rev-list",
                "--left-right",
                "--count",
                &format!("{}...@{{u}}", branch),
            ])
            .current_dir(dir)
            .output()
            .ok()
            .and_then(|o| {
                if !o.status.success() {
                    return None;
                }
                let s = String::from_utf8_lossy(&o.stdout);
                let mut parts = s.split_whitespace();
                let a = parts
                    .next()
                    .and_then(|x| x.parse::<i32>().ok())
                    .unwrap_or(0);
                let b = parts
                    .next()
                    .and_then(|x| x.parse::<i32>().ok())
                    .unwrap_or(0);
                Some((a, b))
            })
            .unwrap_or((0, 0));
        ab
    } else {
        (0, 0)
    };

    Ok(GitStatus {
        branch,
        changes,
        ahead,
        behind,
        last_commit,
    })
}

/// Stage all changes, commit with `message`, then push. Returns stdout on
/// success or a descriptive error on failure.
///
/// 安全约束：
/// - `repo_path` 必须落在 `get_allowed_roots()` 内
/// - 全程通过 `-c core.hooksPath=/dev/null` 禁用仓库钩子，防止指向恶意仓库时
///   pre-commit/pre-push 钩子被执行（任意代码执行风险）
/// - `git add` 退出码必须检查，避免静默失败导致 commit 丢失变更
#[tauri::command]
pub fn git_commit_push(
    state: State<AppState>,
    repo_path: String,
    message: String,
) -> Result<String, String> {
    log::info!("[system] git_commit_push: start repo_path={}", repo_path);
    // 安全校验
    let allowed_roots = get_allowed_roots(&state)?;
    let _validated = validate_path_any_root(&repo_path, &allowed_roots)?;
    let dir = Path::new(&repo_path);
    // 全程禁用钩子，防止恶意仓库的 pre-commit/pre-push 触发 RCE
    let hooks_disable = ["-c", "core.hooksPath=/dev/null"];

    let add = std::process::Command::new("git")
        .args(hooks_disable)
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
    // 检查 git add 退出码（原先只检查 spawn 错误，忽略 add 失败）
    if !add.status.success() {
        let stderr = String::from_utf8_lossy(&add.stderr);
        log::error!(
            "[system] git_commit_push git add non-success: repo_path={} stderr={}",
            repo_path,
            stderr
        );
        return Err(format!("git add: {}", stderr));
    }

    let commit = std::process::Command::new("git")
        .args(hooks_disable)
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
        .args(hooks_disable)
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
    first_available_provider, list_provider_presets, ProviderPreset, RllmProtocol, RllmProvider,
    RllmProviderConfig,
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
/// 优先用传入的 ProviderConfig 构造 rllm Provider 发起真实 HTTP ping；
/// 若 HTTP 配置不完整（api_key/model 为空），回退到检测本地 CLI。
#[tauri::command]
pub async fn test_provider_connection(config: ProviderConfig) -> Result<String, String> {
    // 若配置了 api_key + model，走 rllm ping
    if !config.api_key.is_empty() && !config.model.is_empty() {
        // 通过 provider id 查找 preset 获取 protocol
        let protocol = list_provider_presets()
            .into_iter()
            .find(|p| p.id == config.provider)
            .and_then(|p| RllmProtocol::from_str(&p.protocol));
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
            let rllm_cfg = RllmProviderConfig {
                provider_id: config.provider.clone(),
                protocol,
                api_key: config.api_key.clone(),
                model: config.model.clone(),
                base_url,
            };
            let provider = RllmProvider::new(rllm_cfg, None).map_err(|e| {
                log::error!(
                    "[system] test_provider_connection RllmProvider::new failed: error={}",
                    e
                );
                format!("构造 LLM Provider 失败: {}", e)
            })?;
            return provider
                .ping()
                .await
                .map(|_| format!("✅ {} 连接成功（模型: {}）", config.provider, config.model))
                .map_err(|e| {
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

// ═══════ FEISHU APP CONFIG ═══════

use crate::adapter::feishu::{FeishuClient, FeishuConfig};

/// settings 表中存储飞书应用配置的 key（与 tools.rs、loop_runner.rs 保持一致）。
const FEISHU_CONFIG_KEY: &str = "feishu_app_config";

/// 读取飞书应用配置（供设置页表单回填）。
///
/// 返回完整 FeishuConfig（含 app_secret），与 `get_provider_config` 返回 api_key 的模式一致。
/// 配置缺失时返回默认空配置（全 None），调用方据此判断"未配置"。
#[tauri::command]
pub fn get_feishu_config(state: State<AppState>) -> Result<FeishuConfig, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[system] get_feishu_config db lock failed: error={}", e);
        e.to_string()
    })?;
    let json: String = db
        .query_row(
            "SELECT value FROM settings WHERE key=?1",
            rusqlite::params![FEISHU_CONFIG_KEY],
            |r| r.get(0),
        )
        .unwrap_or_default();
    if json.is_empty() {
        return Ok(FeishuConfig::default());
    }
    serde_json::from_str(&json).map_err(|e| {
        log::error!("[system] get_feishu_config parse failed: error={}", e);
        e.to_string()
    })
}

/// 保存飞书应用配置到 settings 表。
///
/// 日志仅记录 app_id（脱敏 app_secret），不输出敏感字段。
#[tauri::command]
pub fn set_feishu_config(state: State<AppState>, config: FeishuConfig) -> Result<(), String> {
    log::info!(
        "[system] set_feishu_config: app_id={}",
        config.app_id.as_deref().unwrap_or("(empty)")
    );
    let json = serde_json::to_string(&config).map_err(|e| {
        log::error!("[system] set_feishu_config serialize failed: error={}", e);
        format!("序列化失败: {}", e)
    })?;
    let db = state.db.lock().map_err(|e| {
        log::error!("[system] set_feishu_config db lock failed: error={}", e);
        e.to_string()
    })?;
    db.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value=?2",
        rusqlite::params![FEISHU_CONFIG_KEY, json],
    )
    .map_err(|e| {
        log::error!("[system] set_feishu_config execute failed: error={}", e);
        e.to_string()
    })?;
    Ok(())
}

/// 测试飞书连接（验证 app_id/app_secret 有效性）。
///
/// 返回脱敏后的状态字符串（不返回 app_secret）：
/// - 成功：`✅ 飞书连接成功（租户: {tenant_name}）`
/// - 失败：错误信息（如 "invalid app_id or app_secret"、"feishu api error: code=..."）
///
/// 直接调用 FeishuClient::test_connection 静态方法，复用 U3 已实现的连接测试逻辑（DRY）。
#[tauri::command]
pub async fn test_feishu_connection(config: FeishuConfig) -> Result<String, String> {
    log::info!(
        "[system] test_feishu_connection: app_id={}",
        config.app_id.as_deref().unwrap_or("(empty)")
    );
    FeishuClient::test_connection(&config).await.map_err(|e| {
        log::error!("[system] test_feishu_connection failed: error={}", e);
        e
    })
}

// ═══════════════════════════════════════════════════════════
// U5：成本累计查询命令
//
// 数据源：U4 写入的 `tool_calls_log` 表。
// 设计要点：
//   - LLM token 用量去重：同一次 LLM 调用若产生多个 tool_call，
//     `tokens_in/tokens_out` 会被复制到每行；查询时用 `DISTINCT llm_call_id`
//     子查询取唯一组合，避免重复累加。
//   - period 取值：today / week / month / all。
//   - 单价表持久化在 settings 表 `model_pricing_config` key（JSON 字符串）。
//   - `estimated_cost_usd` = tokens_in/1M * in_per_m + tokens_out/1M * out_per_m。
// ═══════════════════════════════════════════════════════════

use std::collections::HashMap;

/// settings 表中存储模型单价表的 key。
const MODEL_PRICING_KEY: &str = "model_pricing_config";

/// 模型单价（每 1M token 的 USD 价格）。
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct ModelPricing {
    /// 输入 token 单价（USD / 1M tokens）
    pub in_per_m: f64,
    /// 输出 token 单价（USD / 1M tokens）
    pub out_per_m: f64,
}

/// 单个模型的成本聚合行。
#[derive(Debug, Clone, Serialize)]
pub struct ModelBreakdown {
    /// 模型名（来自 RllmProviderConfig.model）
    pub model: String,
    /// 输入 token 累计
    pub tokens_in: i64,
    /// 输出 token 累计
    pub tokens_out: i64,
    /// 该模型的 LLM 调用次数（DISTINCT llm_call_id）
    pub call_count: i64,
    /// 估算 USD 成本
    pub cost_usd: f64,
}

/// 成本汇总（前端"成本与调用"面板顶部大数字 + by_model 表格数据源）。
#[derive(Debug, Clone, Serialize)]
pub struct CostSummary {
    /// 总输入 token
    pub tokens_in: i64,
    /// 总输出 token
    pub tokens_out: i64,
    /// 估算总 USD 成本
    pub estimated_cost_usd: f64,
    /// LLM 调用总次数（DISTINCT llm_call_id）
    pub call_count: i64,
    /// 按模型分组的明细
    pub by_model: Vec<ModelBreakdown>,
}

/// 单个工具的调用统计行。
///
/// 注：`tool_calls_log` 表无 `capability` 列，此处 capability 字段返回空字符串，
/// 前端展示为 "-"。Phase 2 可考虑从 builtin_tools 反查 capability 映射。
#[derive(Debug, Clone, Serialize)]
pub struct ToolCallStat {
    /// 工具名（如 search_kb / list_projects / (text_response)）
    pub tool_name: String,
    /// capability 占位（当前实现返回空字符串）
    pub capability: String,
    /// 成功调用次数
    pub success_count: i64,
    /// 失败调用次数
    pub failure_count: i64,
    /// 平均执行耗时（毫秒）
    pub avg_duration_ms: f64,
}

/// 返回硬编码的默认模型单价表（首次访问时写入 settings 表）。
///
/// 价格来源：各厂商官方定价页（2025-Q3 汇总），单位 USD / 1M tokens。
/// 用户可通过 `set_model_pricing_config` 命令覆盖。
fn default_pricing() -> HashMap<String, ModelPricing> {
    let mut m = HashMap::new();
    m.insert(
        "gpt-4o".into(),
        ModelPricing {
            in_per_m: 2.5,
            out_per_m: 10.0,
        },
    );
    m.insert(
        "gpt-4o-mini".into(),
        ModelPricing {
            in_per_m: 0.15,
            out_per_m: 0.6,
        },
    );
    m.insert(
        "claude-3-5-sonnet".into(),
        ModelPricing {
            in_per_m: 3.0,
            out_per_m: 15.0,
        },
    );
    m.insert(
        "claude-3-5-haiku".into(),
        ModelPricing {
            in_per_m: 0.8,
            out_per_m: 4.0,
        },
    );
    m.insert(
        "gemini-2.0-flash".into(),
        ModelPricing {
            in_per_m: 0.1,
            out_per_m: 0.4,
        },
    );
    m
}

/// 将 period 字符串转换为 SQL WHERE 子句片段（返回带占位符的 SQL 片段，不含参数绑定）。
///
/// - "today" → 当天（按 localtime 日期匹配）
/// - "week"  → 最近 7 天
/// - "month" → 最近 30 天
/// - "all"   → 无过滤（返回空字符串）
/// - 其他值  → 视为 "all"（保守降级，避免未知 period 导致查询失败）
fn period_to_sql_filter(period: &str) -> &'static str {
    match period {
        "today" => "substr(created_at, 1, 10) = date('now', 'localtime')",
        "week" => "created_at >= datetime('now', '-7 days', 'localtime')",
        "month" => "created_at >= datetime('now', '-30 days', 'localtime')",
        _ => "",
    }
}

/// 计算给定模型 + token 用量的估算 USD 成本。
///
/// 单价表中无该模型时返回 0.0（保守降级，不报错）。
fn compute_cost_usd(
    model: &str,
    tokens_in: i64,
    tokens_out: i64,
    pricing: &HashMap<String, ModelPricing>,
) -> f64 {
    let p = match pricing.get(model) {
        Some(p) => p,
        None => return 0.0,
    };
    let in_cost = tokens_in as f64 / 1_000_000.0 * p.in_per_m;
    let out_cost = tokens_out as f64 / 1_000_000.0 * p.out_per_m;
    in_cost + out_cost
}

/// 查询累计成本汇总的纯 SQL 逻辑（不依赖 AppState，便于单元测试）。
///
/// SQL 策略：
///   1. 子查询 `DISTINCT llm_call_id, tokens_in, tokens_out, model` 去重 LLM 用量
///   2. 外层按 model GROUP BY 聚合
///   3. 单价表为空时 cost_usd 全部为 0（前端展示"暂无单价"提示）
fn query_cost_summary(
    conn: &rusqlite::Connection,
    period: &str,
    pricing: &HashMap<String, ModelPricing>,
) -> Result<CostSummary, String> {
    let filter = period_to_sql_filter(period);
    let where_clause = if filter.is_empty() {
        "WHERE llm_call_id != ''".to_string()
    } else {
        format!("WHERE llm_call_id != '' AND ({})", filter)
    };

    // 按模型分组聚合（子查询去重 llm_call_id）
    let sql = format!(
        "SELECT model, SUM(tokens_in) AS ti, SUM(tokens_out) AS to_, COUNT(*) AS cnt \
         FROM (SELECT DISTINCT llm_call_id, tokens_in, tokens_out, model \
               FROM tool_calls_log {}) \
         GROUP BY model \
         ORDER BY ti DESC",
        where_clause
    );

    let mut stmt = conn.prepare(&sql).map_err(|e| {
        log::error!("[system] query_cost_summary prepare failed: error={}", e);
        e.to_string()
    })?;
    let rows = stmt
        .query_map([], |r| {
            let model: String = r.get(0)?;
            let tokens_in: i64 = r.get(1)?;
            let tokens_out: i64 = r.get(2)?;
            let call_count: i64 = r.get(3)?;
            let cost_usd = compute_cost_usd(&model, tokens_in, tokens_out, pricing);
            Ok(ModelBreakdown {
                model,
                tokens_in,
                tokens_out,
                call_count,
                cost_usd,
            })
        })
        .map_err(|e| {
            log::error!("[system] query_cost_summary query_map failed: error={}", e);
            e.to_string()
        })?;

    let mut by_model: Vec<ModelBreakdown> = Vec::new();
    let mut total_in: i64 = 0;
    let mut total_out: i64 = 0;
    let mut total_count: i64 = 0;
    let mut total_cost: f64 = 0.0;
    for row in rows.flatten() {
        total_in += row.tokens_in;
        total_out += row.tokens_out;
        total_count += row.call_count;
        total_cost += row.cost_usd;
        by_model.push(row);
    }

    Ok(CostSummary {
        tokens_in: total_in,
        tokens_out: total_out,
        estimated_cost_usd: total_cost,
        call_count: total_count,
        by_model,
    })
}

/// 查询累计成本汇总（按 period 过滤，按模型分组）。
#[tauri::command]
pub fn get_cost_summary(state: State<AppState>, period: String) -> Result<CostSummary, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[system] get_cost_summary db lock failed: error={}", e);
        e.to_string()
    })?;
    let pricing = read_or_init_pricing(&db)?;
    query_cost_summary(&db, &period, &pricing)
}

/// 查询工具调用统计的纯 SQL 逻辑（不依赖 AppState，便于单元测试）。
///
/// 不去重 llm_call_id（每行就是一次工具调用，含失败）。
fn query_tool_call_stats(
    conn: &rusqlite::Connection,
    period: &str,
) -> Result<Vec<ToolCallStat>, String> {
    let filter = period_to_sql_filter(period);
    let where_clause = if filter.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", filter)
    };

    let sql = format!(
        "SELECT tool_name, SUM(success) AS sc, COUNT(*) - SUM(success) AS fc, \
                AVG(duration_ms) AS avg_dur \
         FROM tool_calls_log {} \
         GROUP BY tool_name \
         ORDER BY sc DESC",
        where_clause
    );

    let mut stmt = conn.prepare(&sql).map_err(|e| {
        log::error!("[system] query_tool_call_stats prepare failed: error={}", e);
        e.to_string()
    })?;
    let rows = stmt
        .query_map([], |r| {
            Ok(ToolCallStat {
                tool_name: r.get(0)?,
                // tool_calls_log 无 capability 列，返回空字符串
                capability: String::new(),
                success_count: r.get(1)?,
                failure_count: r.get(2)?,
                avg_duration_ms: r.get(3)?,
            })
        })
        .map_err(|e| {
            log::error!(
                "[system] query_tool_call_stats query_map failed: error={}",
                e
            );
            e.to_string()
        })?;

    let mut stats: Vec<ToolCallStat> = Vec::new();
    for row in rows.flatten() {
        stats.push(row);
    }
    Ok(stats)
}

/// 查询工具调用统计（按 period 过滤，按 tool_name 分组）。
#[tauri::command]
pub fn get_tool_call_stats(
    state: State<AppState>,
    period: String,
) -> Result<Vec<ToolCallStat>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[system] get_tool_call_stats db lock failed: error={}", e);
        e.to_string()
    })?;
    query_tool_call_stats(&db, &period)
}

/// 读取模型单价表（内部实现）。
///
/// settings 表无记录时返回默认单价表并写入（首次访问自动初始化）。
/// 写入失败不阻断读取，返回内存中的默认值（保守降级）。
fn read_or_init_pricing(
    conn: &rusqlite::Connection,
) -> Result<HashMap<String, ModelPricing>, String> {
    let json: String = conn
        .query_row(
            "SELECT value FROM settings WHERE key=?1",
            rusqlite::params![MODEL_PRICING_KEY],
            |r| r.get(0),
        )
        .unwrap_or_default();
    if json.is_empty() {
        // 首次访问：返回默认值并写入 settings 表
        let default_map = default_pricing();
        let default_json = serde_json::to_string(&default_map).map_err(|e| {
            log::error!(
                "[system] read_or_init_pricing serialize default failed: error={}",
                e
            );
            e.to_string()
        })?;
        if let Err(e) = conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) \
             ON CONFLICT(key) DO UPDATE SET value=?2",
            rusqlite::params![MODEL_PRICING_KEY, default_json],
        ) {
            log::warn!(
                "[system] read_or_init_pricing persist default failed: error={}",
                e
            );
        }
        return Ok(default_map);
    }
    serde_json::from_str(&json).map_err(|e| {
        log::error!("[system] read_or_init_pricing parse failed: error={}", e);
        e.to_string()
    })
}

/// 保存模型单价表到 settings 表（纯逻辑，不依赖 AppState）。
fn write_pricing_to_db(
    conn: &rusqlite::Connection,
    pricing: &HashMap<String, ModelPricing>,
) -> Result<(), String> {
    let json = serde_json::to_string(pricing).map_err(|e| {
        log::error!("[system] write_pricing_to_db serialize failed: error={}", e);
        e.to_string()
    })?;
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) \
         ON CONFLICT(key) DO UPDATE SET value=?2",
        rusqlite::params![MODEL_PRICING_KEY, json],
    )
    .map_err(|e| {
        log::error!("[system] write_pricing_to_db execute failed: error={}", e);
        e.to_string()
    })?;
    Ok(())
}

/// 读取模型单价表（Tauri 命令，供前端"编辑单价表"Modal 回填）。
#[tauri::command]
pub fn get_model_pricing_config(
    state: State<AppState>,
) -> Result<HashMap<String, ModelPricing>, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[system] get_model_pricing_config db lock failed: error={}",
            e
        );
        e.to_string()
    })?;
    read_or_init_pricing(&db)
}

/// 保存模型单价表到 settings 表（前端"编辑单价表"Modal 保存按钮调用）。
#[tauri::command]
pub fn set_model_pricing_config(
    state: State<AppState>,
    config: HashMap<String, ModelPricing>,
) -> Result<(), String> {
    log::info!(
        "[system] set_model_pricing_config: model_count={}",
        config.len()
    );
    let db = state.db.lock().map_err(|e| {
        log::error!(
            "[system] set_model_pricing_config db lock failed: error={}",
            e
        );
        e.to_string()
    })?;
    write_pricing_to_db(&db, &config)
}

// ═══════════════════════════════════════════════════════════
// U5 单元测试
// ═══════════════════════════════════════════════════════════

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    /// 构造内存 SQLite 并建好 tool_calls_log + settings 表（复用 db.rs 的 schema）。
    fn setup_test_db_with_log() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute(
            "CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL DEFAULT '')",
            [],
        )
        .unwrap();
        conn.execute(
            "CREATE TABLE IF NOT EXISTS tool_calls_log (\
                id TEXT PRIMARY KEY, llm_call_id TEXT DEFAULT '', iteration INTEGER NOT NULL DEFAULT 0,\
                tool_name TEXT NOT NULL, arguments TEXT DEFAULT '', result TEXT DEFAULT '',\
                success INTEGER NOT NULL DEFAULT 0, duration_ms INTEGER NOT NULL DEFAULT 0,\
                tokens_in INTEGER NOT NULL DEFAULT 0, tokens_out INTEGER NOT NULL DEFAULT 0,\
                model TEXT DEFAULT '', estimated INTEGER NOT NULL DEFAULT 0,\
                created_at TEXT DEFAULT (datetime('now','localtime')))",
            [],
        )
        .unwrap();
        conn
    }

    /// 测试 fixture：一条 `tool_calls_log` 记录的全部字段。
    struct ToolCallLogFixture {
        id: &'static str,
        llm_call_id: &'static str,
        tool_name: &'static str,
        success: i64,
        duration_ms: i64,
        tokens_in: i64,
        tokens_out: i64,
        model: &'static str,
    }

    /// 插入一条 tool_calls_log 记录（简化测试 fixture）。
    fn insert_log(conn: &Connection, r: &ToolCallLogFixture) {
        conn.execute(
            "INSERT INTO tool_calls_log (id, llm_call_id, iteration, tool_name, success, duration_ms, \
             tokens_in, tokens_out, model, estimated) \
             VALUES (?1, ?2, 1, ?3, ?4, ?5, ?6, ?7, ?8, 1)",
            rusqlite::params![r.id, r.llm_call_id, r.tool_name, r.success, r.duration_ms, r.tokens_in, r.tokens_out, r.model],
        )
        .unwrap();
    }

    /// Happy path：default_pricing 应包含 5 个主流模型且单价为正数。
    #[test]
    fn test_default_pricing_has_mainstream_models() {
        let p = default_pricing();
        assert!(p.contains_key("gpt-4o"));
        assert!(p.contains_key("gpt-4o-mini"));
        assert!(p.contains_key("claude-3-5-sonnet"));
        assert!(p.contains_key("claude-3-5-haiku"));
        assert!(p.contains_key("gemini-2.0-flash"));
        for v in p.values() {
            assert!(v.in_per_m > 0.0);
            assert!(v.out_per_m > 0.0);
        }
    }

    /// Happy path：compute_cost_usd 公式正确（in/1M*in_per_m + out/1M*out_per_m）。
    #[test]
    fn test_compute_cost_usd_formula() {
        let mut pricing = HashMap::new();
        pricing.insert(
            "test-model".into(),
            ModelPricing {
                in_per_m: 2.0,
                out_per_m: 8.0,
            },
        );
        // 500k in + 250k out → 0.5*2 + 0.25*8 = 1.0 + 2.0 = 3.0
        let cost = compute_cost_usd("test-model", 500_000, 250_000, &pricing);
        assert!((cost - 3.0).abs() < 1e-9, "expected 3.0, got {}", cost);
    }

    /// Edge case：单价表中无该模型时返回 0.0，不报错。
    #[test]
    fn test_compute_cost_usd_unknown_model_returns_zero() {
        let pricing: HashMap<String, ModelPricing> = HashMap::new();
        let cost = compute_cost_usd("unknown-model", 999_999, 999_999, &pricing);
        assert_eq!(cost, 0.0);
    }

    /// Happy path：period_to_sql_filter 对 4 种合法取值返回对应 SQL 片段。
    #[test]
    fn test_period_to_sql_filter_known_values() {
        assert!(period_to_sql_filter("today").contains("date('now', 'localtime')"));
        assert!(period_to_sql_filter("week").contains("-7 days"));
        assert!(period_to_sql_filter("month").contains("-30 days"));
        assert_eq!(period_to_sql_filter("all"), "");
    }

    /// Edge case：未知 period 降级为 "all"（返回空字符串）。
    #[test]
    fn test_period_to_sql_filter_unknown_fallback_to_all() {
        assert_eq!(period_to_sql_filter("unknown"), "");
        assert_eq!(period_to_sql_filter(""), "");
    }

    /// Happy path：query_cost_summary 聚合多模型 LLM 成本，by_model 按模型分组。
    ///
    /// 模拟 2 次 LLM 调用（不同 llm_call_id），分别用 gpt-4o 和 claude-3-5-sonnet，
    /// 每次 2 个 tool_call 行（共享 usage）。验证：
    ///   - 总 tokens_in = 100 + 200 = 300（去重后）
    ///   - 总 tokens_out = 20 + 40 = 60（去重后）
    ///   - call_count = 2（DISTINCT llm_call_id）
    ///   - by_model.len() == 2
    #[test]
    fn test_query_cost_summary_aggregates_by_model() {
        let conn = setup_test_db_with_log();
        // 第 1 次 LLM 调用（gpt-4o，100/20 tokens）→ 2 个 tool_call 行
        insert_log(
            &conn,
            &ToolCallLogFixture {
                id: "r1",
                llm_call_id: "llm-1",
                tool_name: "search_kb",
                success: 1,
                duration_ms: 15,
                tokens_in: 100,
                tokens_out: 20,
                model: "gpt-4o",
            },
        );
        insert_log(
            &conn,
            &ToolCallLogFixture {
                id: "r2",
                llm_call_id: "llm-1",
                tool_name: "list_projects",
                success: 1,
                duration_ms: 8,
                tokens_in: 100,
                tokens_out: 20,
                model: "gpt-4o",
            },
        );
        // 第 2 次 LLM 调用（claude-3-5-sonnet，200/40 tokens）→ 2 个 tool_call 行
        insert_log(
            &conn,
            &ToolCallLogFixture {
                id: "r3",
                llm_call_id: "llm-2",
                tool_name: "read_kb_note",
                success: 1,
                duration_ms: 30,
                tokens_in: 200,
                tokens_out: 40,
                model: "claude-3-5-sonnet",
            },
        );
        insert_log(
            &conn,
            &ToolCallLogFixture {
                id: "r4",
                llm_call_id: "llm-2",
                tool_name: "create_kb_note",
                success: 0,
                duration_ms: 50,
                tokens_in: 200,
                tokens_out: 40,
                model: "claude-3-5-sonnet",
            },
        );

        let pricing = default_pricing();
        let summary = query_cost_summary(&conn, "all", &pricing).unwrap();

        assert_eq!(summary.tokens_in, 300, "总 tokens_in 应为 100+200=300");
        assert_eq!(summary.tokens_out, 60, "总 tokens_out 应为 20+40=60");
        assert_eq!(summary.call_count, 2, "LLM 调用次数应为 2");
        assert_eq!(summary.by_model.len(), 2, "应有 2 个模型分组");

        // by_model 按 tokens_in DESC 排序，claude(200) 应在前
        assert_eq!(summary.by_model[0].model, "claude-3-5-sonnet");
        assert_eq!(summary.by_model[0].tokens_in, 200);
        assert_eq!(summary.by_model[0].call_count, 1);
        assert!(summary.by_model[0].cost_usd > 0.0);

        assert_eq!(summary.by_model[1].model, "gpt-4o");
        assert_eq!(summary.by_model[1].tokens_in, 100);
        assert_eq!(summary.by_model[1].call_count, 1);
        assert!(summary.by_model[1].cost_usd > 0.0);

        // 估算总成本 = gpt-4o(100/1M*2.5 + 20/1M*10) + claude(200/1M*3 + 40/1M*15)
        //            = 0.00025+0.0002 + 0.0006+0.0006 = 0.00165
        assert!(
            (summary.estimated_cost_usd - 0.00165).abs() < 1e-9,
            "expected 0.00165, got {}",
            summary.estimated_cost_usd
        );
    }

    /// Edge case：空表 query_cost_summary 返回全 0。
    #[test]
    fn test_query_cost_summary_empty_table_returns_zeros() {
        let conn = setup_test_db_with_log();
        let pricing = default_pricing();
        let summary = query_cost_summary(&conn, "all", &pricing).unwrap();
        assert_eq!(summary.tokens_in, 0);
        assert_eq!(summary.tokens_out, 0);
        assert_eq!(summary.call_count, 0);
        assert_eq!(summary.by_model.len(), 0);
        assert_eq!(summary.estimated_cost_usd, 0.0);
    }

    /// Happy path：query_tool_call_stats 按工具名分组，统计成功/失败次数与平均耗时。
    #[test]
    fn test_query_tool_call_stats_groups_by_tool_name() {
        let conn = setup_test_db_with_log();
        // search_kb: 2 成功 + 1 失败，耗时 15/25/40
        insert_log(
            &conn,
            &ToolCallLogFixture {
                id: "r1",
                llm_call_id: "llm-1",
                tool_name: "search_kb",
                success: 1,
                duration_ms: 15,
                tokens_in: 100,
                tokens_out: 20,
                model: "gpt-4o",
            },
        );
        insert_log(
            &conn,
            &ToolCallLogFixture {
                id: "r2",
                llm_call_id: "llm-1",
                tool_name: "search_kb",
                success: 1,
                duration_ms: 25,
                tokens_in: 100,
                tokens_out: 20,
                model: "gpt-4o",
            },
        );
        insert_log(
            &conn,
            &ToolCallLogFixture {
                id: "r3",
                llm_call_id: "llm-2",
                tool_name: "search_kb",
                success: 0,
                duration_ms: 40,
                tokens_in: 100,
                tokens_out: 20,
                model: "gpt-4o",
            },
        );
        // list_projects: 1 成功，耗时 8
        insert_log(
            &conn,
            &ToolCallLogFixture {
                id: "r4",
                llm_call_id: "llm-2",
                tool_name: "list_projects",
                success: 1,
                duration_ms: 8,
                tokens_in: 100,
                tokens_out: 20,
                model: "gpt-4o",
            },
        );

        let stats = query_tool_call_stats(&conn, "all").unwrap();

        assert_eq!(stats.len(), 2, "应有 2 个工具分组");
        // 按 success_count DESC 排序，search_kb(2) 在前
        assert_eq!(stats[0].tool_name, "search_kb");
        assert_eq!(stats[0].success_count, 2);
        assert_eq!(stats[0].failure_count, 1);
        assert!(
            (stats[0].avg_duration_ms - 26.6667).abs() < 0.01,
            "avg = (15+25+40)/3"
        );
        assert_eq!(stats[0].capability, "", "capability 占位应为空字符串");

        assert_eq!(stats[1].tool_name, "list_projects");
        assert_eq!(stats[1].success_count, 1);
        assert_eq!(stats[1].failure_count, 0);
        assert_eq!(stats[1].avg_duration_ms, 8.0);
    }

    /// Happy path：read_or_init_pricing 首次访问时返回默认单价表并写入 settings。
    #[test]
    fn test_read_or_init_pricing_first_call_persists_default() {
        let conn = setup_test_db_with_log();
        let pricing = read_or_init_pricing(&conn).unwrap();
        assert!(pricing.contains_key("gpt-4o"));

        // 验证已写入 settings 表
        let json: String = conn
            .query_row(
                "SELECT value FROM settings WHERE key=?1",
                rusqlite::params![MODEL_PRICING_KEY],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!json.is_empty(), "默认单价表应已持久化");
    }

    /// Happy path：write_pricing_to_db 写入后 read_or_init_pricing 立即读取新值。
    #[test]
    fn test_write_then_read_pricing() {
        let conn = setup_test_db_with_log();

        let mut custom = HashMap::new();
        custom.insert(
            "custom-model".into(),
            ModelPricing {
                in_per_m: 1.5,
                out_per_m: 5.5,
            },
        );
        write_pricing_to_db(&conn, &custom).unwrap();

        let read_back = read_or_init_pricing(&conn).unwrap();
        assert_eq!(read_back.len(), 1);
        let p = read_back.get("custom-model").unwrap();
        assert!((p.in_per_m - 1.5).abs() < 1e-9);
        assert!((p.out_per_m - 5.5).abs() < 1e-9);
    }

    /// Happy path：write_pricing_to_db 后 query_cost_summary 按新单价估算。
    #[test]
    fn test_cost_summary_uses_custom_pricing() {
        let conn = setup_test_db_with_log();
        insert_log(
            &conn,
            &ToolCallLogFixture {
                id: "r1",
                llm_call_id: "llm-1",
                tool_name: "search_kb",
                success: 1,
                duration_ms: 15,
                tokens_in: 1_000_000,
                tokens_out: 0,
                model: "custom-model",
            },
        );

        let mut custom = HashMap::new();
        custom.insert(
            "custom-model".into(),
            ModelPricing {
                in_per_m: 2.0,
                out_per_m: 8.0,
            },
        );
        write_pricing_to_db(&conn, &custom).unwrap();

        let pricing = read_or_init_pricing(&conn).unwrap();
        let summary = query_cost_summary(&conn, "all", &pricing).unwrap();
        // 1M in * 2.0/M = 2.0 USD
        assert!(
            (summary.estimated_cost_usd - 2.0).abs() < 1e-9,
            "expected 2.0, got {}",
            summary.estimated_cost_usd
        );
    }
}
