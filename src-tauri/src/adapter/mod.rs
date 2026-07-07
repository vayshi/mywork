use std::io::BufRead;
use std::process::{Command, Stdio};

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

/// Build a child process for the given CLI command and arguments.
/// Returns (child, stdout_reader).
fn spawn_and_stream(cmd: &str, args: &[&str], on_line: &dyn Fn(String)) -> Result<(), String> {
    let mut child = Command::new(cmd)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to start {}: {}", cmd, e))?;

    if let Some(stdout) = child.stdout.take() {
        let reader = std::io::BufReader::new(stdout);
        for line in reader.lines() {
            match line {
                Ok(l) => on_line(l),
                Err(_) => break,
            }
        }
    }

    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        // 子进程退出码非 0：收集 stderr 并返回 Err，让上层走 fallback
        let err = if let Some(stderr) = child.stderr.take() {
            std::io::BufReader::new(stderr)
                .lines()
                .map_while(|r| r.ok())
                .collect::<Vec<_>>()
                .join("\n")
                .trim()
                .to_string()
        } else {
            String::new()
        };
        return Err(format!(
            "{} exited with code {}: {}",
            cmd,
            status.code().unwrap_or(-1),
            err
        ));
    }

    Ok(())
}

/// Check if a command exists by running `which`/`where`.
fn command_exists(cmd: &str) -> bool {
    let which = if cfg!(windows) { "where" } else { "which" };
    Command::new(which)
        .arg(cmd)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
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
        command_exists("claude")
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
        command_exists("codex")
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
        command_exists("opencode")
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
        command_exists("gemini")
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
    build_providers()
        .into_iter()
        .find(|p| p.is_available())
}
