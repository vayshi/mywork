// Agent 工具注册与分发。
//
// 复用现有 Tauri 命令的查询逻辑，不重复业务（DRY 原则）。
// - search_kb：复用 knowledge::search_kb_impl
// - list_projects / list_skills / list_tasks / list_recent_decisions：内联 SQL 查询
//
// 所有工具返回 JSON 字符串，由 Agent Loop 塞回 LLM 上下文。

use crate::agent::types::{ToolCall, ToolSpec};
use crate::commands::knowledge::search_kb_impl;
use crate::db::AppState;
use rusqlite::params;
use serde::Serialize;

/// 工具返回的统一结构。
#[derive(Serialize)]
struct ToolResult<T: Serialize> {
    success: bool,
    data: Option<T>,
    error: Option<String>,
}

/// 返回所有已注册工具的规格说明（声明给 LLM 的 JSON Schema）。
pub fn list_tools() -> Vec<ToolSpec> {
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

/// 分发工具调用到对应的实现函数。
///
/// 返回 JSON 字符串（成功含 data，失败含 error）。
/// 工具内部均为毫秒级轻量同步 DB 查询，故签名虽为 async，内部仍直接 `state.db.lock()` 同步执行。
/// 签名改为 async 是为适配 Agent Loop 的 async 上下文，并保留未来扩展（如引入 spawn_blocking 或网络调用）。
///
/// U3 方案 A：不引入 spawn_blocking 复杂度，仅改 async 签名。
/// 经可行性评审确认 `AppState` 实际是 Send+Sync，但 `&AppState` 引用不满足 `'static` 约束，
/// 无法直接传入 `spawn_blocking`；且 dispatch_* 内部均为毫秒级轻量查询，不构成真正的 runtime 阻塞。
pub async fn dispatch(state: &AppState, call: &ToolCall) -> Result<String, String> {
    log::info!(
        "[agent] tool dispatch: name={} args={}",
        call.name,
        call.arguments.chars().take(200).collect::<String>()
    );
    let args: serde_json::Value =
        serde_json::from_str(&call.arguments).unwrap_or(serde_json::Value::Null);

    match call.name.as_str() {
        "search_kb" => dispatch_search_kb(state, args),
        "list_projects" => dispatch_list_projects(state, args),
        "list_skills" => dispatch_list_skills(state, args),
        "list_tasks" => dispatch_list_tasks(state, args),
        "list_recent_decisions" => dispatch_list_decisions(state, args),
        _ => Err(format!("unknown tool: {}", call.name)),
    }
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
        }
    }

    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex};

    #[test]
    fn test_list_tools_count() {
        let tools = list_tools();
        assert_eq!(tools.len(), 5);
        for t in &tools {
            assert!(!t.name.is_empty());
            assert!(!t.description.is_empty());
            assert!(t.parameters.is_object());
        }
    }

    #[test]
    fn test_list_tools_contains_search_kb() {
        let tools = list_tools();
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
}
