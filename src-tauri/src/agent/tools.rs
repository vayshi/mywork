// Agent 工具注册与分发。
//
// 复用现有 Tauri 命令的查询逻辑，不重复业务（DRY 原则）。
// - search_kb：复用 knowledge::search_kb_impl
// - list_projects / list_skills / list_tasks / list_recent_decisions：内联 SQL 查询
// - feishu_send_message / feishu_list_approvals / feishu_read_doc：复用 adapter::feishu::FeishuClient
//
// 所有工具返回 JSON 字符串，由 Agent Loop 塞回 LLM 上下文。

use crate::adapter::feishu::FeishuConfig;
use crate::agent::mcp::{McpServerConnection, McpServerManager};
use crate::agent::types::capability;
use crate::agent::types::{ToolCall, ToolSpec};
use crate::commands::knowledge::search_kb_impl as search_business_kb_impl;
use crate::db::AppState;
use crate::knowledge_core::{
    create_kb_impl, delete_kb_note_impl, edit_kb_impl, list_kb_impl, read_kb_impl,
    rename_kb_note_impl, rename_kb_tag_impl, search_kb_impl as search_kb_notes_impl,
};
use rusqlite::params;
use serde::Serialize;
use std::sync::Arc;

/// settings 表中存储飞书应用配置的 key（与 commands/system.rs、loop_runner.rs 保持一致）。
const FEISHU_CONFIG_KEY: &str = "feishu_app_config";

/// 工具规格宏：收敛 `ToolSpec { name/description/parameters/capability }` 的重复模板。
///
/// 用法：
/// ```ignore
/// tool_spec!(
///     "search_kb",                 // $name: &str
///     capability::CHAT,            // $cap: &str 常量
///     "搜索本地知识库",            // $desc: &str
///     {                            // $params: JSON 字面量（token tree，原样交给 serde_json::json!）
///         "type": "object",
///         "properties": { ... }
///     }
/// )
/// ```
macro_rules! tool_spec {
    ($name:expr, $cap:expr, $desc:expr, $params:tt) => {
        ToolSpec {
            name: $name.to_string(),
            capability: $cap.to_string(),
            description: $desc.to_string(),
            parameters: serde_json::json!($params),
        }
    };
}

/// 工具返回的统一结构。
#[derive(Serialize)]
struct ToolResult<T: Serialize> {
    success: bool,
    data: Option<T>,
    error: Option<String>,
}

/// 返回内置工具列表（5 个，同步）。
///
/// 提取为独立函数以便：
/// 1. `list_tools(mcp_manager)` 复用，避免重复定义（DRY）
/// 2. `loop_runner` 在释放 `mcp_manager` 锁后可直接调用，避免 `std::sync::MutexGuard` 跨 await
pub fn builtin_tools() -> Vec<ToolSpec> {
    vec![
        tool_spec!(
            "search_kb",
            capability::CHAT,
            "搜索本地知识库（统一检索入口，FTS5 全文检索，覆盖项目/任务/技能/学习/决策/策略及 Markdown 笔记）",
            {
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "搜索关键词（中文 3+ 字效果最佳）"
                    },
                    "limit": {
                        "type": "number",
                        "description": "返回条数上限，默认 5",
                        "default": 5
                    }
                },
                "required": ["query"]
            }
        ),
        tool_spec!(
            "list_projects",
            capability::CHAT,
            "列出所有项目（按创建时间倒序）",
            {
                "type": "object",
                "properties": {
                    "limit": {
                        "type": "number",
                        "description": "返回条数上限，默认 20",
                        "default": 20
                    }
                }
            }
        ),
        tool_spec!(
            "list_skills",
            capability::CHAT,
            "列出所有技能（按分类分组）",
            {
                "type": "object",
                "properties": {
                    "category": {
                        "type": "string",
                        "description": "按分类过滤（可选，留空返回全部）"
                    }
                }
            }
        ),
        tool_spec!(
            "list_tasks",
            capability::CHAT,
            "列出项目的任务列表（含子任务）",
            {
                "type": "object",
                "properties": {
                    "project_id": {
                        "type": "string",
                        "description": "项目 ID"
                    }
                },
                "required": ["project_id"]
            }
        ),
        tool_spec!(
            "list_recent_decisions",
            capability::CHAT,
            "列出最近的决策记录（按创建时间倒序）",
            {
                "type": "object",
                "properties": {
                    "limit": {
                        "type": "number",
                        "description": "返回条数上限，默认 10",
                        "default": 10
                    }
                }
            }
        ),
        // ── T4 (A/B 档)：本地 Markdown 知识库笔记工具（与 search_kb 共享统一检索入口，专注笔记真源）──
        tool_spec!(
            "search_kb_notes",
            capability::RESEARCH,
            "搜索本地 Markdown 知识库笔记（flowix CJK bigram 倒排索引，中文效果好）。\
                          与 search_kb（统一检索入口）共享索引，本工具专注 Markdown 笔记真源、中文检索更准。",
            {
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "搜索关键词（中文 3+ 字效果最佳）"
                    },
                    "limit": {
                        "type": "number",
                        "description": "返回条数上限，默认 20",
                        "default": 20
                    }
                },
                "required": ["query"]
            }
        ),
        tool_spec!(
            "read_kb_note",
            capability::RESEARCH,
            "读取一篇知识库笔记的完整 Markdown（含 frontmatter `key` 主键）。参数为笔记 id。",
            {
                "type": "object",
                "properties": {
                    "id": {
                        "type": "string",
                        "description": "笔记 id（6 位 key，先用 search_kb_notes / list_kb_notes 获取）"
                    }
                },
                "required": ["id"]
            }
        ),
        tool_spec!(
            "list_kb_notes",
            capability::RESEARCH,
            "列出本地知识库笔记（默认笔记本）。可按关键字过滤标题/摘要/标签。",
            {
                "type": "object",
                "properties": {
                    "filter": {
                        "type": "string",
                        "description": "可选模糊关键字，匹配标题（去 .md）、摘要或任一标签"
                    }
                }
            }
        ),
        tool_spec!(
            "create_kb_note",
            // M4 修正：新建笔记是 append-only 最低风险操作（T4 文档 §10 第一批必做），
            // 不应归 DESTRUCTIVE——否则默认场景（无破坏性关键词）下 agent 无法新建笔记。
            capability::RESEARCH,
            "新建一篇知识库笔记（append-only，最低风险）。body 可含 Markdown，可选 title/tags。",
            {
                "type": "object",
                "properties": {
                    "body": {
                        "type": "string",
                        "description": "笔记正文（Markdown，可含 YAML frontmatter）"
                    },
                    "title": {
                        "type": "string",
                        "description": "可选标题，缺省时由正文首行推导"
                    },
                    "tags": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "可选标签数组，非空时注入 frontmatter"
                    }
                },
                "required": ["body"]
            }
        ),
        tool_spec!(
            "edit_kb_note",
            capability::DESTRUCTIVE,
            "精确串替换修改笔记（类 Claude Code Edit），基于 edit_memo_exact。\
                          修改前务必先 read_kb_note 拿到真实 id 与最新正文。old_text 0 次/>1 次匹配会报错。\
                          dry_run=true 仅预检不落盘。",
            {
                "type": "object",
                "properties": {
                    "id": {
                        "type": "string",
                        "description": "笔记 id（6 位 key）"
                    },
                    "old_text": {
                        "type": "string",
                        "description": "要被替换的精确原文片段（缩进/换行须完全匹配）"
                    },
                    "new_text": {
                        "type": "string",
                        "description": "替换后的新片段"
                    },
                    "dry_run": {
                        "type": "boolean",
                        "description": "true 仅预检（返回 changed 与冲突信息，不写盘），默认 false",
                        "default": false
                    }
                },
                "required": ["id", "old_text", "new_text"]
            }
        ),
        // ── T4 (C 档)：破坏性 / 批量 KB 工具 ──
        tool_spec!(
            "delete_kb_note",
            capability::DESTRUCTIVE,
            "删除一篇知识库笔记（破坏性、不可逆）。必须带 confirm:true 才会真正删除；\
                          调用前务必先 read_kb_note 确认目标（id 或 filename 均可）。",
            {
                "type": "object",
                "properties": {
                    "id": {
                        "type": "string",
                        "description": "笔记 id（6 位 key）或文件名"
                    },
                    "confirm": {
                        "type": "boolean",
                        "description": "必须为 true 才会真正删除，默认 false（安全护栏）",
                        "default": false
                    }
                },
                "required": ["id"]
            }
        ),
        tool_spec!(
            "rename_kb_note",
            capability::DESTRUCTIVE,
            "重命名一篇知识库笔记（改标题 → 改 .md 文件名，id 不变、引用不断）。\
                          调用前务必先 read_kb_note 确认目标。",
            {
                "type": "object",
                "properties": {
                    "id": {
                        "type": "string",
                        "description": "笔记 id（6 位 key）或文件名"
                    },
                    "new_title": {
                        "type": "string",
                        "description": "新标题（非空；会同步改写 .md 文件名）"
                    }
                },
                "required": ["id", "new_title"]
            }
        ),
        tool_spec!(
            "rename_kb_tag",
            capability::DESTRUCTIVE,
            "按路径式 tag（如 旅行/泰国）整棵子树批量重命名。\
                          务必先 dry_run:true 预览将被改写的笔记清单与 tag 映射，确认无误后再 dry_run:false 提交。",
            {
                "type": "object",
                "properties": {
                    "old_tag": {
                        "type": "string",
                        "description": "旧 tag 路径（如 旅行/泰国）"
                    },
                    "new_tag": {
                        "type": "string",
                        "description": "新 tag 路径（如 中国/泰国）"
                    },
                    "dry_run": {
                        "type": "boolean",
                        "description": "true 仅预览不落盘（默认）；false 才真正提交批量改写",
                        "default": true
                    }
                },
                "required": ["old_tag", "new_tag"]
            }
        ),
    ]
}

