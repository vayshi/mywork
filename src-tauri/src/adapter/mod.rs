use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

// U4 命令层将引用 feishu 模块；当前 U3 仅注册基础设施，临时抑制 dead_code 警告。
#[allow(dead_code)]
pub mod feishu;

// T2：统一 LLM 适配层（rllm 1.1）。替换自研 adapter/http.rs（HttpProvider），
// 通过 rllm 抹平 Anthropic / OpenAI 兼容 / Google / Ollama 四大后端协议差异。
pub mod rllm_provider;

// U4 命令层将通过 `adapter::FeishuConfig` 等路径访问，预先 re-export 以稳定公共 API。
// `ApprovalInstance` 当前仅 feishu 模块内部使用，不外泄。
#[allow(unused_imports)]
pub use feishu::{FeishuClient, FeishuConfig};
pub use rllm_provider::{RllmProvider, RllmProviderConfig, RllmProtocol};

/// Unified trait for AI CLI providers.
pub trait AiProvider: Send + Sync {
    /// Short identifier (e.g. "claude", "codex")
    fn name(&self) -> &str;
    /// Human-readable display name
    fn display_name(&self) -> &str;
    /// Execute a prompt via the CLI, streaming stdout lines to the callback.
    fn execute(&self, message: &str, on_line: &dyn Fn(String)) -> Result<(), String>;
    /// Check if the CLI binary is installed and accessible
    fn is_available(&self) -> bool;
}

/// AI CLI 子进程的最长允许运行时间（5 分钟）。
const AI_CLI_TIMEOUT: Duration = Duration::from_secs(300);

/// Windows 可执行文件扩展名优先级：.exe > .cmd > .bat
/// 过滤 Unix shell 脚本（.sh）以避免在 Windows 上错误执行。
#[cfg(windows)]
const WINDOWS_EXTS: &[&str] = &[".exe", ".cmd", ".bat"];

/// 解析 CLI 可执行文件路径。
///
/// 优先级：
/// 1. 环境变量 `{NAME}_BIN`（如 `CLAUDE_BIN`）— 用户指定的绝对路径
/// 2. 手动遍历 PATH 环境变量 + PATHEXT 扩展名（Windows）
///    Windows 扩展名优先级：.exe(3) > .cmd(2) > .bat(1)，过滤 Unix shell 脚本
/// 3. 非 Windows：直接返回 name（依赖系统 PATH 解析）
///
/// 此函数避免依赖外部 `where`/`which` 命令，因为这些命令在某些 Windows 环境
/// （如打包后的 Tauri 应用）中可能不可用或行为异常。
fn resolve_cli_path(name: &str) -> Option<PathBuf> {
    // 1. 环境变量 {NAME}_BIN
    let env_key = format!("{}_BIN", name.to_uppercase());
    if let Ok(v) = std::env::var(&env_key) {
        let p = PathBuf::from(&v);
        if p.is_file() {
            log::debug!(
                "[adapter] resolve_cli_path: name={} source=env_{} path={}",
                name,
                env_key,
                p.display()
            );
            return Some(p);
        }
    }

    // 2. 遍历 PATH
    let path_env = match std::env::var("PATH") {
        Ok(s) => s,
        Err(_) => return None,
    };

    #[cfg(windows)]
    {
        // Windows：对每个 PATH 目录，按优先级尝试 .exe/.cmd/.bat
        for dir in std::env::split_paths(&path_env) {
            for ext in WINDOWS_EXTS {
                let candidate = dir.join(format!("{}{}", name, ext));
                if candidate.is_file() {
                    log::debug!(
                        "[adapter] resolve_cli_path: name={} source=path ext={} path={}",
                        name,
                        ext,
                        candidate.display()
                    );
                    return Some(candidate);
                }
            }
        }
        None
    }

    #[cfg(not(windows))]
    {
        // Unix：PATH 中查找同名可执行文件
        for dir in std::env::split_paths(&path_env) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                log::debug!(
                    "[adapter] resolve_cli_path: name={} source=path path={}",
                    name,
                    candidate.display()
                );
                return Some(candidate);
            }
        }
        None
    }
}

