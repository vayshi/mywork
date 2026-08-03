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
// 5. HTTP 不可用时直接 emit 错误提示（已完全移除 CLI 子系统）

use crate::adapter::{RllmProvider, RllmProviderConfig};
use crate::agent::tools;
use crate::agent::tools::DispatchOutcome;
use crate::agent::types::capability;
use crate::agent::types::{Message, StreamEvent, ToolSpec, Usage};
use crate::commands::knowledge::search_kb_impl;
use crate::db::AppState;
use rusqlite::params;
use tauri::{AppHandle, Emitter, Manager};

/// Agent Loop 最大迭代次数（防止死循环）。
const MAX_ITERATIONS: usize = 8;

/// U4：tool_calls_log 表 result 字段最大字符数（截断防止日志表膨胀）。
const TOOL_CALL_RESULT_MAX_CHARS: usize = 500;

/// M1：单轮 LLM 返回的最大工具调用数（超出丢弃，防止 messages 无界膨胀回灌 LLM）。
const MAX_TOOL_CALLS_PER_ITER: usize = 10;

/// M3：注入 LLM 上下文的工具结果最大字符数（超出截断并标注，防止超大结果撑爆上下文）。
const TOOL_RESULT_MAX_CHARS_FOR_LLM: usize = 4000;

/// 按 char 边界截断工具结果用于回灌 LLM（避免切断 UTF-8 多字节字符）。
fn clamp_tool_result(s: &str) -> String {
    let char_count = s.chars().count();
    if char_count <= TOOL_RESULT_MAX_CHARS_FOR_LLM {
        return s.to_string();
    }
    let truncated: String = s.chars().take(TOOL_RESULT_MAX_CHARS_FOR_LLM).collect();
    format!(
        "{}\n…[已截断：共 {} 字符，仅展示前 {} 字符]…",
        truncated, char_count, TOOL_RESULT_MAX_CHARS_FOR_LLM
    )
}

/// U4：纯文本响应（无 tool_call）时写入 tool_calls_log 的 tool_name 占位符。
const TEXT_RESPONSE_TOOL_NAME: &str = "(text_response)";

/// U2：触发 destructive capability 的启发式关键词清单（英文与显式组合词直接命中）。
///
/// 当 user_msg 无 `/destructive` 显式前缀但命中以下任一关键词时，
/// `filter_tools_by_capability` 会自动追加 destructive 工具子集。
const DESTRUCTIVE_KEYWORDS: &[&str] = &[
    "重命名",
    "改名",
    "修改笔记",
    "批量改",
    "delete",
    "remove",
    "rename",
    "clear",
];

/// L1：中文破坏性动词（单独出现不触发，避免“清理一下桌面”等口语误触发）。
const DESTRUCTIVE_VERBS: &[&str] = &["删除", "移除", "清空", "清理"];

/// L1：知识库相关宾语——中文动词需与任一宾语词**同时**出现才视为破坏性意图
/// （如“删除旧笔记”→ 删除+笔记；而“清理桌面图片”不含宾语词，不触发）。
const DESTRUCTIVE_OBJECTS: &[&str] = &[
    "笔记",
    "文件",
    "任务",
    "项目",
    "记录",
    "数据",
    "分类",
    "标签",
    "看板",
    "卡片",
    "阶段",
    "子任务",
];

/// L1：启发式判断 user_msg 是否含破坏性意图（不区分大小写）。
///
/// 规则：英文关键词或显式组合词直接命中；中文动词须与知识库宾语词同时出现。
fn user_msg_triggers_destructive(user_msg: &str) -> bool {
    let lower = user_msg.to_lowercase();
    if DESTRUCTIVE_KEYWORDS
        .iter()
        .any(|kw| lower.contains(kw.to_lowercase().as_str()))
    {
        return true;
    }
    DESTRUCTIVE_VERBS.iter().any(|v| lower.contains(v))
        && DESTRUCTIVE_OBJECTS.iter().any(|o| lower.contains(o))
}

/// U2：显式 capability 前缀指令列表。
///
/// user_msg 以这些前缀开头时，`filter_tools_by_capability` 强制切到对应 capability 子集：
/// - `/research ` → research + chat
/// - `/destructive ` → 全部（含 destructive）
/// - `/communication ` → chat + communication
const PREFIX_RESEARCH: &str = "/research ";
const PREFIX_DESTRUCTIVE: &str = "/destructive ";
const PREFIX_COMMUNICATION: &str = "/communication ";