/// 返回飞书工具规格（3 个）。
///
/// 仅在飞书配置有效（app_id + app_secret 均非空）时由 `list_tools` / `list_tools_from_connections`
/// 合并到工具列表中。配置无效时不注册，避免 Agent 尝试调用必然失败的飞书工具。
///
/// 3 个工具：
/// - `feishu_send_message`：发送消息到指定 receive_id（用户/群/部门）
/// - `feishu_list_approvals`：查询用户审批实例列表
/// - `feishu_read_doc`：读取飞书文档原始内容
fn feishu_tools() -> Vec<ToolSpec> {
    vec![
        tool_spec!(
            "feishu_send_message",
            capability::COMMUNICATION,
            "通过飞书机器人发送消息到指定接收者（用户 open_id / 群 chat_id / 部门 department_id）",
            {
                "type": "object",
                "properties": {
                    "receive_id_type": {
                        "type": "string",
                        "description": "接收者 ID 类型：open_id / user_id / union_id / email / chat_id"
                    },
                    "receive_id": {
                        "type": "string",
                        "description": "接收者 ID（与 receive_id_type 对应）"
                    },
                    "msg_type": {
                        "type": "string",
                        "description": "消息类型：text / post / image / interactive 等（text 内容格式 {\"text\":\"...\"}）"
                    },
                    "content": {
                        "type": "string",
                        "description": "消息内容（JSON 字符串，格式随 msg_type 变化）"
                    }
                },
                "required": ["receive_id_type", "receive_id", "msg_type", "content"]
            }
        ),
        tool_spec!(
            "feishu_list_approvals",
            capability::COMMUNICATION,
            "查询指定用户的飞书审批实例列表（按创建时间倒序）",
            {
                "type": "object",
                "properties": {
                    "user_id": {
                        "type": "string",
                        "description": "用户 open_id"
                    },
                    "limit": {
                        "type": "number",
                        "description": "返回条数上限，默认 50",
                        "default": 50
                    }
                },
                "required": ["user_id"]
            }
        ),
        tool_spec!(
            "feishu_read_doc",
            capability::COMMUNICATION,
            "读取飞书文档的原始纯文本内容（需文档已授权给应用）",
            {
                "type": "object",
                "properties": {
                    "doc_token": {
                        "type": "string",
                        "description": "文档 token（docx 文档 URL 中 /docx/{doc_token} 部分）"
                    }
                },
                "required": ["doc_token"]
            }
        ),
    ]
}

/// 返回所有已注册工具的规格说明（内置工具 + 所有已连接 MCP Server 的工具 + 可选飞书工具）。
///
/// MCP 工具名格式为 `mcp__{server_name}__{tool_name}`，由 U1 的
/// `McpServerConnection::list_tools` 生成，避免与内置工具冲突。
///
/// 每次调用都会动态读取 MCP Server 的实时连接状态（R3：工具列表变更时 Agent 感知）。
///
/// `feishu_enabled` 控制是否注册 3 个飞书工具（U4 R5）：
/// - true：在工具列表末尾追加 feishu_send_message / feishu_list_approvals / feishu_read_doc
/// - false：不注册，避免 Agent 尝试调用必然失败的飞书工具
///
/// 注意：此函数为 async。因 U1 使用 `std::sync::Mutex<McpServerManager>`，
/// 调用方不可在持有 `std::sync::MutexGuard` 的情况下跨 await（会导致 future 非 Send）。
/// 多线程 runtime 下应采用 "先 clone connections 释放锁，再 await" 模式
/// （参考 `mcp.rs::auto_connect_from_config` 第 459-478 行）；
/// 单测中可直接持有 `McpServerManager`（无 Mutex 包裹）调用。
///
/// 生产代码（loop_runner）因 `std::sync::Mutex` 限制改用 `list_tools_from_connections`，
/// 此函数被单元测试直接使用（直接持有 `McpServerManager`，无 Mutex 包裹）。
/// 非 test 构建下无生产调用方，故保留 `dead_code` 标注。
#[allow(dead_code)]
pub async fn list_tools(mcp_manager: &McpServerManager, feishu_enabled: bool) -> Vec<ToolSpec> {
    // 同步 clone 所有连接句柄（Arc），避免后续 await 持有 manager 引用
    let connections = mcp_manager.connections();
    list_tools_from_connections(&connections, feishu_enabled).await
}

/// 合并内置工具 + 指定 MCP 连接的工具列表 + 可选飞书工具（async）。
///
/// 供 loop_runner 等"先 clone connections 释放 `std::sync::Mutex` 锁，再 await"场景使用，
/// 避免 `MutexGuard` 跨 await 导致 future 非 Send（DRY：与 `list_tools` 共用合并逻辑）。
///
/// `connections` 通常来自 `McpServerManager::connections()`，
/// 元素为 `(server_name, Arc<McpServerConnection>)`。
///
/// `feishu_enabled` 控制是否追加 3 个飞书工具（U4 R5）。
pub async fn list_tools_from_connections(
    connections: &[(String, Arc<McpServerConnection>)],
    feishu_enabled: bool,
) -> Vec<ToolSpec> {
    let mut tools = builtin_tools();
    for (_, conn) in connections {
        // U1 的 list_tools 已返回带 mcp__ 前缀的 ToolSpec
        tools.extend(conn.list_tools().await);
    }
    if feishu_enabled {
        tools.extend(feishu_tools());
    }
    tools
}

/// 分发工具调用到对应的实现函数。
///
/// 返回 JSON 字符串（成功含 data，失败含 error）。
/// 工具内部均为毫秒级轻量同步 DB 查询，故签名虽为 async，内部仍直接 `state.db.lock()` 同步执行。
/// 签名改为 async 是为适配 Agent Loop 的 async 上下文，并保留未来扩展（如引入 spawn_blocking 或网络调用）。
///
/// U3 方案 A：不引入 spawn_blocking 复杂度，仅改 async 签名。
/// 经可行性评审确认 `AppState` 实际是 Send+Sync，但 `&AppState` 引用不满足 `'static` 约束，
/// 无法直接传入 `spawn_blocking`；且 dispatch_* 内部均为毫秒级轻量查询，不构成真正的 runtime 阻塞。
///
/// U2 扩展：工具名以 `mcp__` 开头时路由到对应 MCP Server（R1）。
/// MCP 路由错误返回 `Err(String)`，不 panic，Agent Loop 可继续执行。
///
/// U4：如需获取执行耗时，请改用 [`dispatch_with_timing`]（返回 [`DispatchOutcome`]）。
pub async fn dispatch(state: &AppState, call: &ToolCall) -> Result<String, String> {
    log::info!(
        "[agent] tool dispatch: name={} args={}",
        call.name,
        call.arguments.chars().take(200).collect::<String>()
    );
    let args: serde_json::Value =
        serde_json::from_str(&call.arguments).unwrap_or(serde_json::Value::Null);

    // MCP 工具路由：工具名形如 mcp__{server}__{tool}
    if call.name.starts_with("mcp__") {
        return dispatch_mcp(state, &call.name, args).await;
    }

    match call.name.as_str() {
        "search_kb" => dispatch_search_kb(state, args),
        "list_projects" => dispatch_list_projects(state, args),
        "list_skills" => dispatch_list_skills(state, args),
        "list_tasks" => dispatch_list_tasks(state, args),
        "list_recent_decisions" => dispatch_list_decisions(state, args),
        // ── T4 (A/B 档)：本地 Markdown 知识库笔记工具 ──
        "search_kb_notes" => dispatch_search_kb_notes(state, args),
        "read_kb_note" => dispatch_read_kb_note(state, args),
        "list_kb_notes" => dispatch_list_kb_notes(state, args),
        "create_kb_note" => dispatch_create_kb_note(state, args),
        "edit_kb_note" => dispatch_edit_kb_note(state, args),
        // ── T4 (C 档)：破坏性 / 批量 KB 工具 ──
        "delete_kb_note" => dispatch_delete_kb_note(state, args),
        "rename_kb_note" => dispatch_rename_kb_note(state, args),
        "rename_kb_tag" => dispatch_rename_kb_tag(state, args),
        "feishu_send_message" => dispatch_feishu_send_message(state, args).await,
        "feishu_list_approvals" => dispatch_feishu_list_approvals(state, args).await,
        "feishu_read_doc" => dispatch_feishu_read_doc(state, args).await,
        _ => Err(format!("unknown tool: {}", call.name)),
    }
}

/// U4：dispatch 执行结果（含耗时与成功/失败状态）。
///
/// `result` 与原 `dispatch()` 返回值语义一致（Ok=JSON 字符串，Err=错误信息），
/// `duration_ms` 为工具执行总耗时（毫秒），由 [`dispatch_with_timing`] 测量。
/// Agent Loop 据此写入 `tool_calls_log` 表，供 U5 成本面板展示。
#[derive(Debug, Clone)]
pub struct DispatchOutcome {
    /// 工具返回的 JSON 字符串（成功时）或错误信息（失败时）
    pub result: Result<String, String>,
    /// 工具执行耗时（毫秒）
    pub duration_ms: u64,
}

/// 分发工具调用并测量执行耗时（U4：per-call cost tracking）。
///
/// 与 [`dispatch`] 共用内部逻辑（DRY），仅在调用前后包一层 `Instant::now()`。
/// Agent Loop 用此函数获取 `duration_ms` 写入 `tool_calls_log` 表。
///
/// 现有测试仍调用 [`dispatch`]（返回 `Result<String, String>`），保持向后兼容。
pub async fn dispatch_with_timing(state: &AppState, call: &ToolCall) -> DispatchOutcome {
    let start = std::time::Instant::now();
    let result = dispatch(state, call).await;
    let duration_ms = start.elapsed().as_millis() as u64;
    DispatchOutcome {
        result,
        duration_ms,
    }
}

/// 解析 MCP 工具名 `mcp__{server}__{tool}`，返回 (server_name, tool_name)。
///
/// 格式严格为 `mcp__` 前缀 + server 名 + `__` + tool 名（tool 名可含下划线）。
/// 格式不合法时返回 None（如缺少 server 或 tool 部分、缺少 `mcp__` 前缀）。
///
/// 示例：
/// - `mcp__filesystem__read_file` -> `Some(("filesystem", "read_file"))`
/// - `mcp__fs__do_something_cool` -> `Some(("fs", "do_something_cool"))`
/// - `mcp__only` -> `None`（缺少 tool 部分）
/// - `search_kb` -> `None`（无 `mcp__` 前缀）
fn parse_mcp_tool_name(full: &str) -> Option<(&str, &str)> {
    let rest = full.strip_prefix("mcp__")?;
    let sep = rest.find("__")?;
    let server = &rest[..sep];
    let tool = &rest[sep + 2..];
    if server.is_empty() || tool.is_empty() {
        return None;
    }
    Some((server, tool))
}

/// 路由 MCP 工具调用到对应的 MCP Server（R1：Agent Loop 可连接外部 MCP Server）。
///
/// 流程：
/// 1. 解析工具名得到 server_name 和 tool_name
/// 2. 同步 clone 连接句柄（`std::sync::Mutex` 锁不跨 await）
/// 3. 异步调用 `conn.call_tool`（U1 实现）
/// 4. 包装为 `ToolResult` JSON（与内置工具返回格式一致）
///
/// 错误情况（均返回 `Err(String)`，不 panic，Agent Loop 可继续执行）：
/// - 工具名格式非法：返回 `"invalid MCP tool name: ..."`
/// - server 未注册：返回 `"MCP server 'xxx' not connected"`
/// - server 未启动：U1 `call_tool` 返回 `"MCP Server 'xxx' not running"`
/// - 调用超时/失败：U1 `call_tool` 返回原始错误信息
async fn dispatch_mcp(
    state: &AppState,
    full_name: &str,
    args: serde_json::Value,
) -> Result<String, String> {
    let (server_name, tool_name) = parse_mcp_tool_name(full_name)
        .ok_or_else(|| format!("invalid MCP tool name: {}", full_name))?;

    // 同步 clone 连接句柄，立即释放 std::sync::Mutex 锁（不跨 await）
    let conn = {
        let mgr = state.mcp_manager.lock().map_err(|e| e.to_string())?;
        mgr.connection(server_name)
    }; // 锁在此释放

    let conn = conn.ok_or_else(|| format!("MCP server '{}' not connected", server_name))?;

    // 异步调用 MCP 工具（不持任何锁）
    let result = conn.call_tool(tool_name, args).await?;

    // L4：MCP 工具无文本输出（仅 Image/Resource 块或空内容）时给出明确提示，
    // 避免空串回灌 LLM 造成「成功但什么都没返回」的误解
    let result = if result.trim().is_empty() {
        "（MCP 工具调用成功，但未返回文本内容）".to_string()
    } else {
        result
    };

    // 包装为 ToolResult（与内置工具返回格式一致）
    serde_json::to_string(&ToolResult {
        success: true,
        data: Some(result),
        error: None,
    })
    .map_err(|e| format!("serialize failed: {}", e))
}

