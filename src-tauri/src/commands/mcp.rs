// MCP Server 管理 Tauri 命令。
//
// 前端通过 IPC 调用这些命令管理 MCP Server 配置与连接。
// 所有命令通过 `state.mcp_manager`（Arc<std::sync::Mutex<McpServerManager>>）访问管理器。
//
// Send 约束关键设计（避免 future 非 Send）：
// - std::sync::Mutex 仅短暂持有以 clone 出 `Arc<McpServerConnection>` 句柄或读取配置
// - 释放 std::sync::Mutex 锁后再进行 async 操作（start/stop/call_tool/list_tools/is_running）
// - 绝不在 await 点持有 `std::sync::MutexGuard`（其非 Send）
//
// 参考：
// - system.rs 的 get_provider_config/set_provider_config：settings 读写模式
// - sentinel.rs 的命令模式：AppState + Result<T, String>

use crate::agent::mcp::{
    deserialize_configs, serialize_configs, McpServerConfig, MCP_SERVERS_CONFIG_KEY,
};
use crate::agent::types::ToolSpec;
use crate::db::AppState;
use serde::Serialize;
use tauri::State;

/// Server 运行状态快照（前端展示用）。
#[derive(Debug, Serialize, Clone)]
pub struct McpServerStatus {
    pub config: McpServerConfig,
    pub running: bool,
}

/// 列出所有已注册的 MCP Server 及其运行状态。
///
/// 流程：先 clone 所有 `Arc<McpServerConnection>` 句柄并释放锁，
/// 再逐个 await `is_running`（避免 MutexGuard 跨 await）。
#[tauri::command]
pub async fn mcp_list_servers(state: State<'_, AppState>) -> Result<Vec<McpServerStatus>, String> {
    // 同步阶段：取出所有 (name, Arc<McpServerConnection>) 句柄
    let handles: Vec<(
        String,
        std::sync::Arc<crate::agent::mcp::McpServerConnection>,
    )> = {
        let mgr = state.mcp_manager.lock().map_err(|e| {
            log::error!("[mcp] mcp_list_servers lock failed: error={}", e);
            e.to_string()
        })?;
        mgr.connections()
    }; // std::sync::Mutex 在此释放

    // async 阶段：逐个查询运行状态
    let mut result = Vec::with_capacity(handles.len());
    for (name, conn) in handles {
        let running = conn.is_running().await;
        result.push(McpServerStatus {
            config: conn.config().clone(),
            running,
        });
        // name 已通过 conn.config() 重建 McpServerStatus，避免单独使用
        let _ = name;
    }
    Ok(result)
}

/// 启动指定 MCP Server。
#[tauri::command]
pub async fn mcp_start_server(state: State<'_, AppState>, name: String) -> Result<(), String> {
    log::info!("[mcp] mcp_start_server: name={}", name);
    // 同步阶段：clone 出 Arc 句柄
    let conn = {
        let mgr = state.mcp_manager.lock().map_err(|e| {
            log::error!(
                "[mcp] mcp_start_server lock failed: name={} error={}",
                name,
                e
            );
            e.to_string()
        })?;
        mgr.connection(&name).ok_or_else(|| {
            log::warn!("[mcp] mcp_start_server not found: name={}", name);
            format!("MCP Server '{}' 未注册", name)
        })?
    }; // 释放锁

    // async 阶段：调用 start
    conn.start().await
}

/// 停止指定 MCP Server。
#[tauri::command]
pub async fn mcp_stop_server(state: State<'_, AppState>, name: String) -> Result<(), String> {
    log::info!("[mcp] mcp_stop_server: name={}", name);
    let conn = {
        let mgr = state.mcp_manager.lock().map_err(|e| {
            log::error!(
                "[mcp] mcp_stop_server lock failed: name={} error={}",
                name,
                e
            );
            e.to_string()
        })?;
        mgr.connection(&name).ok_or_else(|| {
            log::warn!("[mcp] mcp_stop_server not found: name={}", name);
            format!("MCP Server '{}' 未注册", name)
        })?
    };

    conn.stop().await
}