/// U2：按 capability 过滤工具子集。
///
/// 借鉴 DeepTutor v1.4.0 的 Capabilities 插件模型，根据 user_msg 语义
/// 仅向 LLM 暴露相关工具子集，减少 LLM 误调用（尤其破坏性工具默认不可见）。
///
/// 过滤规则（优先级从高到低）：
/// 1. `/destructive ` 前缀 → 全部工具（含 destructive）
/// 2. `/research ` 前缀 → research + chat + mcp
/// 3. `/communication ` 前缀 → chat + communication + mcp
/// 4. 无前缀（默认）→ chat + research + communication + mcp（剔除 destructive）
/// 5. 启发式：无前缀但 user_msg 含 [`DESTRUCTIVE_KEYWORDS`] 任一关键词 → 追加 destructive
///
/// MCP 工具（capability=mcp）在所有场景下保留，因 MCP 工具集由用户配置，
/// 可能包含只读查询工具，统一剔除会丢失用户预期功能。
fn filter_tools_by_capability(tools: &[ToolSpec], user_msg: &str) -> Vec<ToolSpec> {
    // 规则 1-3：显式前缀
    if user_msg.starts_with(PREFIX_DESTRUCTIVE) {
        return tools.to_vec();
    }
    if user_msg.starts_with(PREFIX_RESEARCH) {
        return tools
            .iter()
            .filter(|t| {
                matches!(
                    t.capability.as_str(),
                    capability::RESEARCH | capability::CHAT | capability::MCP
                )
            })
            .cloned()
            .collect();
    }
    if user_msg.starts_with(PREFIX_COMMUNICATION) {
        return tools
            .iter()
            .filter(|t| {
                matches!(
                    t.capability.as_str(),
                    capability::CHAT | capability::COMMUNICATION | capability::MCP
                )
            })
            .cloned()
            .collect();
    }

    // 规则 4-5：无前缀，默认剔除 destructive；启发式命中时追加
    let destructive_triggered = user_msg_triggers_destructive(user_msg);

    tools
        .iter()
        .filter(|t| {
            if t.capability == capability::DESTRUCTIVE {
                destructive_triggered
            } else {
                // 默认保留 chat + research + communication + mcp
                true
            }
        })
        .cloned()
        .collect()
}

/// Agent Loop 入口。
///
/// 仅走 HTTP API + Agent Loop；HTTP 配置不可用时 emit 错误提示并返回。
pub async fn run(app: &AppHandle, user_msg: &str) -> Result<(), String> {
    log::info!("[agent] loop run: start msg_len={}", user_msg.len());
    let state = app.state::<AppState>();

    // 读取 HTTP 配置；不可用时直接提示用户配置（无 CLI 回退）
    let cfg = match crate::agent::read_http_config(&state) {
        Some(c) => c,
        None => {
            log::warn!("[agent] no HTTP provider configured");
            emit_text(app, "未配置 AI Provider，请在设置中配置 HTTP Provider。").await?;
            return Ok(());
        }
    };
    run_agent_loop(app, &state, &cfg, user_msg).await
}

