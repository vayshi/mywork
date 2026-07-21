// Agent Loop 主循环。
//
// 流程：
// 1. 从 settings 读取 ai_provider_config 构造 RllmProviderConfig（rllm 1.1 统一后端）
// 2. 组装 system prompt（用户画像 + kb 检索 user_msg + skills 摘要）
// 3. 加载历史消息（从 DB，U5 实现后启用）
// 4. Agent Loop：
//    a. RllmProvider.chat(messages, system, tools, on_delta)
//    b. emit('chat-stream', text_delta) 实时输出
//    c. 累积 tool_calls
//    d. 若无 tool_call → 追加 assistant 消息后 break
//    e. 工具分发：tools::dispatch(state, call) → result
//    f. messages.push(assistant_with_tool_calls)
//    g. messages.push(tool_result)
//    h. max_iterations 检查
// 5. 若 HTTP 不可用，回退到 CLI Provider 单次 execute

use crate::adapter::{first_available_provider, RllmProvider, RllmProviderConfig};
use crate::agent::tools;
use crate::agent::types::{Message, StreamEvent};
use crate::commands::knowledge::search_kb_impl;
use crate::db::AppState;
use rusqlite::params;
use tauri::{AppHandle, Emitter, Manager};

/// Agent Loop 最大迭代次数（防止死循环）。
const MAX_ITERATIONS: usize = 8;

/// settings 表中存储飞书应用配置的 key（与 tools.rs、commands/system.rs 保持一致）。
const FEISHU_CONFIG_KEY: &str = "feishu_app_config";

/// Agent Loop 入口。
///
/// 优先走 HTTP API + Agent Loop；若 HTTP 配置不可用，回退到 CLI Provider。
pub async fn run(app: &AppHandle, user_msg: &str) -> Result<(), String> {
    log::info!("[agent] loop run: start msg_len={}", user_msg.len());
    let state = app.state::<AppState>();

    // 尝试读取 HTTP 配置
    let http_config = read_http_config(&state);

    if let Some(cfg) = http_config {
        // 走 Agent Loop
        run_agent_loop(app, &state, &cfg, user_msg).await
    } else {
        // 回退到 CLI Provider
        run_cli_fallback(app, user_msg).await
    }
}

/// 从 settings 表读取 HTTP Provider 配置。委托 `agent::read_http_config` 共享实现。
///
/// 返回 None 的情况：
/// - 无 ai_provider_config 记录
/// - api_key 或 model 为空
/// - protocol 字段无法识别
fn read_http_config(state: &AppState) -> Option<RllmProviderConfig> {
    crate::agent::read_http_config(state)
}

/// 从 settings 表读取飞书配置是否有效（app_id + app_secret 均非空）。
///
/// 用于决定 Agent Loop 是否注册 3 个飞书工具。
/// 读取或解析失败时返回 false（保守策略：不注册飞书工具，避免 Agent 调用必然失败的工具）。
fn read_feishu_enabled(state: &AppState) -> bool {
    let db = match state.db.lock() {
        Ok(db) => db,
        Err(_) => return false,
    };
    let json: String = db
        .query_row(
            "SELECT value FROM settings WHERE key=?1",
            params![FEISHU_CONFIG_KEY],
            |r| r.get(0),
        )
        .unwrap_or_default();
    if json.is_empty() {
        return false;
    }
    let cfg: crate::adapter::feishu::FeishuConfig = match serde_json::from_str(&json) {
        Ok(c) => c,
        Err(_) => return false,
    };
    cfg.is_valid()
}

/// 加载历史消息的最大条数（避免上下文爆炸）。
const MAX_HISTORY_MESSAGES: i64 = 50;