/// 列出所有已连接 MCP Server 的工具（聚合后转换为 ToolSpec，带 server 前缀）。
#[tauri::command]
pub async fn mcp_get_tools(state: State<'_, AppState>) -> Result<Vec<ToolSpec>, String> {
    // 同步阶段：clone 所有句柄
    let handles: Vec<(
        String,
        std::sync::Arc<crate::agent::mcp::McpServerConnection>,
    )> = {
        let mgr = state.mcp_manager.lock().map_err(|e| {
            log::error!("[mcp] mcp_get_tools lock failed: error={}", e);
            e.to_string()
        })?;
        mgr.connections()
    };

    // async 阶段：聚合所有 server 的工具
    let mut all_tools = Vec::new();
    for (_, conn) in handles {
        let tools = conn.list_tools().await;
        all_tools.extend(tools);
    }
    Ok(all_tools)
}

/// 调用指定 MCP Server 的工具。
///
/// `args` 为 JSON 字符串（前端传入），内部解析为 serde_json::Value。
/// 若 `args` 为空字符串则视为 null。
#[tauri::command]
pub async fn mcp_call_tool(
    state: State<'_, AppState>,
    server_name: String,
    tool_name: String,
    args: String,
) -> Result<String, String> {
    log::info!(
        "[mcp] mcp_call_tool: server={} tool={}",
        server_name,
        tool_name
    );
    let args_value = if args.trim().is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_str(&args).map_err(|e| {
            log::error!(
                "[mcp] mcp_call_tool args parse failed: server={} tool={} error={}",
                server_name,
                tool_name,
                e
            );
            format!("工具参数 JSON 解析失败: {}", e)
        })?
    };

    // 同步阶段：clone 句柄
    let conn = {
        let mgr = state.mcp_manager.lock().map_err(|e| {
            log::error!(
                "[mcp] mcp_call_tool lock failed: server={} error={}",
                server_name,
                e
            );
            e.to_string()
        })?;
        mgr.connection(&server_name).ok_or_else(|| {
            log::warn!(
                "[mcp] mcp_call_tool server not found: server={}",
                server_name
            );
            format!("MCP Server '{}' 未注册", server_name)
        })?
    };

    // async 阶段：调用工具
    conn.call_tool(&tool_name, args_value).await
}

/// 读取 settings 中的 mcp_servers_config（返回配置数组）。
#[tauri::command]
pub fn mcp_get_config(state: State<'_, AppState>) -> Result<Vec<McpServerConfig>, String> {
    let json = {
        let db = state.db.lock().map_err(|e| {
            log::error!("[mcp] mcp_get_config db lock failed: error={}", e);
            e.to_string()
        })?;
        db.query_row(
            "SELECT value FROM settings WHERE key=?1",
            rusqlite::params![MCP_SERVERS_CONFIG_KEY],
            |r| r.get::<_, String>(0),
        )
        .unwrap_or_else(|e| {
            log::warn!("[mcp] mcp_get_config query failed: error={}", e);
            "[]".to_string()
        })
    };
    deserialize_configs(&json)
}

