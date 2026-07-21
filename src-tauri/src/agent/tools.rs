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
use crate::agent::types::{ToolCall, ToolSpec};
use crate::commands::knowledge::search_kb_impl;
use crate::db::AppState;
use rusqlite::params;
use serde::Serialize;
use std::sync::Arc;

/// settings 表中存储飞书应用配置的 key（与 commands/system.rs、loop_runner.rs 保持一致）。
const FEISHU_CONFIG_KEY: &str = "feishu_app_config";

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
        ToolSpec {
            name: "search_kb".into(),
            description: "搜索本地知识库（FTS5 全文检索，覆盖项目/任务/技能/学习/决策/策略）"
                .into(),
            parameters: serde_json::json!({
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
            }),
        },
        ToolSpec {
            name: "list_projects".into(),
            description: "列出所有项目（按创建时间倒序）".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "limit": {
                        "type": "number",
                        "description": "返回条数上限，默认 20",
                        "default": 20
                    }
                }
            }),
        },
        ToolSpec {
            name: "list_skills".into(),
            description: "列出所有技能（按分类分组）".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "category": {
                        "type": "string",
                        "description": "按分类过滤（可选，留空返回全部）"
                    }
                }
            }),
        },
        ToolSpec {
            name: "list_tasks".into(),
            description: "列出项目的任务列表（含子任务）".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "project_id": {
                        "type": "string",
                        "description": "项目 ID"
                    }
                },
                "required": ["project_id"]
            }),
        },
        ToolSpec {
            name: "list_recent_decisions".into(),
            description: "列出最近的决策记录（按创建时间倒序）".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "limit": {
                        "type": "number",
                        "description": "返回条数上限，默认 10",
                        "default": 10
                    }
                }
            }),
        },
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
        ToolSpec {
            name: "feishu_send_message".into(),
            description: "通过飞书机器人发送消息到指定接收者（用户 open_id / 群 chat_id / 部门 department_id）"
                .into(),
            parameters: serde_json::json!({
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
            }),
        },
        ToolSpec {
            name: "feishu_list_approvals".into(),
            description: "查询指定用户的飞书审批实例列表（按创建时间倒序）".into(),
            parameters: serde_json::json!({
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
            }),
        },
        ToolSpec {
            name: "feishu_read_doc".into(),
            description: "读取飞书文档的原始纯文本内容（需文档已授权给应用）".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "doc_token": {
                        "type": "string",
                        "description": "文档 token（docx 文档 URL 中 /docx/{doc_token} 部分）"
                    }
                },
                "required": ["doc_token"]
            }),
        },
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
        "feishu_send_message" => dispatch_feishu_send_message(state, args).await,
        "feishu_list_approvals" => dispatch_feishu_list_approvals(state, args).await,
        "feishu_read_doc" => dispatch_feishu_read_doc(state, args).await,
        _ => Err(format!("unknown tool: {}", call.name)),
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

    let conn = conn.ok_or_else(|| {
        format!("MCP server '{}' not connected", server_name)
    })?;

    // 异步调用 MCP 工具（不持任何锁）
    let result = conn.call_tool(tool_name, args).await?;

    // 包装为 ToolResult（与内置工具返回格式一致）
    serde_json::to_string(&ToolResult {
        success: true,
        data: Some(result),
        error: None,
    })
    .map_err(|e| format!("serialize failed: {}", e))
}

/// 执行 search_kb 工具调用。
fn dispatch_search_kb(state: &AppState, args: serde_json::Value) -> Result<String, String> {
    let query = args
        .get("query")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let limit = args.get("limit").and_then(|v| v.as_i64()).unwrap_or(5);
    let hits = search_kb_impl(state, query, Some(limit))?;
    serde_json::to_string(&ToolResult {
        success: true,
        data: Some(hits),
        error: None,
    })
    .map_err(|e| format!("serialize failed: {}", e))
}