/// 检查 CLI 是否可用（通过 resolve_cli_path 是否解析到文件）。
fn cli_exists(name: &str) -> bool {
    resolve_cli_path(name).is_some()
}

/// 构建配置好的 Command（未 spawn）。
///
/// 在 Windows 上，对于 .cmd/.bat 文件，需要通过 `cmd /C` 调用以正确执行批处理脚本。
/// 对于 .exe 文件，直接构造 Command。
fn build_command(resolved: &Path, args: &[&str]) -> Command {
    #[cfg(windows)]
    {
        if let Some(ext) = resolved.extension().and_then(|s| s.to_str()) {
            let ext_low = ext.to_lowercase();
            if ext_low == "cmd" || ext_low == "bat" {
                // 批处理脚本必须通过 cmd /C 启动
                let mut cmd = Command::new("cmd");
                cmd.arg("/C").arg(resolved).args(args);
                return cmd;
            }
        }
    }
    // 默认：直接构造（.exe 或 Unix 可执行文件）
    let mut cmd = Command::new(resolved);
    cmd.args(args);
    cmd
}

/// Build a child process for the given CLI command and arguments.
/// Returns (child, stdout_reader).
///
/// 在独立线程中并发消费 stderr，避免管道缓冲写满后子进程阻塞导致死锁。
/// 同时对子进程施加 5 分钟超时，防止 AI CLI 挂起耗尽 tokio 阻塞线程池。
///
/// 超时实现：看门狗线程 sleep 后 kill child。kill 后 stdout 管道关闭，
/// reader.lines() 阻塞迭代器返回 None 退出循环，从而解决「子进程无 stdout
/// 输出且不退出」时循环内超时检查无法触发的问题。
fn spawn_and_stream(cmd: &str, args: &[&str], on_line: &dyn Fn(String)) -> Result<(), String> {
    let start = std::time::Instant::now();
    // 解析可执行文件路径（环境变量 > PATH 遍历）
    let resolved = resolve_cli_path(cmd).ok_or_else(|| {
        let err = format!("Failed to start {}: program not found", cmd);
        log::error!(
            "[adapter] AI CLI resolve failed: cmd={} duration_ms={} error=not_found",
            cmd,
            start.elapsed().as_millis()
        );
        err
    })?;

    log::info!(
        "[adapter] AI CLI start: cmd={} resolved={} args_count={}",
        cmd,
        resolved.display(),
        args.len()
    );

    let mut child = build_command(&resolved, args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            let err = format!("Failed to start {}: {}", cmd, e);
            log::error!(
                "[adapter] AI CLI failed: cmd={} resolved={} duration_ms={} error={}",
                cmd,
                resolved.display(),
                start.elapsed().as_millis(),
                err
            );
            err
        })?;

    // take stdout/stderr（在包入 Arc<Mutex> 前，避免后续 lock 竞争）
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();

    // stderr 独立线程消费，防止管道死锁
    let stderr_handle = std::thread::spawn(move || {
        let mut buf = String::new();
        if let Some(stderr) = stderr {
            use std::io::Read;
            let _ = std::io::BufReader::new(stderr).read_to_string(&mut buf);
        }
        buf
    });

    // child 包入 Arc<Mutex> 供看门狗线程跨线程 kill
    let child = Arc::new(Mutex::new(child));
    let timed_out = Arc::new(AtomicBool::new(false));

    // 看门狗线程：sleep 超时后检查子进程是否仍在运行，是则 kill
    let watchdog_child = child.clone();
    let watchdog_timed_out = timed_out.clone();
    let watchdog = std::thread::spawn(move || {
        std::thread::sleep(AI_CLI_TIMEOUT);
        let mut guard = match watchdog_child.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        match guard.try_wait() {
            Ok(Some(_)) => {} // 子进程已退出，无需 kill
            Ok(None) => {
                let _ = guard.kill();
                watchdog_timed_out.store(true, Ordering::SeqCst);
            }
            Err(_) => {}
        }
    });

    // stdout 循环：看门狗 kill 后 stdout 管道关闭，lines() 返回 None 退出
    if let Some(stdout) = stdout {
        let reader = std::io::BufReader::new(stdout);
        for line in reader.lines() {
            match line {
                Ok(l) => on_line(l),
                Err(_) => break,
            }
        }
    }

    // 等待子进程退出（kill 后会很快退出；正常完成时立即返回）
    let status = {
        let mut guard = child.lock().map_err(|e| e.to_string())?;
        guard.wait().map_err(|e| e.to_string())?
    };
    let stderr_output = stderr_handle.join().unwrap_or_default();

    // 看门狗线程可能仍在 sleep（未超时场景），detach 它
    // 它会在 sleep 结束后 try_wait 发现已退出，直接返回
    drop(watchdog);

    if timed_out.load(Ordering::SeqCst) {
        log::error!(
            "[adapter] AI CLI timeout: cmd={} duration_ms={}",
            cmd,
            start.elapsed().as_millis()
        );
        return Err(format!(
            "{} timed out after {}s",
            cmd,
            AI_CLI_TIMEOUT.as_secs()
        ));
    }

    if !status.success() {
        let exit_code = status.code().unwrap_or(-1);
        let err = format!(
            "{} exited with code {}: {}",
            cmd,
            exit_code,
            stderr_output.trim()
        );
        log::error!(
            "[adapter] AI CLI failed: cmd={} duration_ms={} exit={} error={}",
            cmd,
            start.elapsed().as_millis(),
            exit_code,
            stderr_output.trim()
        );
        return Err(err);
    }

    log::info!(
        "[adapter] AI CLI done: cmd={} duration_ms={} exit=0",
        cmd,
        start.elapsed().as_millis()
    );
    Ok(())
}