/// 从 settings 表读取飞书配置是否有效（app_id + app_secret 均非空）。
///
/// 用于决定 Agent Loop 是否注册 3 个飞书工具。
/// 委托 `tools::read_feishu_config`（M8：消除两处重复实现）；读取/解析失败时
/// 返回 false（保守策略：不注册飞书工具，避免 Agent 调用必然失败的工具）。
fn read_feishu_enabled(state: &AppState) -> bool {
    match crate::agent::tools::read_feishu_config(state) {
        Ok(cfg) => cfg.is_valid(),
        Err(_) => false,
    }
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

    // 3-4. Agent Loop
    // H1 修复：loop 主体包进 async block 收集结果。无论循环成功还是中途失败
    // （provider.chat 错误 / emit 失败 / 工具错误），最后都统一保存已产生的消息，
    // 避免整轮对话上下文丢失。
    let loop_result: Result<(), String> = (async {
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
        // U2：按 capability 过滤工具子集（默认剔除 destructive，减少 LLM 误调用）
        let tools_spec = filter_tools_by_capability(&tools_spec, user_msg);
        log::info!(
            "[agent] tools filtered by capability: count={} user_msg_len={}",
            tools_spec.len(),
            user_msg.len()
        );
        let mut iter = 0;
        loop {
            iter += 1;
            if iter > MAX_ITERATIONS {
                log::warn!("[agent] loop reached max_iterations={}", MAX_ITERATIONS);
                emit_text(app, &format!("\n[达到最大迭代次数 {}]", MAX_ITERATIONS)).await?;
                break;
            }

            log::info!("[agent] loop iteration: {}", iter);
            let (text, tool_calls, usage) = provider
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
            // U4：日志记录 per-call token 用量（U4-5 将落库到 tool_calls_log）
            if let Some(u) = &usage {
                log::info!(
                    "[agent] loop usage: model={} tokens_in={} tokens_out={} estimated={}",
                    u.model,
                    u.tokens_in,
                    u.tokens_out,
                    u.estimated
                );
            }

            if tool_calls.is_empty() {
                // 无工具调用，追加最终 assistant 消息并退出
                messages.push(Message::assistant(&text));
                // U4：纯文本响应也写入 tool_calls_log（tool_name='(text_response)'），记录 usage
                log_tool_calls(
                    state,
                    iter,
                    &uuid::Uuid::new_v4().to_string(),
                    &[],
                    &[],
                    &text,
                    usage.as_ref(),
                );
                log::info!(
                    "[agent] loop done: iterations={} final_text_len={}",
                    iter,
                    text.len()
                );
                break;
            }

            // M1：限制每轮工具调用数量，防止 messages 无界膨胀
            let tool_calls = if tool_calls.len() > MAX_TOOL_CALLS_PER_ITER {
                log::warn!(
                    "[agent] truncating tool_calls: count={} cap={}",
                    tool_calls.len(),
                    MAX_TOOL_CALLS_PER_ITER
                );
                tool_calls[..MAX_TOOL_CALLS_PER_ITER].to_vec()
            } else {
                tool_calls
            };

            // 有工具调用，追加 assistant 消息（含 tool_calls）
            messages.push(Message::assistant_with_tool_calls(
                &text,
                tool_calls.clone(),
            ));

            // U4：本次 LLM 调用的唯一标识符（所有 tool_call 行共享同一值，便于 U5 去重查询）
            let llm_call_id = uuid::Uuid::new_v4().to_string();

            // 分发每个工具调用（同步执行，DB 查询不阻塞 tokio runtime 过久）
            // U4：改用 dispatch_with_timing 获取 duration_ms，供 U5 成本面板展示
            let mut outcomes: Vec<DispatchOutcome> = Vec::with_capacity(tool_calls.len());
            for call in &tool_calls {
                log::info!("[agent] dispatching tool: name={}", call.name);
                // emit 工具调用提示
                emit_text(app, &format!("\n[调用工具: {}]", call.name)).await?;
                let outcome = tools::dispatch_with_timing(state, call).await;
                match &outcome.result {
                    Ok(result) => {
                        log::info!(
                            "[agent] tool success: name={} result_len={} duration_ms={}",
                            call.name,
                            result.len(),
                            outcome.duration_ms
                        );
                        // M3：注入 LLM 前截断超大工具结果，防止撑爆上下文
                        let result_for_llm = clamp_tool_result(result);
                        messages.push(Message::tool_result(&call.id, &result_for_llm, &call.name));
                    }
                    Err(e) => {
                        log::error!(
                            "[agent] tool failed: name={} error={} duration_ms={}",
                            call.name,
                            e,
                            outcome.duration_ms
                        );
                        // 使用 serde_json 构造错误负载，避免手工转义导致的 JSON 损坏（R7）
                        let err_payload = serde_json::json!({ "error": e }).to_string();
                        messages.push(Message::tool_result(&call.id, &err_payload, &call.name));
                    }
                }
                outcomes.push(outcome);
            }
            // U4：写入 tool_calls_log 表（每个 tool_call 一行，共享 llm_call_id 与 usage）
            log_tool_calls(
                state,
                iter,
                &llm_call_id,
                &tool_calls,
                &outcomes,
                &text,
                usage.as_ref(),
            );
            // 继续循环，让 LLM 基于工具结果继续生成
        }
        Ok(())
    })
    .await;

    // 5. 持久化本次新增的消息（跳过历史部分）——无论 loop 成功/失败均保存（H1）
    let new_messages = &messages[history_len..];
    if let Ok(mut db) = state.db.lock() {
        crate::commands::chat::save_messages(&mut db, new_messages);
    } else {
        log::warn!("[agent] failed to lock db for saving messages");
    }
    log::info!(
        "[agent] loop complete: total_messages={} new_messages={} loop_ok={}",
        messages.len(),
        new_messages.len(),
        loop_result.is_ok()
    );
    loop_result
}