/// 执行 Agent Loop 主循环。
async fn run_agent_loop(
    app: &AppHandle,
    state: &AppState,
    cfg: &RllmProviderConfig,
    user_msg: &str,
) -> Result<(), String> {
    // 1. 组装 system prompt（rllm 在构建期注入 system，故必须先于 Provider 构造）
    let kb_hits = search_kb_impl(state, user_msg.to_string(), Some(5)).unwrap_or_default();
    let system = build_system_prompt(&kb_hits);

    // T2：用 rllm 统一 Provider 替换自研 HttpProvider；system 在构建期注入。
    let provider = RllmProvider::new(cfg.clone(), Some(system.clone()))?;
    let display_name = format!("{} ({})", cfg.provider_id, cfg.model);

    // 2. 加载历史消息 + 追加当前 user 消息
    // 单次加载历史消息，避免重复查询带来的 race condition（R5）
    let mut messages: Vec<Message> = {
        let db = state.db.lock().map_err(|e| {
            log::error!("[agent] run_agent_loop db lock failed: error={}", e);
            e.to_string()
        })?;
        crate::commands::chat::load_recent_messages(&db, MAX_HISTORY_MESSAGES)
    };
    let history_len = messages.len();
    messages.push(Message::user(user_msg));

    // 3. emit "Thinking" 提示
    emit_text(app, &format!("Thinking ({}...)", display_name)).await?;

    // 4. Agent Loop
    // U2：合并内置工具 + 已连接 MCP Server 的工具。
    // U4：飞书配置有效时额外追加 3 个飞书工具（feishu_send_message / list_approvals / read_doc）。
    // 采用"先 clone connections 释放 std::sync::Mutex 锁，再 await"模式，
    // 避免 MutexGuard 跨 await 导致 future 非 Send（参考 mcp.rs::auto_connect_from_config）。
    let tools_spec = {
        let connections = state
            .mcp_manager
            .lock()
            .map_err(|e| e.to_string())?
            .connections();
        // 读取飞书配置，判断是否注册飞书工具（与 list_tools 内部判断保持一致）
        let feishu_enabled = read_feishu_enabled(state);
        tools::list_tools_from_connections(&connections, feishu_enabled).await
    };
    let mut iter = 0;
    loop {
        iter += 1;
        if iter > MAX_ITERATIONS {
            log::warn!("[agent] loop reached max_iterations={}", MAX_ITERATIONS);
            emit_text(app, &format!("\n[达到最大迭代次数 {}]", MAX_ITERATIONS)).await?;
            break;
        }

        log::info!("[agent] loop iteration: {}", iter);
        let (text, tool_calls) = provider
            .chat(&messages, &system, &tools_spec, &|ev| match ev {
                StreamEvent::TextDelta(t) => {
                    let _ = app.emit("chat-stream", t);
                }
                StreamEvent::ToolCallDelta(fragment) => {
                    log::debug!("[agent] tool call delta: {} bytes", fragment.len());
                }
                StreamEvent::Done => {}
            })
            .await?;

        if tool_calls.is_empty() {
            // 无工具调用，追加最终 assistant 消息并退出
            messages.push(Message::assistant(&text));
            log::info!(
                "[agent] loop done: iterations={} final_text_len={}",
                iter,
                text.len()
            );
            break;
        }

        // 有工具调用，追加 assistant 消息（含 tool_calls）
        messages.push(Message::assistant_with_tool_calls(
            &text,
            tool_calls.clone(),
        ));

        // 分发每个工具调用（同步执行，DB 查询不阻塞 tokio runtime 过久）
        for call in &tool_calls {
            log::info!("[agent] dispatching tool: name={}", call.name);
            // emit 工具调用提示
            emit_text(app, &format!("\n[调用工具: {}]", call.name)).await?;
            match tools::dispatch(state, call).await {
                Ok(result) => {
                    log::info!(
                        "[agent] tool success: name={} result_len={}",
                        call.name,
                        result.len()
                    );
                    messages.push(Message::tool_result(&call.id, &result, &call.name));
                }
                Err(e) => {
                    log::error!("[agent] tool failed: name={} error={}", call.name, e);
                    // 使用 serde_json 构造错误负载，避免手工转义导致的 JSON 损坏（R7）
                    let err_payload = serde_json::json!({ "error": e }).to_string();
                    messages.push(Message::tool_result(&call.id, &err_payload, &call.name));
                }
            }
        }
        // 继续循环，让 LLM 基于工具结果继续生成
    }

    // 5. 持久化本次新增的消息（跳过历史部分）
    let new_messages = &messages[history_len..];
    if let Ok(mut db) = state.db.lock() {
        crate::commands::chat::save_messages(&mut db, new_messages);
    } else {
        log::warn!("[agent] failed to lock db for saving messages");
    }
    log::info!(
        "[agent] loop complete: total_messages={} new_messages={}",
        messages.len(),
        new_messages.len()
    );
    Ok(())
}

