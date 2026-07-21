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

use tauri::{AppHandle, Emitter};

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

/// 从 settings 读取 HTTP Provider 配置，构造 rllm 统一配置 `RllmProviderConfig`。
///
/// 供 loop_runner 与 dream 复用（消除两处近乎一致的重复实现）。
/// 任一关键字段缺失（api_key / model）或 provider 无法识别时返回 `None`，
/// 调用方据此回退到 CLI Provider。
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
    if raw.api_key.is_empty() || raw.model.is_empty() {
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
        api_key: raw.api_key,
        model: raw.model,
        base_url,
    })
}