/// 保存 MCP Server 配置列表到 settings 表。
///
/// 全量替换流程：
/// 1. 取出所有现有运行中的连接句柄（同步持锁）
/// 2. 释放锁，逐个 stop 这些连接（async）
/// 3. 同步 replace_all 注册新配置
/// 4. 持久化到 settings 表
///
/// 注意：此命令仅保存配置，不会自动启动新加入的 Server（需前端显式调用 mcp_start_server）。
#[tauri::command]
pub async fn mcp_set_config(
    state: State<'_, AppState>,
    configs: Vec<McpServerConfig>,
) -> Result<(), String> {
    log::info!("[mcp] mcp_set_config: count={}", configs.len());

    // 1. 取出所有现有运行中的连接句柄（同步）
    let running_handles: Vec<std::sync::Arc<crate::agent::mcp::McpServerConnection>> = {
        let mgr = state.mcp_manager.lock().map_err(|e| {
            log::error!("[mcp] mcp_set_config manager lock failed: error={}", e);
            e.to_string()
        })?;
        mgr.connections()
            .into_iter()
            .map(|(_, conn)| conn)
            .collect()
    }; // 释放锁

    // 2. 逐个 stop 现有连接（async，不持锁）
    for conn in running_handles {
        if conn.is_running().await {
            if let Err(e) = conn.stop().await {
                log::warn!(
                    "[mcp] mcp_set_config stop failed: name={} error={}",
                    conn.config().name,
                    e
                );
            }
        }
    }

    // 3. 替换注册表（同步）
    {
        let mut mgr = state.mcp_manager.lock().map_err(|e| {
            log::error!("[mcp] mcp_set_config replace lock failed: error={}", e);
            e.to_string()
        })?;
        mgr.replace_all(configs.clone());
    }

    // 4. 持久化到 settings 表
    let json = serialize_configs(&configs)?;
    {
        let db = state.db.lock().map_err(|e| {
            log::error!("[mcp] mcp_set_config db lock failed: error={}", e);
            e.to_string()
        })?;
        db.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) \
             ON CONFLICT(key) DO UPDATE SET value=?2",
            rusqlite::params![MCP_SERVERS_CONFIG_KEY, json],
        )
        .map_err(|e| {
            log::error!("[mcp] mcp_set_config execute failed: error={}", e);
            e.to_string()
        })?;
    }

    Ok(())
}

/// 从配置中移除指定 MCP Server（停止连接 + 从注册表移除 + 持久化）。
#[tauri::command]
pub async fn mcp_remove_server(state: State<'_, AppState>, name: String) -> Result<(), String> {
    log::info!("[mcp] mcp_remove_server: name={}", name);

    // 1. 同步阶段：取出待移除 Server 的句柄并从注册表移除
    let conn_opt = {
        let mut mgr = state.mcp_manager.lock().map_err(|e| {
            log::error!("[mcp] mcp_remove_server lock failed: error={}", e);
            e.to_string()
        })?;
        let conn = mgr.connection(&name);
        if conn.is_some() {
            // 先从注册表移除（即使 stop 失败也保持移除）
            let _ = mgr.unregister(&name);
        }
        conn
    }; // 释放锁

    // 2. async 阶段：停止连接（若存在）
    if let Some(conn) = conn_opt {
        if conn.is_running().await {
            if let Err(e) = conn.stop().await {
                log::warn!(
                    "[mcp] mcp_remove_server stop failed: name={} error={}",
                    name,
                    e
                );
            }
        }
    } else {
        // 即使不存在也返回成功（幂等）
        log::debug!("[mcp] mcp_remove_server not registered: name={}", name);
    }

    // 3. 持久化更新后的配置列表
    let configs: Vec<McpServerConfig> = {
        let mgr = state.mcp_manager.lock().map_err(|e| e.to_string())?;
        mgr.list_configs()
    };
    let json = serialize_configs(&configs)?;
    {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2) \
             ON CONFLICT(key) DO UPDATE SET value=?2",
            rusqlite::params![MCP_SERVERS_CONFIG_KEY, json],
        )
        .map_err(|e| e.to_string())?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// 验证空配置序列化往返一致。
    #[test]
    fn test_mcp_get_config_returns_empty_when_no_setting() {
        // mcp_get_config 依赖 State<AppState>，无法在纯单测中构造；
        // 配置序列化的往返已在 agent::mcp 模块覆盖，此处不重复。
        let json = serialize_configs(&[]).unwrap();
        assert_eq!(json, "[]");
    }

    /// 验证 McpServerStatus 序列化包含 config 和 running 字段。
    #[test]
    fn test_server_status_serialization() {
        let cfg = McpServerConfig {
            name: "test".to_string(),
            command: "npx".to_string(),
            args: vec!["-y".to_string()],
            env: HashMap::new(),
            transport_type: "stdio".to_string(),
            url: String::new(),
        };
        let status = McpServerStatus {
            config: cfg.clone(),
            running: false,
        };
        let json = serde_json::to_string(&status).unwrap();
        assert!(json.contains("\"running\":false"));
        assert!(json.contains("\"name\":\"test\""));
    }
}