/// U4：把一次 LLM 调用产生的 tool_calls 与 usage 写入 tool_calls_log 表。
///
/// 落库规则（与 plan 文档 KTD4 一致）：
/// - 有 tool_call 时：每个 tool_call 一行，共享同一 `llm_call_id` 与 `usage` 字段
///   （`tokens_in`/`tokens_out`/`model`/`estimated` 复制到每行，U5 查询时用
///   `DISTINCT llm_call_id` 去重，避免重复计算 LLM 成本）
/// - 无 tool_call（纯文本响应）时：写一行 `tool_name='(text_response)'`，
///   `duration_ms=0`，`success=1`，记录本次 LLM 调用的 usage
/// - `result` 字段截断到 [`TOOL_CALL_RESULT_MAX_CHARS`] 字符，防止日志表膨胀
/// - 写入失败仅 `warn` 日志，不阻断 Agent Loop（cost tracking 是观测项，不影响主流程）
fn log_tool_calls(
    state: &AppState,
    iteration: usize,
    llm_call_id: &str,
    tool_calls: &[crate::agent::types::ToolCall],
    outcomes: &[DispatchOutcome],
    final_text: &str,
    usage: Option<&Usage>,
) {
    let db = match state.db.lock() {
        Ok(db) => db,
        Err(e) => {
            log::warn!("[agent] log_tool_calls db lock failed: error={}", e);
            return;
        }
    };

    let tokens_in = usage.map(|u| u.tokens_in as i64).unwrap_or(0);
    let tokens_out = usage.map(|u| u.tokens_out as i64).unwrap_or(0);
    let model = usage.map(|u| u.model.as_str()).unwrap_or("");
    let estimated = usage.map(|u| u.estimated as i64).unwrap_or(0);

    let insert_sql = "INSERT INTO tool_calls_log \
        (id, llm_call_id, iteration, tool_name, arguments, result, success, duration_ms, \
         tokens_in, tokens_out, model, estimated) \
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)";

    if tool_calls.is_empty() {
        // 纯文本响应：写一行 tool_name='(text_response)'
        let row_id = uuid::Uuid::new_v4().to_string();
        let truncated = truncate_str(final_text, TOOL_CALL_RESULT_MAX_CHARS);
        if let Err(e) = db.execute(
            insert_sql,
            params![
                row_id,
                llm_call_id,
                iteration as i64,
                TEXT_RESPONSE_TOOL_NAME,
                "",
                truncated,
                1, // success
                0, // duration_ms
                tokens_in,
                tokens_out,
                model,
                estimated,
            ],
        ) {
            log::warn!(
                "[agent] log_tool_calls insert text_response failed: error={}",
                e
            );
        }
        return;
    }

    // 每个 tool_call 一行
    for (i, call) in tool_calls.iter().enumerate() {
        let outcome = &outcomes[i];
        let row_id = uuid::Uuid::new_v4().to_string();
        let truncated_result = match &outcome.result {
            Ok(s) => truncate_str(s, TOOL_CALL_RESULT_MAX_CHARS),
            Err(e) => truncate_str(e, TOOL_CALL_RESULT_MAX_CHARS),
        };
        let success = outcome.result.is_ok() as i64;
        if let Err(e) = db.execute(
            insert_sql,
            params![
                row_id,
                llm_call_id,
                iteration as i64,
                call.name,
                call.arguments,
                truncated_result,
                success,
                outcome.duration_ms as i64,
                tokens_in,
                tokens_out,
                model,
                estimated,
            ],
        ) {
            log::warn!(
                "[agent] log_tool_calls insert tool_call failed: name={} error={}",
                call.name,
                e
            );
        }
    }
}