/// 执行 list_projects 工具调用。
fn dispatch_list_projects(state: &AppState, args: serde_json::Value) -> Result<String, String> {
    let limit = args.get("limit").and_then(|v| v.as_i64()).unwrap_or(20);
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
    let limit = args.get("limit").and_then(|v| v.as_i64()).unwrap_or(10);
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
fn read_feishu_config(state: &AppState) -> Result<FeishuConfig, String> {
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
    serde_json::from_str(&json).map_err(|e| {
        log::error!("[agent] read_feishu_config parse failed: error={}", e);
        e.to_string()
    })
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
        .send_message(
            &config,
            receive_id_type,
            receive_id,
            msg_type,
            content,
        )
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
        .map(|n| n as u32);

    let config = require_feishu_config(state)?;
    let mut client = state.feishu_client.lock().await;
    let instances = client
        .list_approvals(&config, user_id, limit)
        .await?;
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
            mcp_manager: Arc::new(Mutex::new(
                crate::agent::mcp::McpServerManager::new(),
            )),
            feishu_client: Arc::new(tokio::sync::Mutex::new(
                crate::adapter::feishu::FeishuClient::new().unwrap(),
            )),
            knowledge: crate::db::mock_knowledge(),
        }
    }

    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};
    use crate::agent::mcp::{McpServerConfig, McpServerManager, TRANSPORT_STDIO};
    use std::collections::HashMap;

    #[test]
    fn test_builtin_tools_count() {
        let tools = builtin_tools();
        assert_eq!(tools.len(), 5);
        for t in &tools {
            assert!(!t.name.is_empty());
            assert!(!t.description.is_empty());
            assert!(t.parameters.is_object());
        }
    }

    #[test]
    fn test_builtin_tools_contains_search_kb() {
        let tools = builtin_tools();
        assert!(tools.iter().any(|t| t.name == "search_kb"));
        assert!(tools.iter().any(|t| t.name == "list_projects"));
        assert!(tools.iter().any(|t| t.name == "list_skills"));
        assert!(tools.iter().any(|t| t.name == "list_tasks"));
        assert!(tools.iter().any(|t| t.name == "list_recent_decisions"));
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
        assert_eq!(tools.len(), 5, "空 McpServerManager 应只返回 5 个内置工具");
        // 验证全部 5 个内置工具名
        let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"search_kb"));
        assert!(names.contains(&"list_projects"));
        assert!(names.contains(&"list_skills"));
        assert!(names.contains(&"list_tasks"));
        assert!(names.contains(&"list_recent_decisions"));
        // 不应包含任何 mcp__ 前缀工具
        assert!(
            !tools.iter().any(|t| t.name.starts_with("mcp__")),
            "无连接时不应有 mcp__ 前缀工具: {:?}",
            names
        );
    }

    /// Edge case: 注册了 server 但未 start（未连接），list_tools 仍只返回 5 个内置工具。
    /// 验证未运行的 server 不贡献工具（U1 list_tools 返回空）。
    #[tokio::test]
    async fn test_list_tools_with_registered_but_not_started_server() {
        let mut mgr = McpServerManager::new();
        mgr.register(sample_mcp_config("filesystem")).unwrap();
        let tools = list_tools(&mgr, false).await;
        assert_eq!(
            tools.len(),
            5,
            "未 start 的 server 不应贡献工具，应仍为 5 个内置工具"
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
            8,
            "feishu_enabled=true 应返回 5 内置 + 3 飞书 = 8 个工具"
        );
        let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
        assert!(names.contains(&"feishu_send_message"));
        assert!(names.contains(&"feishu_list_approvals"));
        assert!(names.contains(&"feishu_read_doc"));
    }

    /// Edge case: feishu_enabled=false 时，list_tools 不包含飞书工具（仅 5 个内置工具）。
    #[tokio::test]
    async fn test_list_tools_with_feishu_disabled() {
        let mgr = McpServerManager::new();
        let tools = list_tools(&mgr, false).await;
        assert_eq!(tools.len(), 5, "feishu_enabled=false 应只返回 5 个内置工具");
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
        assert_eq!(enabled.len(), 8);
        let disabled = list_tools_from_connections(&connections, false).await;
        assert_eq!(disabled.len(), 5);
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
        assert_eq!(
            config.app_secret.as_deref(),
            Some("test_app_secret_value")
        );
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
        let receive_id = std::env::var("FEISHU_RECEIVE_ID")
            .expect("FEISHU_RECEIVE_ID must be set");
        let receive_id_type = std::env::var("FEISHU_RECEIVE_ID_TYPE")
            .unwrap_or_else(|_| "open_id".to_string());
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
}
