// Agent 模块：轻量 Agent Loop + 工具分发 + 哨兵（sentinel）+ Dream 记忆整合。
//
// 设计原则：手写 ~200 行 Rust，不引入 langchain / auto-gpt。
// - types.rs：共享数据类型（Message / ToolCall / ToolSpec / StreamEvent）
// - loop_runner.rs：Agent 主循环
// - tools.rs：工具注册与分发
// - sentinel.rs：P0 哨兵（跨模块主动盯盘，从原 agent.rs 迁入）
// - mcp.rs：MCP Client 基础设施（rmcp v2.2 封装，stdio+SSE 传输）
// - dream.rs：Dream 记忆整合引擎（定期整合对话历史→learnings）

pub mod dream;
pub mod loop_runner;
pub mod mcp;
pub mod sentinel;
pub mod tools;
pub mod types;

use std::sync::Arc;
use std::sync::OnceLock;

use tauri::{AppHandle, Emitter};

use crate::adapter::RllmProvider;
pub use crate::agent::types::{Message, StreamEvent};

/// settings 表中存储 provider 配置的 key（与 loop_runner / dream / system 一致）。
pub const PROVIDER_CONFIG_KEY: &str = "ai_provider_config";

/// 流式输出文本到前端（逐行 emit，带 25ms 间隔以便 UI 渐进渲染）。
///
/// 供 agent 各子模块（loop_runner / commands::chat 等）复用，消除重复实现。
/// `log_tag` 用于区分日志来源（如 "agent" / "chat"）。
pub async fn emit_text(app: &AppHandle, text: &str, log_tag: &str) -> Result<(), String> {
    for line in text.lines() {
        app.emit("chat-stream", line.to_string()).map_err(|e| {
            log::error!("[{}] emit_text failed: error={}", log_tag, e);
            e.to_string()
        })?;
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    Ok(())
}

/// L6：对可能含 URL 的错误信息做脱敏，避免 API Key / 凭据泄漏到日志或前端：
/// - URL userinfo（`https://user:pass@host`）→ `https://***@host`
/// - 查询参数中的 key/token/secret/api_key → 值替换为 `***`
pub fn redact_url_secrets(s: &str) -> String {
    static USERINFO_RE: OnceLock<regex::Regex> = OnceLock::new();
    static PARAM_RE: OnceLock<regex::Regex> = OnceLock::new();
    let userinfo_re = USERINFO_RE
        .get_or_init(|| regex::Regex::new(r"://[^/@\s]+@").expect("invalid userinfo regex"));
    let param_re = PARAM_RE.get_or_init(|| {
        regex::Regex::new(r"(?i)([?&](?:api[_-]?key|key|token|secret|signature|auth)=)[^&\s]+")
            .expect("invalid param regex")
    });
    let out = userinfo_re.replace_all(s, "://***@");
    param_re.replace_all(&out, "${1}***").to_string()
}

/// 从 settings 读取 HTTP Provider 配置，构造 rllm 统一配置 `RllmProviderConfig`。
///
/// 供 loop_runner 与 dream 复用（消除两处近乎一致的重复实现）。
/// 任一关键字段缺失（api_key / model）或 provider 无法识别时返回 `None`，
/// 调用方据此返回错误或降级处理。
pub fn read_http_config(state: &crate::db::AppState) -> Option<crate::adapter::RllmProviderConfig> {
    use crate::adapter::{RllmProtocol, RllmProviderConfig};
    use rusqlite::params;

    let db = state.db.lock().ok()?;
    let json: String = db
        .query_row(
            "SELECT value FROM settings WHERE key=?1",
            params![PROVIDER_CONFIG_KEY],
            |r| r.get(0),
        )
        .unwrap_or_default();
    if json.is_empty() {
        return None;
    }
    #[derive(serde::Deserialize)]
    struct RawConfig {
        provider: String,
        api_key: String,
        model: String,
        base_url: String,
    }
    let raw: RawConfig = serde_json::from_str(&json).ok()?;
    // keyring 优先、settings JSON 明文兜底（存量明文由启动迁移一次性搬迁）
    let api_key = crate::secrets::read_secret(crate::secrets::KEY_PROVIDER_API_KEY, &raw.api_key);
    if api_key.is_empty() || raw.model.is_empty() {
        return None;
    }
    let preset = crate::adapter::list_provider_presets()
        .into_iter()
        .find(|p| p.id == raw.provider)?;
    let protocol = RllmProtocol::from_str(&preset.protocol)?;
    let base_url = if raw.base_url.is_empty() {
        preset.base_url
    } else {
        raw.base_url
    };
    Some(RllmProviderConfig {
        provider_id: raw.provider,
        protocol,
        api_key,
        model: raw.model,
        base_url,
    })
}

/// 调用 AI Provider 返回原始文本（仅 HTTP，无 CLI 回退）。
///
/// 作为 8 个业务调用点（wiki/ingest、bookmarks、skills、plan、sentinel、
/// chat/analyze 等）统一的 AI 入口。完全移除 CLI 子系统后，HTTP 不可
/// 用时直接返回 `Err`，由调用方根据业务语义决定降级策略
/// （返回原文 / 返回空报告 / 抛错给前端）。
///
/// # 参数
/// - `state`: Tauri AppState，用于读取 `ai_provider_config`
/// - `prompt`: 用户提示文本
/// - `system`: 可选 system 提示（如 "You are a helpful assistant"）
/// - `on_delta`: 可选流式回调（每收到 `TextDelta` 触发一次，供前端渐进渲染）
///
/// # 返回
/// - `Ok(text)`: AI 完整响应文本
/// - `Err(msg)`: HTTP 未配置 / 构造 Provider 失败 / 调用失败
pub async fn call_ai_text(
    state: &crate::db::AppState,
    prompt: &str,
    system: Option<&str>,
    on_delta: Option<Arc<dyn Fn(StreamEvent) + Send + Sync>>,
) -> Result<String, String> {
    let cfg = read_http_config(state).ok_or_else(|| {
        log::warn!("[agent] call_ai_text: no HTTP provider configured");
        "未配置 AI Provider，请在设置中配置 HTTP Provider".to_string()
    })?;
    let provider_id = cfg.provider_id.clone();
    let provider = RllmProvider::new(cfg, system.map(|s| s.to_string())).map_err(|e| {
        let e = redact_url_secrets(&e);
        log::error!("[agent] call_ai_text RllmProvider::new failed: error={}", e);
        e
    })?;
    let messages = vec![Message::user(prompt.to_string())];
    // 流式回调适配：on_delta 为 None 时使用 no-op，保证 chat() 拿到合法引用
    let noop: Arc<dyn Fn(StreamEvent) + Send + Sync> = Arc::new(|_ev: StreamEvent| {});
    let cb = on_delta.unwrap_or(noop);
    let on_delta_ref = cb.as_ref();
    let (text, _tool_calls, _usage) = provider
        .chat(&messages, "", &[], on_delta_ref)
        .await
        .map_err(|e| {
            let e = redact_url_secrets(&e);
            log::error!(
                "[agent] call_ai_text RllmProvider.chat failed: provider={} error={}",
                provider_id,
                e
            );
            e
        })?;
    log::info!(
        "[agent] call_ai_text via rllm: provider={} bytes={}",
        provider_id,
        text.len()
    );
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::redact_url_secrets;

    /// L6：URL userinfo 与查询参数中的敏感信息应被脱敏。
    #[test]
    fn test_redact_url_secrets() {
        // userinfo 凭据
        assert_eq!(
            redact_url_secrets("connect failed: https://user:pass@example.com/v1"),
            "connect failed: https://***@example.com/v1"
        );
        // 查询参数 key / api_key / token
        assert_eq!(
            redact_url_secrets("bad request: https://host/v1?key=AIzaSyAbCdEfGh1234567890&x=1"),
            "bad request: https://host/v1?key=***&x=1"
        );
        assert_eq!(
            redact_url_secrets("err https://host/v1?api_key=sk-abcdef123456"),
            "err https://host/v1?api_key=***"
        );
        // 普通 URL / 无敏感信息时原样保留
        assert_eq!(
            redact_url_secrets("plain https://api.openai.com/v1 messages"),
            "plain https://api.openai.com/v1 messages"
        );
        // 无 scheme 的纯文本不变
        assert_eq!(redact_url_secrets("timeout after 30s"), "timeout after 30s");
    }
}