/// U4：截断字符串到最大字符数（按 char 计，非字节；CJK 友好）。
/// 超长时末尾追加 "..." 标记截断，便于人工识别。
fn truncate_str(s: &str, max_chars: usize) -> String {
    let char_count = s.chars().count();
    if char_count <= max_chars {
        return s.to_string();
    }
    let mut truncated: String = s.chars().take(max_chars).collect();
    truncated.push_str("...");
    truncated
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
    prompt.push_str(
        "除上方「业务知识库」外，你还可以直接读写本地 Markdown 笔记（两套系统相互独立）：\n",
    );
    prompt.push_str("- `search_kb_notes`：搜索笔记内容（flowix CJK bigram 倒排，中文效果好）\n");
    prompt.push_str("- `read_kb_note`：读取某篇笔记的完整 Markdown（参数为笔记 id）\n");
    prompt.push_str("- `list_kb_notes`：列出笔记（可按关键字过滤标题/摘要/标签）\n");
    prompt
        .push_str("- `create_kb_note`：新建一篇笔记（body 可含 Markdown，append-only 最低风险）\n");
    prompt.push_str("- `edit_kb_note`：精确串替换修改笔记（类 Claude Code Edit）。修改前务必先 `read_kb_note` 拿到真实 id 与最新正文，再做精确子串替换；不要凭空重写整篇。\n");
    prompt.push_str("- `delete_kb_note`：删除一篇笔记（破坏性、不可逆）。必须带 `confirm: true` 才会真正删除；调用前务必先 `read_kb_note` 确认目标。\n");
    prompt.push_str("- `rename_kb_note`：重命名一篇笔记（改标题 → 改 .md 文件名，id 不变）。先 `read_kb_note` 确认目标。\n");
    prompt.push_str("- `rename_kb_tag`：按路径式 tag（如 `旅行/泰国`）整棵子树重命名。务必先以 `dry_run: true` 预览将被改写的笔记清单与 tag 映射，确认无误后再以 `dry_run: false` 提交。\n");
    prompt.push_str(
        "注意：不要凭空猜测笔记 id，先用 search_kb_notes / list_kb_notes 拿到真实 id 再操作。\n",
    );
    prompt.push_str("破坏性操作 `delete_kb_note` / `rename_kb_note` / `rename_kb_tag` 现已提供但不可逆，仅当用户在对话中明确要求时才调用，且必须先 `read`/`list`/`search` 确认目标与受影响范围：\n");
    prompt.push_str("- `delete_kb_note` 必须带 `confirm: true` 才会真正删除；\n");
    prompt.push_str("- `rename_kb_tag` 务必先以 `dry_run: true` 预览将被改写的笔记清单与 tag 映射，确认无误后再以 `dry_run: false` 提交。\n");

    // U2：Capability 工具分组说明（借鉴 DeepTutor Capabilities 插件模型）
    prompt.push_str("\n## 工具能力分组（Capability）\n\n");
    prompt.push_str("工具按能力分组，默认场景下破坏性工具（delete/rename_kb_*）不会暴露给你。如需调用破坏性工具：\n");
    prompt.push_str("- 在消息中明确说明删除/重命名/改名意图（如\"帮我删除笔记 X\"），系统会自动暴露相关工具；\n");
    prompt.push_str(
        "- 或使用 `/destructive ` 前缀强制暴露全部工具（如 `/destructive 删除笔记 X`）。\n",
    );
    prompt.push_str("- `/research ` 前缀仅暴露只读笔记工具；`/communication ` 前缀仅暴露业务查询 + 飞书工具。\n");
    prompt.push_str("如需破坏性操作但工具不可见，请明确告知用户改用上述前缀或关键词。\n");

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
        assert!(prompt.contains("破坏性操作"), "应提示破坏性操作护栏");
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
        let config = crate::agent::read_http_config(&state);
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
        let config = crate::agent::read_http_config(&state);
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
        let config = crate::agent::read_http_config(&state);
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
        let config = crate::agent::read_http_config(&state);
        assert!(config.is_none());
    }

    // ── U2: filter_tools_by_capability 测试 ──────────────

    /// 构造测试用 ToolSpec 列表，覆盖 5 类 capability。
    fn sample_tools_for_filter() -> Vec<ToolSpec> {
        use crate::agent::types::capability;
        vec![
            ToolSpec {
                name: "search_kb".into(),
                description: "chat tool".into(),
                parameters: serde_json::json!({}),
                capability: capability::CHAT.into(),
            },
            ToolSpec {
                name: "search_kb_notes".into(),
                description: "research tool".into(),
                parameters: serde_json::json!({}),
                capability: capability::RESEARCH.into(),
            },
            ToolSpec {
                name: "delete_kb_note".into(),
                description: "destructive tool".into(),
                parameters: serde_json::json!({}),
                capability: capability::DESTRUCTIVE.into(),
            },
            ToolSpec {
                name: "feishu_send_message".into(),
                description: "communication tool".into(),
                parameters: serde_json::json!({}),
                capability: capability::COMMUNICATION.into(),
            },
            ToolSpec {
                name: "mcp__fs__read_file".into(),
                description: "mcp tool".into(),
                parameters: serde_json::json!({}),
                capability: capability::MCP.into(),
            },
        ]
    }

    /// U2 Happy path：默认场景（无前缀无关键词）剔除 destructive，保留其余 4 类。
    #[test]
    fn test_filter_tools_default_excludes_destructive() {
        let tools = sample_tools_for_filter();
        let filtered = filter_tools_by_capability(&tools, "列出所有项目");
        let names: Vec<&str> = filtered.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"search_kb"), "chat 应保留");
        assert!(names.contains(&"search_kb_notes"), "research 应保留");
        assert!(
            names.contains(&"feishu_send_message"),
            "communication 应保留"
        );
        assert!(names.contains(&"mcp__fs__read_file"), "mcp 应保留");
        assert!(
            !names.contains(&"delete_kb_note"),
            "destructive 默认应被剔除"
        );
        assert_eq!(
            filtered.len(),
            4,
            "应保留 4 个工具（剔除 1 个 destructive）"
        );
    }

    /// U2 Happy path：`/destructive ` 前缀返回全部工具。
    #[test]
    fn test_filter_tools_destructive_prefix_returns_all() {
        let tools = sample_tools_for_filter();
        let filtered = filter_tools_by_capability(&tools, "/destructive 删除笔记 X");
        assert_eq!(filtered.len(), 5, "/destructive 前缀应返回全部 5 个工具");
        let names: Vec<&str> = filtered.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"delete_kb_note"), "destructive 应被暴露");
    }

    /// U2 Happy path：`/research ` 前缀仅返回 research + chat + mcp。
    #[test]
    fn test_filter_tools_research_prefix() {
        let tools = sample_tools_for_filter();
        let filtered = filter_tools_by_capability(&tools, "/research 搜索量子计算笔记");
        let names: Vec<&str> = filtered.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"search_kb"), "chat 应保留");
        assert!(names.contains(&"search_kb_notes"), "research 应保留");
        assert!(names.contains(&"mcp__fs__read_file"), "mcp 应保留");
        assert!(!names.contains(&"delete_kb_note"), "destructive 应剔除");
        assert!(
            !names.contains(&"feishu_send_message"),
            "communication 应剔除"
        );
        assert_eq!(filtered.len(), 3);
    }

    /// U2 Happy path：`/communication ` 前缀仅返回 chat + communication + mcp。
    #[test]
    fn test_filter_tools_communication_prefix() {
        let tools = sample_tools_for_filter();
        let filtered = filter_tools_by_capability(&tools, "/communication 发送飞书消息");
        let names: Vec<&str> = filtered.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"search_kb"), "chat 应保留");
        assert!(
            names.contains(&"feishu_send_message"),
            "communication 应保留"
        );
        assert!(names.contains(&"mcp__fs__read_file"), "mcp 应保留");
        assert!(!names.contains(&"delete_kb_note"), "destructive 应剔除");
        assert!(!names.contains(&"search_kb_notes"), "research 应剔除");
        assert_eq!(filtered.len(), 3);
    }

    /// U2 Happy path：启发式关键词"删除"命中，追加 destructive。
    #[test]
    fn test_filter_tools_heuristic_keyword_deletes() {
        let tools = sample_tools_for_filter();
        let filtered = filter_tools_by_capability(&tools, "帮我删除旧笔记");
        let names: Vec<&str> = filtered.iter().map(|t| t.name.as_str()).collect();
        assert!(
            names.contains(&"delete_kb_note"),
            "含'删除'关键词应追加 destructive"
        );
        assert_eq!(filtered.len(), 5, "应返回全部 5 个工具");
    }

    /// L1：中文破坏性动词需与知识库宾语同时出现才触发——
    /// "清理桌面图片"（无笔记/任务等宾语）不应暴露破坏性工具。
    #[test]
    fn test_filter_tools_verb_without_object_does_not_trigger() {
        let tools = sample_tools_for_filter();
        for msg in [
            "帮我清理一下桌面图片",
            "删除今天拍的照片",
            "清理一下回收站",
            "把旧短信移除掉",
        ] {
            let filtered = filter_tools_by_capability(&tools, msg);
            assert!(
                !filtered
                    .iter()
                    .any(|t| t.capability == capability::DESTRUCTIVE),
                "不应触发 destructive: {}",
                msg
            );
        }
        // 动词+宾语 → 应触发
        for msg in ["删除旧笔记", "清理一下任务列表", "移除过期的项目记录"] {
            let filtered = filter_tools_by_capability(&tools, msg);
            assert!(
                filtered
                    .iter()
                    .any(|t| t.capability == capability::DESTRUCTIVE),
                "动词+知识库宾语应触发 destructive: {}",
                msg
            );
        }
    }

    /// U2 Happy path：启发式关键词"重命名"命中（中文）。
    #[test]
    fn test_filter_tools_heuristic_keyword_rename_cn() {
        let tools = sample_tools_for_filter();
        let filtered = filter_tools_by_capability(&tools, "把这个笔记重命名一下");
        let names: Vec<&str> = filtered.iter().map(|t| t.name.as_str()).collect();
        assert!(
            names.contains(&"delete_kb_note"),
            "含'重命名'应追加 destructive"
        );
    }

    /// U2 Happy path：启发式关键词"rename"命中（英文，大小写不敏感）。
    #[test]
    fn test_filter_tools_heuristic_keyword_rename_en_case_insensitive() {
        let tools = sample_tools_for_filter();
        let filtered = filter_tools_by_capability(&tools, "Please RENAME this note");
        let names: Vec<&str> = filtered.iter().map(|t| t.name.as_str()).collect();
        assert!(
            names.contains(&"delete_kb_note"),
            "含'RENAME'（大小写不敏感）应追加 destructive"
        );
    }

    /// U2 Edge case：空工具列表输入 → 空输出。
    #[test]
    fn test_filter_tools_empty_input() {
        let filtered = filter_tools_by_capability(&[], "列出项目");
        assert!(filtered.is_empty(), "空输入应返回空输出");
    }

    /// U2 Edge case：空 user_msg → 默认剔除 destructive。
    #[test]
    fn test_filter_tools_empty_user_msg() {
        let tools = sample_tools_for_filter();
        let filtered = filter_tools_by_capability(&tools, "");
        assert_eq!(filtered.len(), 4, "空消息应默认剔除 destructive，保留 4 个");
        assert!(
            !filtered
                .iter()
                .any(|t| t.capability == capability::DESTRUCTIVE),
            "空消息不应触发 destructive"
        );
    }

    /// M4：create_kb_note 应归 RESEARCH（append-only），默认场景下 agent 可新建笔记。
    #[test]
    fn test_create_kb_note_visible_by_default() {
        let tools = crate::agent::tools::builtin_tools();
        let create = tools
            .iter()
            .find(|t| t.name == "create_kb_note")
            .expect("create_kb_note 应已注册");
        assert_eq!(
            create.capability,
            capability::RESEARCH,
            "create_kb_note 不应归 DESTRUCTIVE（append-only 最低风险）"
        );
        // 无破坏性关键词的自然语言（如「记一条笔记」）下工具必须可见
        let filtered = filter_tools_by_capability(&tools, "帮我记一条笔记");
        assert!(
            filtered.iter().any(|t| t.name == "create_kb_note"),
            "默认场景下 agent 应能调用 create_kb_note"
        );
        // 破坏性工具仍被剔除
        assert!(
            !filtered.iter().any(|t| t.name == "delete_kb_note"),
            "delete_kb_note 仍应默认剔除"
        );
    }

    /// U2 Regression：build_system_prompt 新增 capability 说明段不影响现有断言。
    #[test]
    fn test_build_system_prompt_mentions_capability() {
        let prompt = build_system_prompt(&[]);
        assert!(prompt.contains("工具能力分组"), "应包含 capability 说明段");
        assert!(prompt.contains("/destructive"), "应提及 /destructive 前缀");
        assert!(prompt.contains("/research"), "应提及 /research 前缀");
        assert!(
            prompt.contains("/communication"),
            "应提及 /communication 前缀"
        );
        // 原有断言不应被破坏
        assert!(prompt.contains("Personal OS"));
        assert!(prompt.contains("search_kb_notes"));
    }

    // ── U4: log_tool_calls / truncate_str 测试 ─────────

    /// U4：truncate_str 短字符串不截断，长字符串截断到 max_chars + "..."。
    #[test]
    fn test_truncate_str_short_and_long() {
        // 短字符串原样返回
        assert_eq!(truncate_str("hello", 10), "hello");
        assert_eq!(truncate_str("", 10), "");
        // 等长边界：刚好等于 max_chars 不截断
        assert_eq!(truncate_str("abcdef", 6), "abcdef");
        // 超长：截断到 max_chars + "..."
        assert_eq!(truncate_str("abcdefg", 6), "abcdef...");
        // CJK 友好：按字符计，非字节
        let cjk = "你好世界你好世界"; // 8 字符
        assert_eq!(truncate_str(cjk, 4), "你好世界...");
    }

    /// U4 Happy path：有 tool_call 时，每个 tool_call 写一行，共享 llm_call_id 与 usage。
    #[test]
    fn test_log_tool_calls_with_tool_calls() {
        let state = test_state();
        let call1 = crate::agent::types::ToolCall {
            id: "c1".into(),
            name: "search_kb".into(),
            arguments: r#"{"q":"x"}"#.into(),
        };
        let call2 = crate::agent::types::ToolCall {
            id: "c2".into(),
            name: "list_projects".into(),
            arguments: "{}".into(),
        };
        let tool_calls = vec![call1.clone(), call2.clone()];
        let outcomes = vec![
            DispatchOutcome {
                result: Ok(r#"{"success":true}"#.to_string()),
                duration_ms: 15,
            },
            DispatchOutcome {
                result: Err("some error".to_string()),
                duration_ms: 8,
            },
        ];
        let usage = Usage {
            tokens_in: 100,
            tokens_out: 20,
            model: "gpt-4o".to_string(),
            estimated: true,
        };
        let llm_call_id = "llm-uuid-test-1";

        log_tool_calls(
            &state,
            1,
            llm_call_id,
            &tool_calls,
            &outcomes,
            "text",
            Some(&usage),
        );

        let db = state.db.lock().unwrap();
        let count: i64 = db
            .query_row("SELECT COUNT(*) FROM tool_calls_log", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 2, "应写入 2 行（每个 tool_call 一行）");

        // 第一行：search_kb 成功
        let (name1, success1, duration1, tokens_in1): (String, i64, i64, i64) = db
            .query_row(
                "SELECT tool_name, success, duration_ms, tokens_in FROM tool_calls_log \
                 WHERE tool_name='search_kb' ORDER BY created_at DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(name1, "search_kb");
        assert_eq!(success1, 1, "search_kb 应成功");
        assert_eq!(duration1, 15);
        assert_eq!(tokens_in1, 100, "tokens_in 应为 usage 复制值");

        // 第二行：list_projects 失败
        let (name2, success2, duration2): (String, i64, i64) = db
            .query_row(
                "SELECT tool_name, success, duration_ms FROM tool_calls_log \
                 WHERE tool_name='list_projects' ORDER BY created_at DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(name2, "list_projects");
        assert_eq!(success2, 0, "list_projects 应失败");
        assert_eq!(duration2, 8);

        // U5 去重查询：两个 tool_call 共享同一 llm_call_id，DISTINCT 后应只算一次 LLM 用量
        let (total_in, total_out): (i64, i64) = db
            .query_row(
                "SELECT SUM(tokens_in), SUM(tokens_out) FROM \
                 (SELECT DISTINCT llm_call_id, tokens_in, tokens_out FROM tool_calls_log)",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(total_in, 100, "去重后 tokens_in 应为 100（不重复计算）");
        assert_eq!(total_out, 20);

        // 验证 llm_call_id 字段被正确写入
        let llm_ids: Vec<String> = db
            .prepare("SELECT DISTINCT llm_call_id FROM tool_calls_log")
            .unwrap()
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .filter_map(|r| r.ok())
            .collect();
        assert_eq!(llm_ids.len(), 1, "应只有 1 个唯一 llm_call_id");
        assert_eq!(llm_ids[0], llm_call_id);
    }

    /// U4 Happy path：无 tool_call（纯文本响应）时，写一行 tool_name='(text_response)'。
    #[test]
    fn test_log_tool_calls_text_response() {
        let state = test_state();
        let usage = Usage {
            tokens_in: 50,
            tokens_out: 10,
            model: "claude-3-5".to_string(),
            estimated: true,
        };
        let llm_call_id = "llm-uuid-text-resp";

        log_tool_calls(&state, 1, llm_call_id, &[], &[], "final text", Some(&usage));

        let db = state.db.lock().unwrap();
        let (tool_name, duration_ms, tokens_in, success): (String, i64, i64, i64) = db
            .query_row(
                "SELECT tool_name, duration_ms, tokens_in, success FROM tool_calls_log",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(tool_name, TEXT_RESPONSE_TOOL_NAME);
        assert_eq!(duration_ms, 0, "纯文本响应 duration_ms 应为 0");
        assert_eq!(tokens_in, 50);
        assert_eq!(success, 1, "纯文本响应应标记 success=1");
    }

    /// U4 Edge case：usage 为 None 时，tokens_in/tokens_out/model/estimated 全部为默认值。
    /// 此场景对应 ping() 或未来非流式调用路径，不应 panic。
    #[test]
    fn test_log_tool_calls_without_usage() {
        let state = test_state();
        let call = crate::agent::types::ToolCall {
            id: "c1".into(),
            name: "search_kb".into(),
            arguments: "{}".into(),
        };
        let outcomes = vec![DispatchOutcome {
            result: Ok("{}".to_string()),
            duration_ms: 5,
        }];

        log_tool_calls(&state, 1, "llm-no-usage", &[call], &outcomes, "", None);

        let db = state.db.lock().unwrap();
        let (tokens_in, tokens_out, model, estimated): (i64, i64, String, i64) = db
            .query_row(
                "SELECT tokens_in, tokens_out, model, estimated FROM tool_calls_log",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(tokens_in, 0, "usage=None 时 tokens_in 应为 0");
        assert_eq!(tokens_out, 0);
        assert_eq!(model, "");
        assert_eq!(estimated, 0);
    }

    /// U4 Edge case：result 字段超长时被截断到 500 字符 + "..."。
    #[test]
    fn test_log_tool_calls_truncates_long_result() {
        let state = test_state();
        let long_result = "x".repeat(1000);
        let call = crate::agent::types::ToolCall {
            id: "c1".into(),
            name: "search_kb".into(),
            arguments: "{}".into(),
        };
        let outcomes = vec![DispatchOutcome {
            result: Ok(long_result),
            duration_ms: 5,
        }];

        log_tool_calls(&state, 1, "llm-long", &[call], &outcomes, "", None);

        let db = state.db.lock().unwrap();
        let result: String = db
            .query_row("SELECT result FROM tool_calls_log", [], |r| r.get(0))
            .unwrap();
        // 截断到 500 字符 + 3 字符 "..." = 503 字符
        assert_eq!(
            result.chars().count(),
            TOOL_CALL_RESULT_MAX_CHARS + 3,
            "result 应被截断到 {} + '...' 字符",
            TOOL_CALL_RESULT_MAX_CHARS
        );
        assert!(result.ends_with("..."), "截断后应以 '...' 结尾");
    }
}