// ═══════════════════════════════════════════════════════════
// Claude Code
// ═══════════════════════════════════════════════════════════

pub struct ClaudeProvider;

impl AiProvider for ClaudeProvider {
    fn name(&self) -> &str {
        "claude"
    }
    fn display_name(&self) -> &str {
        "Claude Code"
    }

    fn execute(&self, message: &str, on_line: &dyn Fn(String)) -> Result<(), String> {
        // 使用 `--` 分隔符，防止 message 以 `-` 开头时被目标 CLI 解析为 flag
        spawn_and_stream("claude", &["-p", "--", message], on_line)
    }

    fn is_available(&self) -> bool {
        cli_exists("claude")
    }
}

// ═══════════════════════════════════════════════════════════
// Codex CLI
// ═══════════════════════════════════════════════════════════

pub struct CodexProvider;

impl AiProvider for CodexProvider {
    fn name(&self) -> &str {
        "codex"
    }
    fn display_name(&self) -> &str {
        "Codex CLI"
    }

    fn execute(&self, message: &str, on_line: &dyn Fn(String)) -> Result<(), String> {
        // `--` 分隔符防止 message 被解析为 flag
        spawn_and_stream("codex", &["exec", "--", message], on_line)
    }

    fn is_available(&self) -> bool {
        cli_exists("codex")
    }
}

// ═══════════════════════════════════════════════════════════
// OpenCode
// ═══════════════════════════════════════════════════════════

pub struct OpenCodeProvider;

impl AiProvider for OpenCodeProvider {
    fn name(&self) -> &str {
        "opencode"
    }
    fn display_name(&self) -> &str {
        "OpenCode"
    }

    fn execute(&self, message: &str, on_line: &dyn Fn(String)) -> Result<(), String> {
        // `--` 分隔符防止 message 被解析为 flag
        spawn_and_stream("opencode", &["--input", "--", message], on_line)
    }

    fn is_available(&self) -> bool {
        cli_exists("opencode")
    }
}

// ═══════════════════════════════════════════════════════════
// Gemini CLI
// ═══════════════════════════════════════════════════════════