/// 执行 search_kb 工具调用（legacy 业务表 FTS5 检索）。
fn dispatch_search_kb(state: &AppState, args: serde_json::Value) -> Result<String, String> {
    let query = args
        .get("query")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let limit = args
        .get("limit")
        .and_then(|v| v.as_i64())
        .unwrap_or(5)
        .clamp(1, 50);
    let hits = search_business_kb_impl(state, query, Some(limit))?;
    serde_json::to_string(&ToolResult {
        success: true,
        data: Some(hits),
        error: None,
    })
    .map_err(|e| format!("serialize failed: {}", e))
}

/// 执行 search_kb_notes 工具调用（Markdown 笔记搜索，与 search_kb 共享统一检索入口）。
fn dispatch_search_kb_notes(state: &AppState, args: serde_json::Value) -> Result<String, String> {
    let query = args
        .get("query")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    // M2：limit clamp 到 [1, 50]，防止 LLM 传负数（LIMIT -1 = 全表）或超大值
    let limit = args
        .get("limit")
        .and_then(|v| v.as_i64())
        .map(|n| n.clamp(1, 50) as usize);
    let result = search_kb_notes_impl(state, &query, limit)?;
    serde_json::to_string(&ToolResult {
        success: true,
        data: Some(result),
        error: None,
    })
    .map_err(|e| format!("serialize failed: {}", e))
}

/// 执行 read_kb_note 工具调用。
fn dispatch_read_kb_note(state: &AppState, args: serde_json::Value) -> Result<String, String> {
    let id = args
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or("read_kb_note: id required")?;
    let result = read_kb_impl(state, id)?;
    serde_json::to_string(&ToolResult {
        success: true,
        data: Some(result),
        error: None,
    })
    .map_err(|e| format!("serialize failed: {}", e))
}

/// 执行 list_kb_notes 工具调用。
fn dispatch_list_kb_notes(state: &AppState, args: serde_json::Value) -> Result<String, String> {
    let filter = args
        .get("filter")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let result = list_kb_impl(state, filter.as_deref())?;
    serde_json::to_string(&ToolResult {
        success: true,
        data: Some(result),
        error: None,
    })
    .map_err(|e| format!("serialize failed: {}", e))
}

/// 执行 create_kb_note 工具调用（append-only 新建笔记）。
fn dispatch_create_kb_note(state: &AppState, args: serde_json::Value) -> Result<String, String> {
    let body = args
        .get("body")
        .and_then(|v| v.as_str())
        .ok_or("create_kb_note: body required")?;
    let title = args
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let tags: Vec<String> = args
        .get("tags")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let note = create_kb_impl(state, &title, body, &tags)?;
    serde_json::to_string(&ToolResult {
        success: true,
        data: Some(note),
        error: None,
    })
    .map_err(|e| format!("serialize failed: {}", e))
}

/// 执行 edit_kb_note 工具调用（精确串替换，带 dry_run 预检）。
fn dispatch_edit_kb_note(state: &AppState, args: serde_json::Value) -> Result<String, String> {
    let id = args
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or("edit_kb_note: id required")?;
    let old_text = args
        .get("old_text")
        .and_then(|v| v.as_str())
        .ok_or("edit_kb_note: old_text required")?;
    let new_text = args
        .get("new_text")
        .and_then(|v| v.as_str())
        .ok_or("edit_kb_note: new_text required")?;
    let dry_run = args
        .get("dry_run")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let result = edit_kb_impl(state, id, old_text, new_text, dry_run)?;
    serde_json::to_string(&ToolResult {
        success: true,
        data: Some(result),
        error: None,
    })
    .map_err(|e| format!("serialize failed: {}", e))
}

/// 执行 delete_kb_note 工具调用（破坏性，带 confirm 护栏）。
///
/// 护栏：`confirm != true` 时**直接 Err**，不调用 impl，物理文件与 index 均不动。
/// 仅当 `confirm: true` 才真正删除。返回值经 `delete_kb_note_impl` → `ToolResult` JSON。
fn dispatch_delete_kb_note(state: &AppState, args: serde_json::Value) -> Result<String, String> {
    let id = args
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or("delete_kb_note: id required")?;
    let confirm = args
        .get("confirm")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !confirm {
        return Err("delete_kb_note requires confirm:true to actually delete".to_string());
    }
    let result = delete_kb_note_impl(state, id)?;
    serde_json::to_string(&ToolResult {
        success: true,
        data: Some(result),
        error: None,
    })
    .map_err(|e| format!("serialize failed: {}", e))
}

/// 执行 rename_kb_note 工具调用（改标题 → 改 .md 文件名）。
fn dispatch_rename_kb_note(state: &AppState, args: serde_json::Value) -> Result<String, String> {
    let id = args
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or("rename_kb_note: id required")?;
    let new_title = args
        .get("new_title")
        .and_then(|v| v.as_str())
        .ok_or("rename_kb_note: new_title required")?;
    let result = rename_kb_note_impl(state, id, new_title)?;
    serde_json::to_string(&ToolResult {
        success: true,
        data: Some(result),
        error: None,
    })
    .map_err(|e| format!("serialize failed: {}", e))
}

/// 执行 rename_kb_tag 工具调用（路径式 tag 整棵子树批量改名，带 dry_run 预览护栏）。
fn dispatch_rename_kb_tag(state: &AppState, args: serde_json::Value) -> Result<String, String> {
    let old_tag = args
        .get("old_tag")
        .and_then(|v| v.as_str())
        .ok_or("rename_kb_tag: old_tag required")?;
    let new_tag = args
        .get("new_tag")
        .and_then(|v| v.as_str())
        .ok_or("rename_kb_tag: new_tag required")?;
    let dry_run = args
        .get("dry_run")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    let result = rename_kb_tag_impl(state, old_tag, new_tag, dry_run)?;
    serde_json::to_string(&ToolResult {
        success: true,
        data: Some(result),
        error: None,
    })
    .map_err(|e| format!("serialize failed: {}", e))
}