/// 回退到 CLI Provider 的单次调用。
///
/// 优先读 `active_provider` settings 选择用户指定的 CLI Provider；
/// 若未设置或不可用，回退到 `first_available_provider()`。
async fn run_cli_fallback(app: &AppHandle, user_msg: &str) -> Result<(), String> {
    let provider = {
        let state = app.state::<AppState>();
        let db = state.db.lock().ok();
        let active_name = db
            .as_ref()
            .and_then(|conn| {
                crate::db::get_setting_sync(conn, "active_provider")
                    .ok()
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or_default();
        if !active_name.is_empty() {
            // 在 build_providers 中查找匹配的 provider
            crate::adapter::build_providers()
                .into_iter()
                .find(|p| p.name().to_lowercase() == active_name.to_lowercase() && p.is_available())
        } else {
            None
        }
    }
    .or_else(first_available_provider);

    if let Some(provider) = provider {
        log::info!("[agent] cli fallback: provider={}", provider.display_name());
        emit_text(app, &format!("Thinking ({}...)", provider.display_name())).await?;
        let a = app.clone();
        let msg = user_msg.to_string();
        tokio::task::spawn_blocking(move || {
            let _ = provider.execute(&msg, &|line| {
                let _ = a.emit("chat-stream", line);
            });
        })
        .await
        .map_err(|e| format!("{}", e))?;
    } else {
        log::warn!("[agent] no provider available");
        emit_text(
            app,
            "未配置 AI。请在设置页配置 API Key，或安装 claude/codex/gemini CLI。",
        )
        .await?;
    }
    Ok(())
}

/// 组装 system prompt。
///
/// 包含：
/// - 角色定位（Personal OS 助手）
/// - 知识库检索结果（top 5）
/// - 工具使用指引
fn build_system_prompt(kb_hits: &[crate::commands::knowledge::KbHit]) -> String {
    let mut prompt = String::new();
    prompt.push_str("你是 Personal OS 的应用内助手。用户通过对话与本地工作区交互。\n\n");
    prompt.push_str("你可以调用工具查询用户的项目、任务、技能、决策和知识库。\n");
    prompt.push_str("当需要具体数据时，优先调用工具而非凭空猜测。\n\n");

    if !kb_hits.is_empty() {
        prompt.push_str("## 相关知识库条目（来自用户工作区）\n\n");
        for (i, hit) in kb_hits.iter().enumerate() {
            prompt.push_str(&format!(
                "### {}. [{}] {}\n{}\n\n",
                i + 1,
                hit.source_type,
                hit.title,
                hit.snippet
            ));
        }
    }

    // T4：本地 Markdown 知识库笔记工具说明（与上方「业务知识库」是两套独立系统）。
    prompt.push_str("\n## 本地 Markdown 知识库笔记\n\n");
    prompt.push_str("除上方「业务知识库」外，你还可以直接读写本地 Markdown 笔记（两套系统相互独立）：\n");
    prompt.push_str("- `search_kb_notes`：搜索笔记内容（flowix CJK bigram 倒排，中文效果好）\n");
    prompt.push_str("- `read_kb_note`：读取某篇笔记的完整 Markdown（参数为笔记 id）\n");
    prompt.push_str("- `list_kb_notes`：列出笔记（可按关键字过滤标题/摘要/标签）\n");
    prompt.push_str("- `create_kb_note`：新建一篇笔记（body 可含 Markdown，append-only 最低风险）\n");
    prompt.push_str("- `edit_kb_note`：精确串替换修改笔记（类 Claude Code Edit）。修改前务必先 `read_kb_note` 拿到真实 id 与最新正文，再做精确子串替换；不要凭空重写整篇。\n");
    prompt.push_str("- `delete_kb_note`：删除一篇笔记（破坏性、不可逆）。必须带 `confirm: true` 才会真正删除；调用前务必先 `read_kb_note` 确认目标。\n");
    prompt.push_str("- `rename_kb_note`：重命名一篇笔记（改标题 → 改 .md 文件名，id 不变）。先 `read_kb_note` 确认目标。\n");
    prompt.push_str("- `rename_kb_tag`：按路径式 tag（如 `旅行/泰国`）整棵子树重命名。务必先以 `dry_run: true` 预览将被改写的笔记清单与 tag 映射，确认无误后再以 `dry_run: false` 提交。\n");
    prompt.push_str("注意：不要凭空猜测笔记 id，先用 search_kb_notes / list_kb_notes 拿到真实 id 再操作。\n");
    prompt.push_str("破坏性操作 `delete_kb_note` / `rename_kb_note` / `rename_kb_tag` 现已提供但不可逆，仅当用户在对话中明确要求时才调用，且必须先 `read`/`list`/`search` 确认目标与受影响范围：\n");
    prompt.push_str("- `delete_kb_note` 必须带 `confirm: true` 才会真正删除；\n");
    prompt.push_str("- `rename_kb_tag` 务必先以 `dry_run: true` 预览将被改写的笔记清单与 tag 映射，确认无误后再以 `dry_run: false` 提交。\n");

    prompt
}

/// 流式输出文本到前端。委托 `agent::emit_text` 共享实现（消除与 commands::chat 的重复）。
async fn emit_text(app: &AppHandle, text: &str) -> Result<(), String> {
    crate::agent::emit_text(app, text, "agent").await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapter::RllmProtocol;
    use crate::commands::knowledge::KbHit;
    use crate::db::{init_database, AppState};
    use rusqlite::Connection;
    use std::sync::atomic::AtomicBool;
    use std::sync::Mutex;
    use tokio::sync::Notify;

    fn test_state() -> AppState {
        let conn = Connection::open_in_memory().unwrap();
        init_database(&conn).unwrap();
        AppState {
            db: Mutex::new(conn),
            sentinel_dirty: std::sync::Arc::new(AtomicBool::new(false)),
            sentinel_notify: std::sync::Arc::new(Notify::new()),
            sentinel_enabled: std::sync::Arc::new(AtomicBool::new(false)),
            mcp_manager: std::sync::Arc::new(std::sync::Mutex::new(
                crate::agent::mcp::McpServerManager::new(),
            )),
            feishu_client: std::sync::Arc::new(tokio::sync::Mutex::new(
                crate::adapter::feishu::FeishuClient::new().unwrap(),
            )),
            knowledge: crate::db::mock_knowledge(),
        }
    }

    #[test]
    fn test_build_system_prompt_empty_hits() {
        let prompt = build_system_prompt(&[]);
        assert!(prompt.contains("Personal OS"));
        assert!(prompt.contains("工具"));
        // 无 kb_hits 时不应包含「相关知识库条目」
        assert!(!prompt.contains("相关知识库条目"));
    }

    #[test]
    fn test_build_system_prompt_with_hits() {
        let hits = vec![KbHit {
            source_type: "project".into(),
            source_id: "p1".into(),
            title: "量子计算项目".into(),
            snippet: "研究量子算法".into(),
            project_id: None,
        }];
        let prompt = build_system_prompt(&hits);
        assert!(prompt.contains("相关知识库条目"));
        assert!(prompt.contains("量子计算项目"));
        assert!(prompt.contains("研究量子算法"));
    }

    #[test]
    fn test_build_system_prompt_mentions_kb_tools() {
        let prompt = build_system_prompt(&[]);
        // T4：应说明 Markdown 知识库笔记工具与破坏性操作护栏
        assert!(prompt.contains("search_kb_notes"), "应提及 search_kb_notes");
        assert!(prompt.contains("read_kb_note"), "应提及 read_kb_note");
        assert!(prompt.contains("list_kb_notes"), "应提及 list_kb_notes");
        assert!(prompt.contains("create_kb_note"), "应提及 create_kb_note");
        assert!(prompt.contains("edit_kb_note"), "应提及 edit_kb_note");
        // T4 (C 档)：破坏性 / 批量工具
        assert!(prompt.contains("delete_kb_note"), "应提及 delete_kb_note");
        assert!(prompt.contains("rename_kb_note"), "应提及 rename_kb_note");
        assert!(prompt.contains("rename_kb_tag"), "应提及 rename_kb_tag");
        assert!(
            prompt.contains("破坏性操作"),
            "应提示破坏性操作护栏"
        );
        assert!(
            prompt.contains("confirm"),
            "应提示 delete_kb_note 需 confirm:true"
        );
        assert!(
            prompt.contains("dry_run"),
            "应提示 rename_kb_tag 先 dry_run 预览"
        );
    }

    #[test]
    fn test_read_http_config_empty() {
        let state = test_state();
        let config = read_http_config(&state);
        assert!(config.is_none());
    }

    #[test]
    fn test_read_http_config_with_valid() {
        let state = test_state();
        {
            let db = state.db.lock().unwrap();
            let config = serde_json::json!({
                "provider": "openai",
                "api_key": "sk-test",
                "model": "gpt-5.5",
                "base_url": ""
            });
            db.execute(
                "INSERT INTO settings (key, value) VALUES ('ai_provider_config', ?1)",
                params![config.to_string()],
            )
            .unwrap();
        }
        let config = read_http_config(&state);
        assert!(config.is_some());
        let cfg = config.unwrap();
        assert_eq!(cfg.provider_id, "openai");
        assert_eq!(cfg.api_key, "sk-test");
        assert_eq!(cfg.model, "gpt-5.5");
        assert_eq!(cfg.protocol, RllmProtocol::OpenAICompatible);
        // base_url 为空时应回退到 preset 默认值
        assert!(!cfg.base_url.is_empty());
    }

    #[test]
    fn test_read_http_config_missing_api_key() {
        let state = test_state();
        {
            let db = state.db.lock().unwrap();
            let config = serde_json::json!({
                "provider": "openai",
                "api_key": "",
                "model": "gpt-5.5",
                "base_url": ""
            });
            db.execute(
                "INSERT INTO settings (key, value) VALUES ('ai_provider_config', ?1)",
                params![config.to_string()],
            )
            .unwrap();
        }
        let config = read_http_config(&state);
        assert!(config.is_none());
    }

    #[test]
    fn test_read_http_config_unknown_provider() {
        let state = test_state();
        {
            let db = state.db.lock().unwrap();
            let config = serde_json::json!({
                "provider": "unknown_vendor",
                "api_key": "key",
                "model": "model",
                "base_url": "https://example.com"
            });
            db.execute(
                "INSERT INTO settings (key, value) VALUES ('ai_provider_config', ?1)",
                params![config.to_string()],
            )
            .unwrap();
        }
        let config = read_http_config(&state);
        assert!(config.is_none());
    }
}