pub struct GeminiProvider;

impl AiProvider for GeminiProvider {
    fn name(&self) -> &str {
        "gemini"
    }
    fn display_name(&self) -> &str {
        "Gemini CLI"
    }

    fn execute(&self, message: &str, on_line: &dyn Fn(String)) -> Result<(), String> {
        // `--` 分隔符防止 message 被解析为 flag
        spawn_and_stream("gemini", &["--input", "--", message], on_line)
    }

    fn is_available(&self) -> bool {
        cli_exists("gemini")
    }
}

/// 实例化所有已知的 AI 提供者（优先级顺序）。
pub fn build_providers() -> Vec<Box<dyn AiProvider>> {
    vec![
        Box::new(ClaudeProvider),
        Box::new(CodexProvider),
        Box::new(OpenCodeProvider),
        Box::new(GeminiProvider),
    ]
}

/// 返回第一个可用的 AI 提供者，无可用时返回 None。
pub fn first_available_provider() -> Option<Box<dyn AiProvider>> {
    build_providers().into_iter().find(|p| p.is_available())
}

/// 执行 AI Provider 调用并捕获流式输出，统一错误处理。
///
/// 收敛 bookmarks / plan / skills 中重复的 `spawn_blocking + Arc<Mutex<String>>
/// + 流式回调 + 错误捕获` 模板。行为约定：
/// - `on_line`：可选流式回调，每收到一行均触发一次（用于前端实时展示）。
/// - 所有行拼接进内部缓冲区，行间以 `\n` 分隔（无尾随换行）。
/// - 错误策略：仅当「CLI 执行报错且零输出」时把错误上抛；有输出则尽量返回，
///   容忍 CLI 噪声（与各调用点原有逻辑保持一致）。
pub async fn run_provider_capture(
    provider: Box<dyn AiProvider>,
    prompt: &str,
    on_line: Option<Arc<dyn Fn(String) + Send + Sync>>,
) -> Result<String, String> {
    let provider_name = provider.name().to_string();
    let prompt_bytes = prompt.len();
    let start = std::time::Instant::now();
    log::info!(
        "[adapter] AI CLI start: provider={} prompt_bytes={}",
        provider_name,
        prompt_bytes
    );
    let captured: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
    let captured_clone = captured.clone();
    let exec_result: Arc<Mutex<Result<(), String>>> = Arc::new(Mutex::new(Ok(())));
    let exec_result_clone = exec_result.clone();
    let prompt_owned = prompt.to_string();
    let on_line_clone = on_line.clone();
    tokio::task::spawn_blocking(move || {
        let r = provider.execute(&prompt_owned, &|line: String| {
            if let Some(cb) = &on_line_clone {
                cb(line.clone());
            }
            if let Ok(mut o) = captured_clone.lock() {
                if !o.is_empty() {
                    o.push('\n');
                }
                o.push_str(&line);
            }
        });
        if let Ok(mut g) = exec_result_clone.lock() {
            *g = r;
        }
    })
    .await
    .map_err(|e| {
        let err = e.to_string();
        log::error!(
            "[adapter] AI CLI failed: provider={} duration_ms={} error=spawn_blocking: {}",
            provider_name,
            start.elapsed().as_millis(),
            err
        );
        err
    })?;

    let raw = captured
        .lock()
        .map_err(|e| {
            let err = e.to_string();
            log::error!(
                "[adapter] AI CLI failed: provider={} duration_ms={} error=captured lock: {}",
                provider_name,
                start.elapsed().as_millis(),
                err
            );
            err
        })?
        .clone();
    let exec = exec_result.lock().map_err(|e| {
        let err = e.to_string();
        log::error!(
            "[adapter] AI CLI failed: provider={} duration_ms={} error=exec_result lock: {}",
            provider_name,
            start.elapsed().as_millis(),
            err
        );
        err
    })?;
    match &*exec {
        Ok(()) => {
            log::info!(
                "[adapter] AI CLI done: provider={} duration_ms={} stdout_lines={}",
                provider_name,
                start.elapsed().as_millis(),
                raw.lines().count()
            );
            Ok(raw)
        }
        Err(e) if raw.trim().is_empty() => {
            log::error!(
                "[adapter] AI CLI failed: provider={} duration_ms={} error={}",
                provider_name,
                start.elapsed().as_millis(),
                e
            );
            Err(e.clone())
        }
        Err(_) => {
            log::warn!(
                "[adapter] AI CLI done with errors: provider={} duration_ms={} stdout_lines={} (returning partial output)",
                provider_name,
                start.elapsed().as_millis(),
                raw.lines().count()
            );
            Ok(raw)
        }
    }
}