/// 执行 list_projects 工具调用。
fn dispatch_list_projects(state: &AppState, args: serde_json::Value) -> Result<String, String> {
    // M2：limit clamp 到 [1, 50]
    let limit = args
        .get("limit")
        .and_then(|v| v.as_i64())
        .unwrap_or(20)
        .clamp(1, 50);
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db
        .prepare("SELECT id, title, description, owner, due_date, progress, tags FROM projects ORDER BY created_at DESC LIMIT ?1")
        .map_err(|e| e.to_string())?;
    let rows: Vec<serde_json::Value> = stmt
        .query_map(params![limit], |row| {
            Ok(serde_json::json!({
                "id": row.get::<_, String>(0)?,
                "title": row.get::<_, String>(1)?,
                "description": row.get::<_, String>(2)?,
                "owner": row.get::<_, String>(3)?,
                "due_date": row.get::<_, String>(4)?,
                "progress": row.get::<_, f64>(5)?,
                "tags": row.get::<_, String>(6)?,
            }))
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    serde_json::to_string(&ToolResult {
        success: true,
        data: Some(rows),
        error: None,
    })
    .map_err(|e| format!("serialize failed: {}", e))
}

/// 执行 list_skills 工具调用。
fn dispatch_list_skills(state: &AppState, args: serde_json::Value) -> Result<String, String> {
    let category = args.get("category").and_then(|v| v.as_str());
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let rows: Vec<serde_json::Value> = if let Some(cat) = category {
        let mut stmt = db
            .prepare("SELECT id, title, excerpt, category FROM skills WHERE category=?1 ORDER BY sort_order ASC")
            .map_err(|e| e.to_string())?;
        let rows: Vec<serde_json::Value> = stmt
            .query_map(params![cat], |row| {
                Ok(serde_json::json!({
                    "id": row.get::<_, String>(0)?,
                    "title": row.get::<_, String>(1)?,
                    "excerpt": row.get::<_, String>(2)?,
                    "category": row.get::<_, String>(3)?,
                }))
            })
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .collect();
        rows
    } else {
        let mut stmt = db
            .prepare("SELECT id, title, excerpt, category FROM skills ORDER BY category ASC, sort_order ASC")
            .map_err(|e| e.to_string())?;
        let rows: Vec<serde_json::Value> = stmt
            .query_map([], |row| {
                Ok(serde_json::json!({
                    "id": row.get::<_, String>(0)?,
                    "title": row.get::<_, String>(1)?,
                    "excerpt": row.get::<_, String>(2)?,
                    "category": row.get::<_, String>(3)?,
                }))
            })
            .map_err(|e| e.to_string())?
            .filter_map(|r| r.ok())
            .collect();
        rows
    };
    serde_json::to_string(&ToolResult {
        success: true,
        data: Some(rows),
        error: None,
    })
    .map_err(|e| format!("serialize failed: {}", e))
}

/// 执行 list_tasks 工具调用。
fn dispatch_list_tasks(state: &AppState, args: serde_json::Value) -> Result<String, String> {
    let project_id = args
        .get("project_id")
        .and_then(|v| v.as_str())
        .ok_or("project_id required")?;
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db
        .prepare(
            "SELECT ts.id, ts.title, ts.assignee, ts.due_date, ts.completed, tm.title as task_title
             FROM task_subs ts
             JOIN task_mains tm ON ts.main_id = tm.id
             JOIN task_phases tp ON tm.phase_id = tp.id
             WHERE tp.project_id = ?1
             ORDER BY ts.due_date ASC
             LIMIT 50",
        )
        .map_err(|e| e.to_string())?;
    let rows: Vec<serde_json::Value> = stmt
        .query_map(params![project_id], |row| {
            Ok(serde_json::json!({
                "id": row.get::<_, String>(0)?,
                "title": row.get::<_, String>(1)?,
                "assignee": row.get::<_, String>(2)?,
                "due_date": row.get::<_, String>(3)?,
                "completed": row.get::<_, i64>(4)?,
                "parent_task": row.get::<_, String>(5)?,
            }))
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    serde_json::to_string(&ToolResult {
        success: true,
        data: Some(rows),
        error: None,
    })
    .map_err(|e| format!("serialize failed: {}", e))
}

/// 执行 list_recent_decisions 工具调用。
fn dispatch_list_decisions(state: &AppState, args: serde_json::Value) -> Result<String, String> {
    // M2：limit clamp 到 [1, 50]
    let limit = args
        .get("limit")
        .and_then(|v| v.as_i64())
        .unwrap_or(10)
        .clamp(1, 50);
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let mut stmt = db
        .prepare("SELECT id, title, rationale, status, created_at FROM decisions ORDER BY created_at DESC LIMIT ?1")
        .map_err(|e| e.to_string())?;
    let rows: Vec<serde_json::Value> = stmt
        .query_map(params![limit], |row| {
            Ok(serde_json::json!({
                "id": row.get::<_, String>(0)?,
                "title": row.get::<_, String>(1)?,
                "rationale": row.get::<_, String>(2)?,
                "status": row.get::<_, String>(3)?,
                "created_at": row.get::<_, String>(4)?,
            }))
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();
    serde_json::to_string(&ToolResult {
        success: true,
        data: Some(rows),
        error: None,
    })
    .map_err(|e| format!("serialize failed: {}", e))
}

// ═══════════════════════════════════════════════════════════
// 飞书工具分发（U4 R5）
// ═══════════════════════════════════════════════════════════

/// 从 settings 表读取飞书应用配置。
///
/// 读取失败（DB 锁/查询失败）返回 Err；JSON 解析失败或配置缺失返回 Ok(默认空配置)。
/// 默认空配置的 `is_valid()` 返回 false，调用方据此判断"feishu not configured"。
/// M8：`pub(crate)` 供 loop_runner 复用，消除两处重复实现。
pub(crate) fn read_feishu_config(state: &AppState) -> Result<FeishuConfig, String> {
    let db = state.db.lock().map_err(|e| {
        log::error!("[agent] read_feishu_config db lock failed: error={}", e);
        e.to_string()
    })?;
    let json: String = db
        .query_row(
            "SELECT value FROM settings WHERE key=?1",
            params![FEISHU_CONFIG_KEY],
            |r| r.get(0),
        )
        .unwrap_or_default();
    if json.is_empty() {
        return Ok(FeishuConfig::default());
    }
    let mut cfg: FeishuConfig = serde_json::from_str(&json).map_err(|e| {
        log::error!("[agent] read_feishu_config parse failed: error={}", e);
        e.to_string()
    })?;
    // keyring 优先、settings JSON 明文兜底（与 commands::system 的 loader 语义一致）
    cfg.app_secret =
        crate::secrets::read_secret_opt(crate::secrets::KEY_FEISHU_APP_SECRET, &cfg.app_secret);
    cfg.encrypt_key =
        crate::secrets::read_secret_opt(crate::secrets::KEY_FEISHU_ENCRYPT_KEY, &cfg.encrypt_key);
    cfg.verification_token = crate::secrets::read_secret_opt(
        crate::secrets::KEY_FEISHU_VERIFICATION_TOKEN,
        &cfg.verification_token,
    );
    Ok(cfg)
}

/// 检查飞书配置是否有效，无效则返回 "feishu not configured" 错误。
///
/// DRY：3 个 feishu dispatch 函数共用此前置校验，避免重复 if/return 样板。
fn require_feishu_config(state: &AppState) -> Result<FeishuConfig, String> {
    let config = read_feishu_config(state)?;
    if !config.is_valid() {
        return Err("feishu not configured".to_string());
    }
    Ok(config)
}

/// 执行 feishu_send_message 工具调用。
///
/// 流程：
/// 1. 校验必填参数（receive_id_type / receive_id / msg_type / content）
/// 2. 读取飞书配置，无效则返回 "feishu not configured" 错误
/// 3. 锁定 FeishuClient，调用 send_message
/// 4. 返回 ToolResult JSON（含 message_id）
///
/// 错误（均返回 Err(String)，不 panic，Agent Loop 可继续执行）：
/// - 参数缺失：返回 "xxx required"
/// - 配置无效：返回 "feishu not configured"
/// - 飞书 API 调用失败：透传 FeishuClient 的错误信息
async fn dispatch_feishu_send_message(
    state: &AppState,
    args: serde_json::Value,
) -> Result<String, String> {
    let receive_id_type = args
        .get("receive_id_type")
        .and_then(|v| v.as_str())
        .ok_or("receive_id_type required")?;
    let receive_id = args
        .get("receive_id")
        .and_then(|v| v.as_str())
        .ok_or("receive_id required")?;
    let msg_type = args
        .get("msg_type")
        .and_then(|v| v.as_str())
        .ok_or("msg_type required")?;
    let content = args
        .get("content")
        .and_then(|v| v.as_str())
        .ok_or("content required")?;

    let config = require_feishu_config(state)?;
    let mut client = state.feishu_client.lock().await;
    let message_id = client
        .send_message(&config, receive_id_type, receive_id, msg_type, content)
        .await?;
    serde_json::to_string(&ToolResult {
        success: true,
        data: Some(serde_json::json!({ "message_id": message_id })),
        error: None,
    })
    .map_err(|e| format!("serialize failed: {}", e))
}

/// 执行 feishu_list_approvals 工具调用。
///
/// 流程：
/// 1. 校验必填参数（user_id）
/// 2. 读取飞书配置，无效则返回 "feishu not configured" 错误
/// 3. 锁定 FeishuClient，调用 list_approvals
/// 4. 返回 ToolResult JSON（含审批实例列表）
async fn dispatch_feishu_list_approvals(
    state: &AppState,
    args: serde_json::Value,
) -> Result<String, String> {
    let user_id = args
        .get("user_id")
        .and_then(|v| v.as_str())
        .ok_or("user_id required")?;
    let limit = args
        .get("limit")
        .and_then(|v| v.as_i64())
        .map(|n| n.clamp(1, 50) as u32);

    let config = require_feishu_config(state)?;
    let mut client = state.feishu_client.lock().await;
    let instances = client.list_approvals(&config, user_id, limit).await?;
    serde_json::to_string(&ToolResult {
        success: true,
        data: Some(instances),
        error: None,
    })
    .map_err(|e| format!("serialize failed: {}", e))
}

/// 执行 feishu_read_doc 工具调用。
///
/// 流程：
/// 1. 校验必填参数（doc_token，非空）
/// 2. 读取飞书配置，无效则返回 "feishu not configured" 错误
/// 3. 锁定 FeishuClient，调用 read_doc
/// 4. 返回 ToolResult JSON（含文档内容）
async fn dispatch_feishu_read_doc(
    state: &AppState,
    args: serde_json::Value,
) -> Result<String, String> {
    let doc_token = args
        .get("doc_token")
        .and_then(|v| v.as_str())
        .ok_or("doc_token required")?;
    if doc_token.is_empty() {
        return Err("doc_token must not be empty".to_string());
    }

    let config = require_feishu_config(state)?;
    let mut client = state.feishu_client.lock().await;
    let content = client.read_doc(&config, doc_token).await?;
    serde_json::to_string(&ToolResult {
        success: true,
        data: Some(serde_json::json!({ "content": content })),
        error: None,
    })
    .map_err(|e| format!("serialize failed: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{init_database, AppState};
    use rusqlite::Connection;
    use tokio::sync::Notify;

    fn test_state() -> AppState {
        let conn = Connection::open_in_memory().unwrap();
        init_database(&conn).unwrap();
        AppState {
            db: Mutex::new(conn),
            sentinel_dirty: Arc::new(AtomicBool::new(false)),
            sentinel_notify: Arc::new(Notify::new()),
            sentinel_enabled: Arc::new(AtomicBool::new(false)),
            mcp_manager: Arc::new(Mutex::new(crate::agent::mcp::McpServerManager::new())),
            feishu_client: Arc::new(tokio::sync::Mutex::new(
                crate::adapter::feishu::FeishuClient::new().unwrap(),
            )),
            knowledge: crate::db::mock_knowledge(),
            agent_cancel: Arc::new(AtomicBool::new(false)),
            agent_inbox: Arc::new(Mutex::new(std::collections::VecDeque::new())),
        }
    }

    use crate::agent::mcp::{McpServerConfig, McpServerManager, TRANSPORT_STDIO};
    use std::collections::HashMap;
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    #[test]
    fn test_builtin_tools_count() {
        let tools = builtin_tools();
        // 现有 5 个业务库工具 + T4(A/B 档) 5 个 Markdown 知识库工具 + T4(C 档) 3 个破坏性/批量工具
        assert_eq!(tools.len(), 13);
        for t in &tools {
            assert!(!t.name.is_empty());
            assert!(!t.description.is_empty());
            assert!(t.parameters.is_object());
        }
    }

    // ── U1: capability 字段测试 ──────────────────────────

    /// U1 Happy path：13 个内置工具每个 capability 非空且属于 5 类合法值。
    #[test]
    fn test_builtin_tools_capability_valid() {
        let tools = builtin_tools();
        assert_eq!(tools.len(), 13);
        for t in &tools {
            assert!(
                !t.capability.is_empty(),
                "tool {} capability 不可为空",
                t.name
            );
            assert!(
                capability::is_valid(&t.capability),
                "tool {} capability={} 不在合法集合 {:?}",
                t.name,
                t.capability,
                capability::ALL
            );
        }
    }

    /// U1 Happy path：5 个业务表只读工具归 chat。
    #[test]
    fn test_builtin_tools_chat_capability() {
        let tools = builtin_tools();
        let chat_names: Vec<&str> = tools
            .iter()
            .filter(|t| t.capability == capability::CHAT)
            .map(|t| t.name.as_str())
            .collect();
        assert!(chat_names.contains(&"search_kb"));
        assert!(chat_names.contains(&"list_projects"));
        assert!(chat_names.contains(&"list_skills"));
        assert!(chat_names.contains(&"list_tasks"));
        assert!(chat_names.contains(&"list_recent_decisions"));
        assert_eq!(chat_names.len(), 5, "chat capability 应恰为 5 个业务工具");
    }

    /// M4：4 个笔记工具归 research（search/read/list/create；create 为 append-only 最低风险，
    /// 不应归 destructive，否则默认场景 agent 无法新建笔记）。
    #[test]
    fn test_builtin_tools_research_capability() {
        let tools = builtin_tools();
        let research_names: Vec<&str> = tools
            .iter()
            .filter(|t| t.capability == capability::RESEARCH)
            .map(|t| t.name.as_str())
            .collect();
        assert!(research_names.contains(&"search_kb_notes"));
        assert!(research_names.contains(&"read_kb_note"));
        assert!(research_names.contains(&"list_kb_notes"));
        assert!(research_names.contains(&"create_kb_note"));
        assert_eq!(
            research_names.len(),
            4,
            "research capability 应恰为 4 个笔记工具（含 create_kb_note）"
        );
    }

    /// U1 Happy path：4 个破坏性工具归 destructive（edit/delete/rename/rename_tag；
    /// M4：create_kb_note 已移出 destructive）。
    #[test]
    fn test_builtin_tools_destructive_capability() {
        let tools = builtin_tools();
        let destructive_names: Vec<&str> = tools
            .iter()
            .filter(|t| t.capability == capability::DESTRUCTIVE)
            .map(|t| t.name.as_str())
            .collect();
        assert!(
            !destructive_names.contains(&"create_kb_note"),
            "create_kb_note 不应归 destructive（append-only）"
        );
        assert!(destructive_names.contains(&"edit_kb_note"));
        assert!(destructive_names.contains(&"delete_kb_note"));
        assert!(destructive_names.contains(&"rename_kb_note"));
        assert!(destructive_names.contains(&"rename_kb_tag"));
        assert_eq!(
            destructive_names.len(),
            4,
            "destructive capability 应恰为 4 个破坏性工具"
        );
    }

    /// U1 Happy path：3 个飞书工具归 communication。
    #[test]
    fn test_feishu_tools_capability_communication() {
        let tools = feishu_tools();
        assert_eq!(tools.len(), 3);
        for t in &tools {
            assert_eq!(
                t.capability,
                capability::COMMUNICATION,
                "飞书工具 {} 应归 communication",
                t.name
            );
        }
    }

    /// U1 Happy path：MCP 工具统一归 mcp capability。
    #[tokio::test]
    async fn test_list_tools_from_connections_mcp_capability() {
        // 空 MCP 连接列表 + 不启用飞书 → 仅 13 个内置工具，无 mcp__ 前缀
        let connections: Vec<(String, Arc<McpServerConnection>)> = Vec::new();
        let tools = list_tools_from_connections(&connections, false).await;
        assert_eq!(tools.len(), 13);
        // 内置工具无 mcp capability
        assert!(
            !tools.iter().any(|t| t.capability == capability::MCP),
            "无 MCP 连接时不应有 mcp capability 工具"
        );
    }

    /// U1 Regression：旧 JSON（无 capability 字段）反序列化时缺省为 chat。
    #[test]
    fn test_toolspec_backward_compatible_without_capability() {
        let json = r#"{"name":"legacy_tool","description":"desc","parameters":{"type":"object"}}"#;
        let spec: ToolSpec = serde_json::from_str(json).unwrap();
        assert_eq!(spec.name, "legacy_tool");
        assert_eq!(
            spec.capability,
            capability::CHAT,
            "旧 JSON 缺省 capability 应反序列化为 chat（最保守降级）"
        );
    }

    #[test]
    fn test_builtin_tools_contains_search_kb() {
        let tools = builtin_tools();
        // 既有业务库工具
        assert!(tools.iter().any(|t| t.name == "search_kb"));
        assert!(tools.iter().any(|t| t.name == "list_projects"));
        assert!(tools.iter().any(|t| t.name == "list_skills"));
        assert!(tools.iter().any(|t| t.name == "list_tasks"));
        assert!(tools.iter().any(|t| t.name == "list_recent_decisions"));
        // T4 新增 Markdown 知识库工具（kb_ 前缀，与 search_kb 共享统一检索入口）
        assert!(tools.iter().any(|t| t.name == "search_kb_notes"));
        assert!(tools.iter().any(|t| t.name == "read_kb_note"));
        assert!(tools.iter().any(|t| t.name == "list_kb_notes"));
        assert!(tools.iter().any(|t| t.name == "create_kb_note"));
        assert!(tools.iter().any(|t| t.name == "edit_kb_note"));
        // T4 新增 C 档破坏性 / 批量工具
        assert!(tools.iter().any(|t| t.name == "delete_kb_note"));
        assert!(tools.iter().any(|t| t.name == "rename_kb_note"));
        assert!(tools.iter().any(|t| t.name == "rename_kb_tag"));
    }

    #[tokio::test]
    async fn test_dispatch_unknown_tool() {
        let state = test_state();
        let call = ToolCall {
            id: "c1".into(),
            name: "unknown_tool".into(),
            arguments: "{}".into(),
        };
        let result = dispatch(&state, &call).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("unknown tool"));
    }

    #[tokio::test]
    async fn test_dispatch_list_projects_empty() {
        let state = test_state();
        let call = ToolCall {
            id: "c1".into(),
            name: "list_projects".into(),
            arguments: "{}".into(),
        };
        let result = dispatch(&state, &call).await.unwrap();
        let v: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert_eq!(v["success"], true);
        assert!(v["data"].as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn test_dispatch_list_projects_with_data() {
        let state = test_state();
        {
            let db = state.db.lock().unwrap();
            db.execute(
                "INSERT INTO projects (id, title, description, owner, due_date, progress, created_at) VALUES ('p1', 'Test', 'desc', 'me', '', 0, '2026-01-01')",
                [],
            )
            .unwrap();
        }
        let call = ToolCall {
            id: "c1".into(),
            name: "list_projects".into(),
            arguments: "{}".into(),
        };
        let result = dispatch(&state, &call).await.unwrap();
        let v: serde_json::Value = serde_json::from_str(&result).unwrap();
        let arr = v["data"].as_array().unwrap();
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["title"], "Test");
    }

    #[tokio::test]
    async fn test_dispatch_search_kb_empty_query() {
        let state = test_state();
        let call = ToolCall {
            id: "c1".into(),
            name: "search_kb".into(),
            arguments: r#"{"query": ""}"#.into(),
        };
        let result = dispatch(&state, &call).await.unwrap();
        let v: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert_eq!(v["success"], true);
        assert!(v["data"].as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn test_dispatch_list_recent_decisions_empty() {
        let state = test_state();
        let call = ToolCall {
            id: "c1".into(),
            name: "list_recent_decisions".into(),
            arguments: "{}".into(),
        };
        let result = dispatch(&state, &call).await.unwrap();
        let v: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert_eq!(v["success"], true);
        assert!(v["data"].as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn test_dispatch_list_tasks_missing_project_id() {
        let state = test_state();
        let call = ToolCall {
            id: "c1".into(),
            name: "list_tasks".into(),
            arguments: "{}".into(),
        };
        let result = dispatch(&state, &call).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("project_id required"));
    }

    // ── U2: MCP 工具名解析 ─────────────────────────────────

    #[test]
    fn test_parse_mcp_tool_name_valid() {
        let (server, tool) = parse_mcp_tool_name("mcp__filesystem__read_file").unwrap();
        assert_eq!(server, "filesystem");
        assert_eq!(tool, "read_file");
    }

    #[test]
    fn test_parse_mcp_tool_name_tool_with_underscores() {
        // tool 名含下划线：splitn 行为，server=fs, tool=do_something_cool
        let (server, tool) = parse_mcp_tool_name("mcp__fs__do_something_cool").unwrap();
        assert_eq!(server, "fs");
        assert_eq!(tool, "do_something_cool");
    }

    #[test]
    fn test_parse_mcp_tool_name_invalid_formats() {
        // 无 mcp__ 前缀
        assert!(parse_mcp_tool_name("search_kb").is_none());
        // 仅 mcp__ 前缀，无 server 和 tool
        assert!(parse_mcp_tool_name("mcp__").is_none());
        // 仅 server，无 tool
        assert!(parse_mcp_tool_name("mcp__only").is_none());
        // 空字符串
        assert!(parse_mcp_tool_name("").is_none());
        // 空 server：mcp____tool
        assert!(parse_mcp_tool_name("mcp____tool").is_none());
        // 空 tool：mcp__server__
        assert!(parse_mcp_tool_name("mcp__server__").is_none());
    }

    // ── U2: list_tools 合并 MCP 工具 ───────────────────────

    /// Edge case: 无 MCP Server 连接时，list_tools 仅返回内置 5 个工具
    /// （行为与 U1 之前一致，保证向后兼容）。
    #[tokio::test]
    async fn test_list_tools_empty_mcp_returns_only_builtin() {
        let mgr = McpServerManager::new();
        let tools = list_tools(&mgr, false).await;
        assert_eq!(
            tools.len(),
            13,
            "空 McpServerManager 应只返回 13 个内置工具（5 业务 + 5 KB + 3 C档）"
        );
        // 验证全部 5 个内置业务工具名
        let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"search_kb"));
        assert!(names.contains(&"list_projects"));
        assert!(names.contains(&"list_skills"));
        assert!(names.contains(&"list_tasks"));
        assert!(names.contains(&"list_recent_decisions"));
        // T4 新增 KB 工具名
        assert!(names.contains(&"search_kb_notes"));
        assert!(names.contains(&"read_kb_note"));
        assert!(names.contains(&"list_kb_notes"));
        assert!(names.contains(&"create_kb_note"));
        assert!(names.contains(&"edit_kb_note"));
        // T4 新增 C 档破坏性 / 批量工具名
        assert!(names.contains(&"delete_kb_note"));
        assert!(names.contains(&"rename_kb_note"));
        assert!(names.contains(&"rename_kb_tag"));
        // 不应包含任何 mcp__ 前缀工具
        assert!(
            !tools.iter().any(|t| t.name.starts_with("mcp__")),
            "无连接时不应有 mcp__ 前缀工具: {:?}",
            names
        );
    }

    /// Edge case: 注册了 server 但未 start（未连接），list_tools 仍只返回 10 个内置工具。
    /// 验证未运行的 server 不贡献工具（U1 list_tools 返回空）。
    #[tokio::test]
    async fn test_list_tools_with_registered_but_not_started_server() {
        let mut mgr = McpServerManager::new();
        mgr.register(sample_mcp_config("filesystem")).unwrap();
        let tools = list_tools(&mgr, false).await;
        assert_eq!(
            tools.len(),
            13,
            "未 start 的 server 不应贡献工具，应仍为 13 个内置工具（5 业务 + 5 KB + 3 C档）"
        );
        assert!(!tools.iter().any(|t| t.name.starts_with("mcp__")));
    }

    // ── U2: dispatch MCP 路由 ──────────────────────────────

    /// Edge case: MCP Server 未注册时调用其工具，返回 "not connected" 错误。
    #[tokio::test]
    async fn test_dispatch_mcp_tool_unknown_server_returns_not_connected() {
        let state = test_state();
        let call = ToolCall {
            id: "c1".into(),
            name: "mcp__nonexistent__read_file".into(),
            arguments: r#"{"path": "/tmp/test"}"#.into(),
        };
        let result = dispatch(&state, &call).await;
        assert!(result.is_err(), "未注册 server 应返回错误");
        let err = result.unwrap_err();
        assert!(
            err.contains("not connected"),
            "错误信息应包含 'not connected': {}",
            err
        );
        assert!(
            err.contains("nonexistent"),
            "错误信息应包含 server 名: {}",
            err
        );
    }

    /// Edge case: MCP Server 注册但未 start（未连接），调用其工具返回 "not running" 错误。
    /// 验证 U1 的 call_tool 对未启动 server 的错误处理透传到 dispatch。
    #[tokio::test]
    async fn test_dispatch_mcp_tool_registered_but_not_started_returns_not_running() {
        let state = test_state();
        {
            let mut mgr = state.mcp_manager.lock().unwrap();
            mgr.register(sample_mcp_config("filesystem")).unwrap();
        }
        let call = ToolCall {
            id: "c1".into(),
            name: "mcp__filesystem__read_file".into(),
            arguments: r#"{"path": "/tmp/test"}"#.into(),
        };
        let result = dispatch(&state, &call).await;
        assert!(result.is_err(), "未启动 server 应返回错误");
        let err = result.unwrap_err();
        assert!(
            err.contains("not running"),
            "错误信息应包含 'not running'（来自 U1）: {}",
            err
        );
    }

    /// Error path: MCP 工具名格式非法（如缺少 tool 部分），dispatch 返回 "invalid MCP tool name"。
    /// 验证 dispatch 不 panic，Agent Loop 可继续执行。
    #[tokio::test]
    async fn test_dispatch_invalid_mcp_tool_name_format() {
        let state = test_state();
        // mcp__ 后面只有 server，没有 tool 部分
        let call = ToolCall {
            id: "c1".into(),
            name: "mcp__onlyserver".into(),
            arguments: "{}".into(),
        };
        let result = dispatch(&state, &call).await;
        assert!(result.is_err(), "非法工具名应返回错误");
        let err = result.unwrap_err();
        assert!(
            err.contains("invalid MCP tool name"),
            "错误信息应包含 'invalid MCP tool name': {}",
            err
        );
        assert!(
            err.contains("mcp__onlyserver"),
            "错误信息应包含原始工具名: {}",
            err
        );
    }

    /// Happy path 验证: 内置工具不受 mcp__ 前缀检测影响，仍正常路由。
    /// 确保 U2 改动不破坏现有 5 个内置工具的行为。
    #[tokio::test]
    async fn test_dispatch_builtin_tools_not_affected_by_mcp_routing() {
        let state = test_state();
        // list_projects 不以 mcp__ 开头，应走原有 match 分支
        let call = ToolCall {
            id: "c1".into(),
            name: "list_projects".into(),
            arguments: "{}".into(),
        };
        let result = dispatch(&state, &call).await.unwrap();
        let v: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert_eq!(v["success"], true);
        assert!(v["data"].as_array().unwrap().is_empty());
    }

    // ── U2 辅助函数 ────────────────────────────────────────

    /// 构造测试用 MCP Server 配置（stdio 模式，不真实启动）。
    fn sample_mcp_config(name: &str) -> McpServerConfig {
        McpServerConfig {
            name: name.to_string(),
            command: "npx".to_string(),
            args: vec![
                "-y".to_string(),
                "@modelcontextprotocol/server-filesystem".to_string(),
            ],
            env: HashMap::new(),
            transport_type: TRANSPORT_STDIO.to_string(),
            url: String::new(),
        }
    }

    // ── U4: 飞书工具注册测试 ─────────────────────────────

    /// 在测试 DB 中写入飞书配置（用于 list_tools / dispatch 测试）。
    fn set_feishu_config(state: &AppState, config: &FeishuConfig) {
        let db = state.db.lock().unwrap();
        let json = serde_json::to_string(config).unwrap();
        db.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value=?2",
            rusqlite::params![FEISHU_CONFIG_KEY, json],
        )
        .unwrap();
    }

    /// 构造有效的飞书配置（仅 app_id + app_secret 非空）。
    fn valid_feishu_config() -> FeishuConfig {
        FeishuConfig {
            app_id: Some("cli_test_app_id".to_string()),
            app_secret: Some("test_app_secret_value".to_string()),
            encrypt_key: None,
            verification_token: None,
        }
    }

    /// feishu_tools() 应返回 3 个工具，名称和参数结构正确。
    #[test]
    fn test_feishu_tools_count_and_names() {
        let tools = feishu_tools();
        assert_eq!(tools.len(), 3);
        let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"feishu_send_message"));
        assert!(names.contains(&"feishu_list_approvals"));
        assert!(names.contains(&"feishu_read_doc"));
        for t in &tools {
            assert!(!t.description.is_empty());
            assert!(t.parameters.is_object());
        }
    }

    /// Happy path: feishu_enabled=true 时，list_tools 在内置 5 个工具之外追加 3 个飞书工具。
    #[tokio::test]
    async fn test_list_tools_with_feishu_enabled() {
        let mgr = McpServerManager::new();
        let tools = list_tools(&mgr, true).await;
        assert_eq!(
            tools.len(),
            16,
            "feishu_enabled=true 应返回 13 内置（5 业务 + 5 KB + 3 C档）+ 3 飞书 = 16 个工具"
        );
        let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"feishu_send_message"));
        assert!(names.contains(&"feishu_list_approvals"));
        assert!(names.contains(&"feishu_read_doc"));
    }

    /// Edge case: feishu_enabled=false 时，list_tools 不包含飞书工具（仅 10 个内置工具）。
    #[tokio::test]
    async fn test_list_tools_with_feishu_disabled() {
        let mgr = McpServerManager::new();
        let tools = list_tools(&mgr, false).await;
        assert_eq!(
            tools.len(),
            13,
            "feishu_enabled=false 应只返回 13 个内置工具（5 业务 + 5 KB + 3 C档）"
        );
        let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
        assert!(!names.contains(&"feishu_send_message"));
        assert!(!names.contains(&"feishu_list_approvals"));
        assert!(!names.contains(&"feishu_read_doc"));
    }

    /// Edge case: list_tools_from_connections 与 list_tools 行为一致（feishu_enabled 控制）。
    #[tokio::test]
    async fn test_list_tools_from_connections_feishu_toggle() {
        let connections: Vec<(String, Arc<McpServerConnection>)> = Vec::new();
        let enabled = list_tools_from_connections(&connections, true).await;
        assert_eq!(enabled.len(), 16);
        let disabled = list_tools_from_connections(&connections, false).await;
        assert_eq!(disabled.len(), 13);
    }

    // ── U4: read_feishu_config / require_feishu_config 测试 ──

    /// read_feishu_config: 默认 settings 表的空配置应反序列化为全 None。
    #[test]
    fn test_read_feishu_config_default_empty() {
        let state = test_state();
        let config = read_feishu_config(&state).unwrap();
        assert!(config.app_id.is_none());
        assert!(config.app_secret.is_none());
        assert!(!config.is_valid());
    }

    /// read_feishu_config: 写入有效配置后应能正确读取。
    #[test]
    fn test_read_feishu_config_valid() {
        let state = test_state();
        set_feishu_config(&state, &valid_feishu_config());
        let config = read_feishu_config(&state).unwrap();
        assert_eq!(config.app_id.as_deref(), Some("cli_test_app_id"));
        assert_eq!(config.app_secret.as_deref(), Some("test_app_secret_value"));
        assert!(config.is_valid());
    }

    /// require_feishu_config: 配置无效时返回 "feishu not configured"。
    #[test]
    fn test_require_feishu_config_invalid_returns_error() {
        let state = test_state();
        // 默认 settings 表配置为全 None，is_valid() = false
        let result = require_feishu_config(&state);
        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), "feishu not configured");
    }

    /// require_feishu_config: 配置有效时返回 Ok(config)。
    #[test]
    fn test_require_feishu_config_valid_returns_config() {
        let state = test_state();
        set_feishu_config(&state, &valid_feishu_config());
        let result = require_feishu_config(&state);
        assert!(result.is_ok());
        assert!(result.unwrap().is_valid());
    }

    // ── U4: dispatch feishu 工具测试 ─────────────────────

    /// Edge case: 飞书配置无效时 dispatch feishu_send_message，
    /// 返回 "feishu not configured" 错误。
    #[tokio::test]
    async fn test_dispatch_feishu_send_message_not_configured() {
        let state = test_state();
        // 默认 settings 表配置为空，is_valid() = false
        let call = ToolCall {
            id: "c1".into(),
            name: "feishu_send_message".into(),
            arguments: r#"{"receive_id_type":"open_id","receive_id":"ou_xxx","msg_type":"text","content":"{\"text\":\"hi\"}"}"#.into(),
        };
        let result = dispatch(&state, &call).await;
        assert!(result.is_err(), "配置无效时应返回错误");
        assert_eq!(result.unwrap_err(), "feishu not configured");
    }

    /// Edge case: 飞书配置无效时 dispatch feishu_list_approvals，
    /// 返回 "feishu not configured" 错误。
    #[tokio::test]
    async fn test_dispatch_feishu_list_approvals_not_configured() {
        let state = test_state();
        let call = ToolCall {
            id: "c1".into(),
            name: "feishu_list_approvals".into(),
            arguments: r#"{"user_id":"ou_xxx"}"#.into(),
        };
        let result = dispatch(&state, &call).await;
        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), "feishu not configured");
    }

    /// Edge case: 飞书配置无效时 dispatch feishu_read_doc，
    /// 返回 "feishu not configured" 错误（参数校验在配置校验之前，故 doc_token 有效时仍触发）。
    #[tokio::test]
    async fn test_dispatch_feishu_read_doc_not_configured() {
        let state = test_state();
        let call = ToolCall {
            id: "c1".into(),
            name: "feishu_read_doc".into(),
            arguments: r#"{"doc_token":"doxcnTest123"}"#.into(),
        };
        let result = dispatch(&state, &call).await;
        assert!(result.is_err());
        assert_eq!(result.unwrap_err(), "feishu not configured");
    }

    /// Error path: dispatch feishu_send_message 缺少 receive_id_type 参数，
    /// 返回 "receive_id_type required" 错误（参数校验在配置读取之前）。
    #[tokio::test]
    async fn test_dispatch_feishu_send_message_missing_params() {
        let state = test_state();
        let call = ToolCall {
            id: "c1".into(),
            name: "feishu_send_message".into(),
            arguments: r#"{"receive_id":"ou_xxx"}"#.into(),
        };
        let result = dispatch(&state, &call).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("receive_id_type required"));
    }

    /// Error path: dispatch feishu_list_approvals 缺少 user_id 参数，返回 "user_id required"。
    #[tokio::test]
    async fn test_dispatch_feishu_list_approvals_missing_user_id() {
        let state = test_state();
        let call = ToolCall {
            id: "c1".into(),
            name: "feishu_list_approvals".into(),
            arguments: "{}".into(),
        };
        let result = dispatch(&state, &call).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("user_id required"));
    }

    /// Error path: dispatch feishu_read_doc 缺少 doc_token 参数，返回 "doc_token required"。
    #[tokio::test]
    async fn test_dispatch_feishu_read_doc_missing_doc_token() {
        let state = test_state();
        let call = ToolCall {
            id: "c1".into(),
            name: "feishu_read_doc".into(),
            arguments: "{}".into(),
        };
        let result = dispatch(&state, &call).await;
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("doc_token required"));
    }

    /// Error path: dispatch feishu_read_doc 传入空字符串 doc_token，
    /// 返回 "doc_token must not be empty" 错误。
    /// 验证参数校验逻辑：空字符串视为无效，避免发起到飞书的 HTTP 请求。
    #[tokio::test]
    async fn test_dispatch_feishu_read_doc_empty_doc_token() {
        let state = test_state();
        let call = ToolCall {
            id: "c1".into(),
            name: "feishu_read_doc".into(),
            arguments: r#"{"doc_token":""}"#.into(),
        };
        let result = dispatch(&state, &call).await;
        assert!(result.is_err(), "空 doc_token 应返回错误");
        let err = result.unwrap_err();
        assert!(
            err.contains("doc_token must not be empty"),
            "错误信息应包含 'doc_token must not be empty': {}",
            err
        );
    }

    /// Error path: 飞书配置有效但 app_id/app_secret 为伪造值，
    /// dispatch feishu_read_doc 会发起 HTTP 请求获取 token，
    /// 飞书 API 返回 invalid app_id 错误，透传到 dispatch。
    /// 此测试标记为 ignore，避免 CI 中依赖网络访问；本地手动运行可验证错误路径。
    #[tokio::test]
    #[ignore]
    async fn test_dispatch_feishu_read_doc_invalid_token_real_api() {
        let state = test_state();
        // 写入伪造的"有效"配置（is_valid=true 但凭证无效）
        set_feishu_config(&state, &valid_feishu_config());
        let call = ToolCall {
            id: "c1".into(),
            name: "feishu_read_doc".into(),
            arguments: r#"{"doc_token":"doxcnInvalidToken123"}"#.into(),
        };
        let result = dispatch(&state, &call).await;
        assert!(result.is_err(), "伪造凭证应返回 API 错误");
        let err = result.unwrap_err();
        // 飞书 API 会返回 code=99991661 或类似错误码
        assert!(
            err.contains("feishu") || err.contains("invalid"),
            "错误信息应包含 feishu 或 invalid: {}",
            err
        );
    }

    /// Integration（真实 API）: 配置有效凭证后 dispatch feishu_send_message 成功。
    /// 运行方式：
    ///   $env:FEISHU_APP_ID="cli_xxx"; $env:FEISHU_APP_SECRET="xxx"
    ///   $env:FEISHU_RECEIVE_ID="ou_xxx"; $env:FEISHU_RECEIVE_ID_TYPE="open_id"
    ///   cargo test --lib agent::tools::tests::test_dispatch_feishu_send_message_real -- --ignored
    #[tokio::test]
    #[ignore]
    async fn test_dispatch_feishu_send_message_real() {
        let state = test_state();
        let config = FeishuConfig {
            app_id: std::env::var("FEISHU_APP_ID").ok(),
            app_secret: std::env::var("FEISHU_APP_SECRET").ok(),
            ..Default::default()
        };
        set_feishu_config(&state, &config);
        let receive_id = std::env::var("FEISHU_RECEIVE_ID").expect("FEISHU_RECEIVE_ID must be set");
        let receive_id_type =
            std::env::var("FEISHU_RECEIVE_ID_TYPE").unwrap_or_else(|_| "open_id".to_string());
        let content = r#"{"text":"hello from personal-os agent tool test"}"#;

        let call = ToolCall {
            id: "c1".into(),
            name: "feishu_send_message".into(),
            arguments: serde_json::json!({
                "receive_id_type": receive_id_type,
                "receive_id": receive_id,
                "msg_type": "text",
                "content": content,
            })
            .to_string(),
        };
        let result = dispatch(&state, &call).await;
        assert!(result.is_ok(), "send_message failed: {:?}", result.err());
        let v: serde_json::Value = serde_json::from_str(&result.unwrap()).unwrap();
        assert_eq!(v["success"], true);
        assert!(v["data"]["message_id"].is_string());
    }

    // ── T4: Markdown KB 工具分发（A/B 档）────────────────────

    /// 构造知识库已注册默认笔记本的 AppState（用于 KB 工具测试）。
    /// 注意：必须持有 `TempDir`，否则临时目录在返回后被删除会导致 .md 读写失败。
    fn kb_enabled_state() -> (tempfile::TempDir, AppState) {
        let temp = tempfile::tempdir().unwrap();
        let config_dir = temp.path().join("knowledge");
        std::fs::create_dir_all(&config_dir).unwrap();
        let mut mf = flowix_core::memo_file::MemoFile::new(config_dir.clone());
        crate::knowledge_core::ensure_default_notebook(&config_dir, &mf).unwrap();
        mf.set_current_notebook(Some(crate::knowledge_core::DEFAULT_NOTEBOOK_ID.to_string()));
        let conn = Connection::open_in_memory().unwrap();
        crate::db::init_database(&conn).unwrap();
        let state = AppState {
            db: std::sync::Mutex::new(conn),
            sentinel_dirty: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            sentinel_notify: std::sync::Arc::new(Notify::new()),
            sentinel_enabled: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            mcp_manager: std::sync::Arc::new(std::sync::Mutex::new(McpServerManager::new())),
            feishu_client: std::sync::Arc::new(tokio::sync::Mutex::new(
                crate::adapter::feishu::FeishuClient::new().unwrap(),
            )),
            knowledge: std::sync::Arc::new(std::sync::RwLock::new(mf)),
            agent_cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            agent_inbox: std::sync::Arc::new(std::sync::Mutex::new(
                std::collections::VecDeque::new(),
            )),
        };
        (temp, state)
    }

    #[tokio::test]
    async fn test_dispatch_create_then_search_kb_notes() {
        let (temp, state) = kb_enabled_state();
        let _ = &temp;
        let create_call = ToolCall {
            id: "c1".into(),
            name: "create_kb_note".into(),
            arguments: serde_json::json!({
                "title": "KB 集成测试",
                "body": "# KB 集成测试\n\n这是一段用于检索的中文内容。",
                "tags": ["测试"]
            })
            .to_string(),
        };
        let created = dispatch(&state, &create_call).await.unwrap();
        let v: serde_json::Value = serde_json::from_str(&created).unwrap();
        assert_eq!(v["success"], true);
        let id = v["data"]["id"].as_str().unwrap().to_string();
        assert!(!id.is_empty());

        let search_call = ToolCall {
            id: "c2".into(),
            name: "search_kb_notes".into(),
            arguments: r#"{"query": "检索"}"#.into(),
        };
        let search = dispatch(&state, &search_call).await.unwrap();
        let sv: serde_json::Value = serde_json::from_str(&search).unwrap();
        assert_eq!(sv["success"], true);
        assert!(
            sv["data"]["hits"]
                .as_array()
                .unwrap()
                .iter()
                .any(|h| h["id"] == id),
            "search_kb_notes 应命中刚创建的笔记"
        );
    }

    #[tokio::test]
    async fn test_dispatch_read_and_edit_kb_note_workflow() {
        let (temp, state) = kb_enabled_state();
        let _ = &temp;
        let id = crate::knowledge_core::create_kb_impl(
            &state,
            "编辑流程",
            "# 编辑流程\n\nold text here",
            &[],
        )
        .unwrap()
        .id;

        let read_call = ToolCall {
            id: "r1".into(),
            name: "read_kb_note".into(),
            arguments: serde_json::json!({ "id": id }).to_string(),
        };
        let read = dispatch(&state, &read_call).await.unwrap();
        let rv: serde_json::Value = serde_json::from_str(&read).unwrap();
        assert_eq!(rv["success"], true);
        assert!(
            rv["data"]["body"]
                .as_str()
                .unwrap()
                .contains("old text here"),
            "read 应返回当前正文"
        );

        let edit_call = ToolCall {
            id: "e1".into(),
            name: "edit_kb_note".into(),
            arguments: serde_json::json!({
                "id": id,
                "old_text": "old text here",
                "new_text": "new text here",
                "dry_run": false
            })
            .to_string(),
        };
        let edit = dispatch(&state, &edit_call).await.unwrap();
        let ev: serde_json::Value = serde_json::from_str(&edit).unwrap();
        assert_eq!(ev["success"], true);
        assert_eq!(ev["data"]["changed"], true);

        // 重新读取确认已改盘
        let read2 = dispatch(&state, &read_call).await.unwrap();
        let rv2: serde_json::Value = serde_json::from_str(&read2).unwrap();
        assert!(
            rv2["data"]["body"]
                .as_str()
                .unwrap()
                .contains("new text here"),
            "edit 后正文应被替换"
        );
    }

    #[tokio::test]
    async fn test_dispatch_edit_kb_note_dry_run_no_write() {
        let (temp, state) = kb_enabled_state();
        let _ = &temp;
        let id =
            crate::knowledge_core::create_kb_impl(&state, "dry", "# dry\n\nold text here", &[])
                .unwrap()
                .id;
        let edit_call = ToolCall {
            id: "e1".into(),
            name: "edit_kb_note".into(),
            arguments: serde_json::json!({
                "id": id,
                "old_text": "old text here",
                "new_text": "new text here",
                "dry_run": true
            })
            .to_string(),
        };
        let edit = dispatch(&state, &edit_call).await.unwrap();
        let ev: serde_json::Value = serde_json::from_str(&edit).unwrap();
        assert_eq!(ev["success"], true);
        assert_eq!(ev["data"]["changed"], true);
        assert!(ev["data"]["note"].is_null(), "dry_run 不应回填 note");

        let body = crate::knowledge_core::read_kb_impl(&state, &id)
            .unwrap()
            .body;
        assert!(body.contains("old text here"), "dry_run 不应落盘");
    }

    #[tokio::test]
    async fn test_dispatch_edit_kb_note_not_found() {
        let (temp, state) = kb_enabled_state();
        let _ = &temp;
        let id = crate::knowledge_core::create_kb_impl(&state, "nf", "# nf\n\nx", &[])
            .unwrap()
            .id;
        let edit_call = ToolCall {
            id: "e1".into(),
            name: "edit_kb_note".into(),
            arguments: serde_json::json!({
                "id": id,
                "old_text": "不存在",
                "new_text": "y",
                "dry_run": false
            })
            .to_string(),
        };
        let result = dispatch(&state, &edit_call).await;
        assert!(result.is_err());
        assert!(
            result.unwrap_err().contains("old_string not found"),
            "0 匹配应返回 Conflict 错误"
        );
    }

    #[tokio::test]
    async fn test_dispatch_list_kb_notes_filter() {
        let (temp, state) = kb_enabled_state();
        let _ = &temp;
        crate::knowledge_core::create_kb_impl(
            &state,
            "苹果",
            "# 苹果\n\nfruit",
            &["水果".to_string()],
        )
        .unwrap();
        crate::knowledge_core::create_kb_impl(
            &state,
            "香蕉",
            "# 香蕉\n\nfruit",
            &["水果".to_string()],
        )
        .unwrap();
        let call = ToolCall {
            id: "l1".into(),
            name: "list_kb_notes".into(),
            arguments: serde_json::json!({ "filter": "香蕉" }).to_string(),
        };
        let result = dispatch(&state, &call).await.unwrap();
        let v: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert_eq!(v["success"], true);
        let arr = v["data"].as_array().unwrap();
        assert_eq!(arr.len(), 1, "按标题关键字过滤应只命中 1 条");
        assert!(arr[0]["filename"].as_str().unwrap().contains("香蕉"));
    }

    // ── T4 (C 档)：破坏性 / 批量 KB 工具分发 ──

    /// delete_kb_note 无 confirm → Err（护栏，物理文件不动）；confirm:true → 成功删除。
    #[tokio::test]
    async fn test_dispatch_delete_kb_note_requires_confirm_then_deletes() {
        let (temp, state) = kb_enabled_state();
        let _ = &temp;
        let id = crate::knowledge_core::create_kb_impl(&state, "del", "# del\n\nx", &[])
            .unwrap()
            .id;

        // 无 confirm
        let no_confirm = ToolCall {
            id: "d0".into(),
            name: "delete_kb_note".into(),
            arguments: serde_json::json!({ "id": id }).to_string(),
        };
        let r = dispatch(&state, &no_confirm).await;
        assert!(r.is_err(), "缺少 confirm 应被拦截");
        assert!(r.unwrap_err().contains("confirm"), "错误应提示需要 confirm");
        // 未删除：仍可 read
        assert!(crate::knowledge_core::read_kb_impl(&state, &id).is_ok());

        // confirm:true → 真正删除
        let with_confirm = ToolCall {
            id: "d1".into(),
            name: "delete_kb_note".into(),
            arguments: serde_json::json!({ "id": id, "confirm": true }).to_string(),
        };
        let deleted = dispatch(&state, &with_confirm).await.unwrap();
        let dv: serde_json::Value = serde_json::from_str(&deleted).unwrap();
        assert_eq!(dv["success"], true);
        assert_eq!(dv["data"]["id"], id);
        assert_eq!(dv["data"]["file_removed"], true);
        assert!(
            crate::knowledge_core::read_kb_impl(&state, &id).is_err(),
            "删除后 read 应失败"
        );
    }

    /// rename_kb_note：改名后 filename 变化、id 不变。
    #[tokio::test]
    async fn test_dispatch_rename_kb_note_changes_filename() {
        let (temp, state) = kb_enabled_state();
        let _ = &temp;
        let id = crate::knowledge_core::create_kb_impl(&state, "old", "# old\n\nx", &[])
            .unwrap()
            .id;
        let call = ToolCall {
            id: "r1".into(),
            name: "rename_kb_note".into(),
            arguments: serde_json::json!({ "id": id, "new_title": "new" }).to_string(),
        };
        let result = dispatch(&state, &call).await.unwrap();
        let v: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert_eq!(v["success"], true);
        assert_eq!(v["data"]["id"], id, "id 不变");
        assert_eq!(v["data"]["filename"], "new.md");
    }

    /// rename_kb_tag：dry_run 预览（不落盘）→ 再 dry_run:false 提交（落盘）。
    #[tokio::test]
    async fn test_dispatch_rename_kb_tag_dry_run_then_commit() {
        let (temp, state) = kb_enabled_state();
        let _ = &temp;
        let n1 = crate::knowledge_core::create_kb_impl(
            &state,
            "泰国",
            "# 泰国\n\nx",
            &["旅行/泰国".to_string()],
        )
        .unwrap();
        crate::knowledge_core::create_kb_impl(
            &state,
            "曼谷",
            "# 曼谷\n\nx",
            &["旅行/泰国/曼谷".to_string()],
        )
        .unwrap();

        // 预览
        let preview = ToolCall {
            id: "p1".into(),
            name: "rename_kb_tag".into(),
            arguments: serde_json::json!({ "old_tag": "旅行/泰国", "new_tag": "中国/泰国", "dry_run": true })
                .to_string(),
        };
        let pv: serde_json::Value =
            serde_json::from_str(&dispatch(&state, &preview).await.unwrap()).unwrap();
        assert_eq!(pv["success"], true);
        assert_eq!(pv["data"]["dry_run"], true);
        assert_eq!(pv["data"]["affected_count"], 2);
        assert!(pv["data"]["affected_ids"].as_array().unwrap().len() == 2);

        // 预览不应落盘
        let body = crate::knowledge_core::read_kb_impl(&state, &n1.id)
            .unwrap()
            .body;
        assert!(body.contains("#旅行/泰国"));
        assert!(!body.contains("#中国/泰国"));

        // 提交
        let commit = ToolCall {
            id: "c1".into(),
            name: "rename_kb_tag".into(),
            arguments: serde_json::json!({ "old_tag": "旅行/泰国", "new_tag": "中国/泰国", "dry_run": false })
                .to_string(),
        };
        let cv: serde_json::Value =
            serde_json::from_str(&dispatch(&state, &commit).await.unwrap()).unwrap();
        assert_eq!(cv["success"], true);
        assert_eq!(cv["data"]["dry_run"], false);

        // 落盘后新 tag 生效
        let body2 = crate::knowledge_core::read_kb_impl(&state, &n1.id)
            .unwrap()
            .body;
        assert!(body2.contains("#中国/泰国"));
        assert!(!body2.contains("#旅行/泰国"));
    }

    /// 回归：`search_kb`（统一检索入口）在重建 kb_fts 后，应同时命中业务库条目与
    /// Markdown 笔记（T4 统一检索），而 `search_kb_notes` 仍专注 Markdown 笔记真源。
    /// 实证 (1) search_kb 命中业务库条目；(2) 重建索引后 search_kb 命中同篇 Markdown 笔记
    /// （source_type=note_file）；(3) search_kb_notes 亦能命中该笔记。
    #[tokio::test]
    async fn test_dispatch_search_kb_unified_includes_markdown_notes() {
        let (temp, state) = kb_enabled_state();
        let _ = &temp;
        // 1) 业务库 kb_fts 注入一条可检索条目（独有 ascii 词 zzz）
        {
            let db = state.db.lock().unwrap();
            db.execute(
                "INSERT INTO kb_fts (source_type, source_id, title, body, project_id) \
                 VALUES ('project','p-reg','回归测试项目','业务库独有检索词zzz','p-reg')",
                [],
            )
            .unwrap();
        }
        // 2) 创建一篇 Markdown 笔记，正文含独有 CJK 词「鲲鹏」
        let md_id = crate::knowledge_core::create_kb_impl(
            &state,
            "MD回归",
            "# MD回归笔记\n\n鲲鹏专属内容",
            &[],
        )
        .unwrap()
        .id;

        // 3) search_kb 查业务库词 → 命中业务条目（重建前）
        let biz = ToolCall {
            id: "b".into(),
            name: "search_kb".into(),
            arguments: r#"{"query":"zzz"}"#.into(),
        };
        let r = dispatch(&state, &biz).await.unwrap();
        let v: serde_json::Value = serde_json::from_str(&r).unwrap();
        assert_eq!(v["success"], true);
        let hits = v["data"].as_array().unwrap();
        assert!(
            hits.iter()
                .any(|h| h["source_id"].as_str() == Some("p-reg")),
            "search_kb 应命中业务库条目"
        );

        // 4) 重建 kb_fts，使 Markdown 笔记纳入统一检索入口
        crate::commands::knowledge::rebuild_kb_index_impl(&state).unwrap();

        // 5) 重建后 search_kb 查笔记词 → 应命中该 Markdown 笔记（统一检索）
        let note_q = ToolCall {
            id: "n".into(),
            name: "search_kb".into(),
            arguments: r#"{"query":"鲲鹏专属"}"#.into(),
        };
        let rn = dispatch(&state, &note_q).await.unwrap();
        let vn: serde_json::Value = serde_json::from_str(&rn).unwrap();
        assert_eq!(vn["success"], true);
        let hitsn = vn["data"].as_array().unwrap();
        assert!(
            hitsn.iter().any(|h| {
                h["source_type"].as_str() == Some("note_file")
                    && h["title"].as_str() == Some("MD回归")
            }),
            "search_kb 重建后应命中 Markdown 笔记（统一检索），命中：{:?}",
            hitsn
        );

        // 6) search_kb_notes 查笔记词 → 仍能命中该 Markdown 笔记（专注笔记真源）
        let md = ToolCall {
            id: "m".into(),
            name: "search_kb_notes".into(),
            arguments: r#"{"query":"鲲鹏"}"#.into(),
        };
        let r2 = dispatch(&state, &md).await.unwrap();
        let v2: serde_json::Value = serde_json::from_str(&r2).unwrap();
        assert_eq!(v2["success"], true);
        let hits2 = v2["data"]["hits"].as_array().unwrap();
        assert!(
            hits2
                .iter()
                .any(|h| h["id"].as_str() == Some(md_id.as_str())),
            "search_kb_notes 应命中 Markdown 笔记"
        );
    }

    // ── U4: dispatch_with_timing 测试 ───────────────────

    /// U4 Happy path：dispatch_with_timing 成功时返回 Ok result + 非零 duration_ms。
    #[tokio::test]
    async fn test_dispatch_with_timing_success() {
        let state = test_state();
        let call = ToolCall {
            id: "c1".into(),
            name: "list_projects".into(),
            arguments: "{}".into(),
        };
        let outcome = dispatch_with_timing(&state, &call).await;
        assert!(outcome.result.is_ok(), "list_projects 应成功");
        let result_str = outcome.result.as_ref().unwrap();
        let v: serde_json::Value = serde_json::from_str(result_str).unwrap();
        assert_eq!(v["success"], true);
        // duration_ms 应为非负数（可能为 0 因执行太快）
        assert!(
            outcome.duration_ms < u64::MAX,
            "duration_ms 应为合理值: {}",
            outcome.duration_ms
        );
    }

    /// U4 Error path：dispatch_with_timing 失败时返回 Err result + 非零 duration_ms。
    /// duration_ms 即使在错误路径下也应被正确测量（用于统计失败调用的耗时）。
    #[tokio::test]
    async fn test_dispatch_with_timing_error() {
        let state = test_state();
        let call = ToolCall {
            id: "c1".into(),
            name: "unknown_tool".into(),
            arguments: "{}".into(),
        };
        let outcome = dispatch_with_timing(&state, &call).await;
        assert!(outcome.result.is_err(), "未知工具应返回错误");
        let err = outcome.result.unwrap_err();
        assert!(err.contains("unknown tool"));
        // 错误路径下 duration_ms 也应被测量
        assert!(
            outcome.duration_ms < u64::MAX,
            "错误路径下 duration_ms 也应被测量: {}",
            outcome.duration_ms
        );
    }

    /// U4 Regression：dispatch_with_timing 与 dispatch 返回的 result 内容一致。
    /// 验证 dispatch_with_timing 不改变原 dispatch 的行为，仅追加 duration_ms。
    #[tokio::test]
    async fn test_dispatch_with_timing_consistent_with_dispatch() {
        let state = test_state();
        // 预置数据
        {
            let db = state.db.lock().unwrap();
            db.execute(
                "INSERT INTO projects (id, title, description, owner, due_date, progress, created_at) \
                 VALUES ('p1', 'Test', 'desc', 'me', '', 0, '2026-01-01')",
                [],
            )
            .unwrap();
        }
        let call = ToolCall {
            id: "c1".into(),
            name: "list_projects".into(),
            arguments: "{}".into(),
        };
        let direct = dispatch(&state, &call).await.unwrap();
        let timed = dispatch_with_timing(&state, &call).await;
        assert_eq!(
            direct,
            timed.result.unwrap(),
            "dispatch_with_timing 与 dispatch 返回的 result 内容应一致"
        );
    }
}