// ═════════════ Provider 预设（供设置页下拉框使用）═════════════
// 数据来源：cc-switch 项目（https://github.com/farion1231/cc-switch）+ 主流厂商官方文档
// 精选主流供应商，覆盖国际 + 国内主流，供前端选择后自动带出 base_url 和模型列表。

use serde::Serialize;

/// Provider 预设项：包含供应商元信息 + 默认 base_url + 推荐模型列表。
#[derive(Debug, Clone, Serialize)]
pub struct ProviderPreset {
    /// 供应商 ID（如 "anthropic"、"openai"）
    pub id: String,
    /// 显示名称（如 "Anthropic (Claude)"）
    pub name: String,
    /// API 协议类型：anthropic / openai / gemini
    pub protocol: String,
    /// 默认 base_url
    pub base_url: String,
    /// 申请 API Key 的网址
    pub api_key_url: String,
    /// 推荐模型列表
    pub models: Vec<String>,
}

/// 返回所有预置供应商列表（静态数据，编译期常量）。
/// 模型列表来源：cc-switch 项目（https://github.com/farion1231/cc-switch）2026-07 最新数据。
pub fn list_provider_presets() -> Vec<ProviderPreset> {
    vec![
        ProviderPreset {
            id: "anthropic".into(),
            name: "Anthropic (Claude)".into(),
            protocol: "anthropic".into(),
            base_url: "https://api.anthropic.com".into(),
            api_key_url: "https://console.anthropic.com/account/keys".into(),
            models: vec![
                "claude-sonnet-5".into(),
                "claude-opus-4-8".into(),
                "claude-haiku-4-5-20251001".into(),
            ],
        },
        ProviderPreset {
            id: "openai".into(),
            name: "OpenAI (GPT)".into(),
            protocol: "openai".into(),
            base_url: "https://api.openai.com/v1".into(),
            api_key_url: "https://platform.openai.com/api-keys".into(),
            models: vec![
                "gpt-5.5".into(),
                "gpt-5.4-mini".into(),
                "o3".into(),
                "o4-mini".into(),
            ],
        },
        ProviderPreset {
            id: "gemini".into(),
            name: "Google Gemini".into(),
            protocol: "gemini".into(),
            base_url: "https://generativelanguage.googleapis.com".into(),
            api_key_url: "https://aistudio.google.com/app/apikey".into(),
            models: vec![
                "gemini-3.5-flash".into(),
                "gemini-3.5-pro".into(),
                "gemini-2.5-flash".into(),
            ],
        },
        ProviderPreset {
            id: "deepseek".into(),
            name: "DeepSeek (深度求索)".into(),
            protocol: "openai".into(),
            base_url: "https://api.deepseek.com".into(),
            api_key_url: "https://platform.deepseek.com/api_keys".into(),
            models: vec!["deepseek-v4-pro".into(), "deepseek-v4-flash".into()],
        },
        ProviderPreset {
            id: "xai".into(),
            name: "xAI (Grok)".into(),
            protocol: "openai".into(),
            base_url: "https://api.x.ai/v1".into(),
            api_key_url: "https://console.x.ai".into(),
            models: vec!["grok-4".into(), "grok-4-mini".into(), "grok-3".into()],
        },
        ProviderPreset {
            id: "mistral".into(),
            name: "Mistral AI".into(),
            protocol: "openai".into(),
            base_url: "https://api.mistral.ai/v1".into(),
            api_key_url: "https://console.mistral.ai/api-keys".into(),
            models: vec![
                "mistral-large-2".into(),
                "codestral-2".into(),
                "mistral-small-3".into(),
            ],
        },
        ProviderPreset {
            id: "groq".into(),
            name: "Groq (高速推理)".into(),
            protocol: "openai".into(),
            base_url: "https://api.groq.com/openai/v1".into(),
            api_key_url: "https://console.groq.com/keys".into(),
            models: vec![
                "llama-4-scout-17b-16e-instruct".into(),
                "llama-4-maverick-17b-128e-instruct".into(),
                "qwen-3-235b-a22b".into(),
            ],
        },
        ProviderPreset {
            id: "zhipu".into(),
            name: "智谱 GLM".into(),
            protocol: "openai".into(),
            base_url: "https://open.bigmodel.cn/api/paas/v4".into(),
            api_key_url: "https://open.bigmodel.cn/usercenter/apikeys".into(),
            models: vec!["glm-5.1".into(), "glm-5-flash".into(), "glm-4-air".into()],
        },
        ProviderPreset {
            id: "moonshot".into(),
            name: "月之暗面 (Kimi)".into(),
            protocol: "openai".into(),
            base_url: "https://api.moonshot.cn/v1".into(),
            api_key_url: "https://platform.moonshot.cn/console/api-keys".into(),
            models: vec![
                "kimi-k2.7-code".into(),
                "kimi-k2.5".into(),
                "moonshot-v1-128k".into(),
            ],
        },
        ProviderPreset {
            id: "qwen".into(),
            name: "阿里通义千问 (DashScope)".into(),
            protocol: "openai".into(),
            base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1".into(),
            api_key_url: "https://bailian.console.aliyun.com/#/api-key".into(),
            models: vec![
                "qwen3-coder-plus".into(),
                "qwen3-235b-a22b".into(),
                "qwen-max".into(),
            ],
        },
        ProviderPreset {
            id: "volcengine".into(),
            name: "火山引擎 (豆包)".into(),
            protocol: "openai".into(),
            base_url: "https://ark.cn-beijing.volces.com/api/v3".into(),
            api_key_url: "https://console.volcengine.com/ark/region:ark+cn-beijing/apiKey".into(),
            models: vec![
                "doubao-seed-2-1-pro-260628".into(),
                "doubao-pro-128k".into(),
                "doubao-lite-32k".into(),
            ],
        },
        ProviderPreset {
            id: "siliconflow".into(),
            name: "硅基流动 (SiliconFlow)".into(),
            protocol: "openai".into(),
            base_url: "https://api.siliconflow.cn/v1".into(),
            api_key_url: "https://cloud.siliconflow.cn/account/ak".into(),
            models: vec![
                "Pro/MiniMaxAI/MiniMax-M2.7".into(),
                "deepseek-ai/DeepSeek-V4-Pro".into(),
                "Qwen/Qwen3-235B-A22B".into(),
            ],
        },
        ProviderPreset {
            id: "minimax".into(),
            name: "MiniMax".into(),
            protocol: "openai".into(),
            base_url: "https://api.minimax.chat/v1".into(),
            api_key_url:
                "https://platform.minimaxi.com/user-center/basic-information/interface-key".into(),
            models: vec!["MiniMax-M2.7".into(), "MiniMax-Text-01".into()],
        },
        ProviderPreset {
            id: "openrouter".into(),
            name: "OpenRouter (聚合网关)".into(),
            protocol: "openai".into(),
            base_url: "https://openrouter.ai/api/v1".into(),
            api_key_url: "https://openrouter.ai/keys".into(),
            models: vec![
                "anthropic/claude-sonnet-5".into(),
                "openai/gpt-5.5".into(),
                "google/gemini-3.5-flash".into(),
            ],
        },
    ]
}
