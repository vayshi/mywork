// MCP Client 基础设施：基于 rmcp v2.2.0 官方 SDK 实现。
//
// 提供 MCP Server 连接管理器，支持：
// - stdio 传输：通过子进程启动 MCP Server（TokioChildProcess）
// - SSE/Streamable HTTP 传输：通过 HTTP 端点连接（StreamableHttpClientTransport）
// - 动态工具发现：list_all_tools 聚合所有已连接 Server 的工具
// - 工具调用：call_tool 路由到指定 Server
// - 配置持久化：McpServerConfig 序列化为 JSON 存入 settings 表的 mcp_servers_config 项
//
// 设计要点（与 AppState 集成模式）：
// - AppState 持有 `Arc<std::sync::Mutex<McpServerManager>>`（与 sentinel 模式一致）
// - std::sync::Mutex 仅保护 HashMap 的同步读写（register/unregister/list_configs 等快操作）
// - async 操作（start/stop/call_tool）由 `McpServerConnection` 自己持有
//   `Arc<tokio::sync::Mutex<...>>`，commands 层先 clone Arc 句柄、释放 std::sync::Mutex 锁、
//   再进行 async 操作，避免 `std::sync::MutexGuard` 跨 await（导致 future 非 Send）
//
// 参考：
// - sentinel.rs：后台任务 + AppState 集成模式
// - commands/system.rs：settings 读写模式（get_provider_config/set_provider_config）

use crate::agent::types::ToolSpec;
use rmcp::model::{CallToolRequestParams, Tool};
use rmcp::service::{RoleClient, RunningService, ServiceExt};
use rmcp::transport::{StreamableHttpClientTransport, TokioChildProcess};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Mutex as AsyncMutex;

/// settings 表中存储 MCP Servers 配置的 key。
pub const MCP_SERVERS_CONFIG_KEY: &str = "mcp_servers_config";

/// MCP Server 传输类型：stdio 子进程 / sse（Streamable HTTP）。
pub const TRANSPORT_STDIO: &str = "stdio";
pub const TRANSPORT_SSE: &str = "sse";

/// MCP 握手（start）最大等待时间。防止卡死的子进程 / 网络端点挂起应用启动。
const MCP_HANDSHAKE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
/// MCP 工具调用最大等待时间。防止挂起的 server 永久阻塞 agent loop，
/// 也限制了 call_tool 持有 client 锁的时间上限（配合下方锁作用域注释）。
const MCP_CALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// MCP Server 配置（单个 Server 的连接参数，持久化到 settings 表）。
///
/// 序列化为 JSON 存储在 settings.mcp_servers_config 中（数组形式）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct McpServerConfig {
    /// Server 名称（唯一标识，用作 HashMap key）
    pub name: String,
    /// stdio 模式下要执行的可执行文件名（如 "npx"、"node"）；sse 模式下留空
    pub command: String,
    /// stdio 模式下传递给 command 的参数列表
    #[serde(default)]
    pub args: Vec<String>,
    /// stdio 模式下注入子进程的环境变量
    #[serde(default)]
    pub env: HashMap<String, String>,
    /// 传输类型："stdio" | "sse"
    pub transport_type: String,
    /// sse 模式下的 Server 端点 URL（如 "http://localhost:8080/mcp"）
    #[serde(default)]
    pub url: String,
}

/// 单个 MCP Server 的活动连接。
///
/// 封装 rmcp client 句柄 + 工具列表缓存。
/// `client` 用 `Arc<AsyncMutex<Option<...>>>` 包裹：
/// - Arc 允许跨任务共享（commands 层 clone 后释放 std::sync::Mutex 锁）
/// - AsyncMutex 适配 async 调用上下文（list_tools/call_tool 是 async）
/// - Option 允许在 stop 时优雅取出并 close
///
/// `start`/`stop`/`call_tool`/`is_running`/`list_tools` 均为 `&self` 方法，
/// 通过内部可变状态（AsyncMutex）实现，无需 `&mut self`。
pub struct McpServerConnection {
    /// 原始配置（用于重连 + 工具名前缀）
    config: McpServerConfig,
    /// rmcp client 句柄；None 表示已停止。
    client: Arc<AsyncMutex<Option<RunningService<RoleClient, ()>>>>,
    /// 工具列表缓存（start 时填充，避免每次 list_all_tools 都 RPC）
    tools: Arc<AsyncMutex<Vec<Tool>>>,
}

impl McpServerConnection {
    /// 创建一个新的连接包装（client 初始为 None，由 start 填充）。
    fn new(config: McpServerConfig) -> Self {
        Self {
            config,
            client: Arc::new(AsyncMutex::new(None)),
            tools: Arc::new(AsyncMutex::new(Vec::new())),
        }
    }

    /// 返回配置的不可变引用。
    pub fn config(&self) -> &McpServerConfig {
        &self.config
    }

    /// 启动连接：建立 transport 并完成 MCP 握手，发现工具。
    /// 若已存在运行中的连接则返回 "already running" 错误。
    pub async fn start(&self) -> Result<(), String> {
        let mut guard = self.client.lock().await;
        if guard.is_some() {
            return Err(format!("MCP Server '{}' already running", self.config.name));
        }

        log::info!(
            "[mcp] start: name={} transport={}",
            self.config.name,
            self.config.transport_type
        );
        let start_time = std::time::Instant::now();

        let service = match self.config.transport_type.as_str() {
            TRANSPORT_STDIO => {
                let mut cmd = tokio::process::Command::new(&self.config.command);
                cmd.args(&self.config.args);
                for (k, v) in &self.config.env {
                    cmd.env(k, v);
                }
                // Windows 下禁用控制台窗口弹出（CREATE_NO_WINDOW）
                // tokio::process::Command 在 Windows 上原生提供 creation_flags 方法，无需 std::os::windows::process::CommandExt trait
                #[cfg(windows)]
                {
                    const CREATE_NO_WINDOW: u32 = 0x08000000;
                    cmd.creation_flags(CREATE_NO_WINDOW);
                }
                let transport = TokioChildProcess::new(cmd).map_err(|e| {
                    log::error!(
                        "[mcp] start TokioChildProcess failed: name={} command={} error={}",
                        self.config.name,
                        self.config.command,
                        e
                    );
                    format!(
                        "启动 MCP Server '{}' 失败（命令: {}）: {}",
                        self.config.name, self.config.command, e
                    )
                })?;
                // H2：握手包 timeout，防止卡死的子进程永久占用 start
                tokio::time::timeout(MCP_HANDSHAKE_TIMEOUT, ().serve(transport))
                    .await
                    .map_err(|_| {
                        log::warn!(
                            "[mcp] start timeout: name={} command={}",
                            self.config.name,
                            self.config.command
                        );
                        format!(
                            "MCP Server '{}' (命令: {}) 初始化握手超时（{}s）",
                            self.config.name,
                            self.config.command,
                            MCP_HANDSHAKE_TIMEOUT.as_secs()
                        )
                    })?
                    .map_err(|e| {
                        log::error!(
                            "[mcp] start serve failed: name={} command={} error={}",
                            self.config.name,
                            self.config.command,
                            e
                        );
                        format!(
                            "MCP Server '{}' (命令: {}) 初始化握手失败: {}",
                            self.config.name, self.config.command, e
                        )
                    })?
            }
            TRANSPORT_SSE => {
                if self.config.url.is_empty() {
                    return Err(format!(
                        "MCP Server '{}' 配置为 sse 传输但未提供 url",
                        self.config.name
                    ));
                }
                // from_uri 需要 `impl Into<Arc<str>>`，String 满足该约束（&String 不满足）
                let transport = StreamableHttpClientTransport::from_uri(self.config.url.clone());
                // H2：sse 握手同样包 timeout（网络端点可能不可达/卡死）
                tokio::time::timeout(MCP_HANDSHAKE_TIMEOUT, ().serve(transport))
                    .await
                    .map_err(|_| {
                        // L5：日志不打印完整 url（可能含 user:pass 凭据）
                        log::warn!(
                            "[mcp] start sse timeout: name={}",
                            self.config.name
                        );
                        format!(
                            "MCP Server '{}' (URL: {}) 初始化握手超时（{}s）",
                            self.config.name,
                            self.config.url,
                            MCP_HANDSHAKE_TIMEOUT.as_secs()
                        )
                    })?
                    .map_err(|e| {
                        log::error!(
                            "[mcp] start sse serve failed: name={} error={}",
                            self.config.name,
                            e
                        );
                        format!(
                            "MCP Server '{}' (URL: {}) 初始化握手失败: {}",
                            self.config.name, self.config.url, e
                        )
                    })?
            }
            other => {
                return Err(format!(
                    "MCP Server '{}' 不支持的传输类型: {}（仅支持 stdio/sse）",
                    self.config.name, other
                ));
            }
        };

        // 发现并缓存工具列表（H2：包 timeout，防止工具发现挂起）
        let tools = tokio::time::timeout(MCP_HANDSHAKE_TIMEOUT, service.list_all_tools())
            .await
            .map_err(|_| {
                log::warn!(
                    "[mcp] start list_all_tools timeout: name={}",
                    self.config.name
                );
                format!(
                    "MCP Server '{}' 工具发现超时（{}s）",
                    self.config.name,
                    MCP_HANDSHAKE_TIMEOUT.as_secs()
                )
            })?
            .map_err(|e| {
                log::error!(
                    "[mcp] start list_all_tools failed: name={} error={}",
                    self.config.name,
                    e
                );
                format!("MCP Server '{}' 工具发现失败: {}", self.config.name, e)
            })?;

        log::info!(
            "[mcp] start: done name={} duration_ms={} tools={}",
            self.config.name,
            start_time.elapsed().as_millis(),
            tools.len()
        );

        *self.tools.lock().await = tools;
        *guard = Some(service);
        Ok(())
    }

    /// 停止连接：优雅关闭并清空工具缓存。
    pub async fn stop(&self) -> Result<(), String> {
        let mut guard = self.client.lock().await;
        if let Some(mut service) = guard.take() {
            log::info!("[mcp] stop: name={}", self.config.name);
            // H2 防御：close 也加超时，避免优雅关闭挂起时 stop 永久阻塞
            let _ = tokio::time::timeout(MCP_CALL_TIMEOUT, service.close()).await;
            *self.tools.lock().await = Vec::new();
            Ok(())
        } else {
            Err(format!("MCP Server '{}' not running", self.config.name))
        }
    }

    /// 返回当前缓存的工具列表（转换为 ToolSpec，带 server 前缀）。
    pub async fn list_tools(&self) -> Vec<ToolSpec> {
        let guard = self.tools.lock().await;
        guard
            .iter()
            .map(|t| ToolSpec {
                name: make_tool_name(&self.config.name, &t.name),
                // description 是 Cow<'_, str>，需转 String
                description: t
                    .description
                    .as_ref()
                    .map(|c| c.to_string())
                    .unwrap_or_default(),
                // input_schema 是 Arc<JsonObject>（Map<String, Value>），需转为 Value::Object
                parameters: serde_json::Value::Object((*t.input_schema).clone()),
                // U1：MCP 动态注册工具统一归为 mcp capability
                capability: crate::agent::types::capability::MCP.to_string(),
            })
            .collect()
    }

    /// 调用工具。
    ///
    /// `tool_name` 应为原始工具名（不带前缀）；若传入带前缀的名会自动去除前缀。
    pub async fn call_tool(
        &self,
        tool_name: &str,
        args: serde_json::Value,
    ) -> Result<String, String> {
        let real_tool_name = strip_tool_prefix(tool_name, &self.config.name);

        // H3 缓解：RunningService 不可 Clone，锁必须在 await 期间持有；
        // 但 MCP_CALL_TIMEOUT 保证即使 server 卡死，最长阻塞 MCP_CALL_TIMEOUT 后锁即释放，
        // stop / is_running / 后续 call_tool 不会无限期阻塞。
        let guard = self.client.lock().await;
        let service = guard
            .as_ref()
            .ok_or_else(|| format!("MCP Server '{}' not running", self.config.name))?;

        // CallToolRequestParams 是 #[non_exhaustive]，必须用 new() 构造器
        let mut params = CallToolRequestParams::new(real_tool_name.clone());
        if let serde_json::Value::Object(m) = args {
            params = params.with_arguments(m);
        } else if args.is_null() {
            // null 视为无参数
        } else {
            return Err(format!("工具参数必须是 JSON 对象或 null，收到: {}", args));
        }
        // H2：call_tool 包 timeout，防止挂起的 server 永久阻塞 agent loop
        let result = tokio::time::timeout(MCP_CALL_TIMEOUT, service.call_tool(params))
            .await
            .map_err(|_| {
                log::warn!(
                    "[mcp] call_tool timeout: server={} tool={}",
                    self.config.name,
                    real_tool_name
                );
                format!(
                    "MCP Server '{}' 工具 '{}' 调用超时（{}s）",
                    self.config.name,
                    real_tool_name,
                    MCP_CALL_TIMEOUT.as_secs()
                )
            })?
            .map_err(|e| {
                log::error!(
                    "[mcp] call_tool failed: server={} tool={} error={}",
                    self.config.name,
                    real_tool_name,
                    e
                );
                format!(
                    "MCP Server '{}' 工具 '{}' 调用失败: {}",
                    self.config.name, real_tool_name, e
                )
            })?;

        // 将 CallToolResult.content 中的 Text 内容拼接为字符串
        // ContentBlock 是 #[non_exhaustive] 的枚举，用 as_text() 取出文本块
        let text = result
            .content
            .into_iter()
            .filter_map(|item| match item {
                rmcp::model::ContentBlock::Text(t) => Some(t.text),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        Ok(text)
    }

    /// 当前是否处于运行状态。
    pub async fn is_running(&self) -> bool {
        self.client.lock().await.is_some()
    }
}

/// MCP Server 管理器：维护所有已配置/已连接的 Server。
///
/// 通过 `Arc<std::sync::Mutex<McpServerManager>>` 注入 AppState。
/// std::sync::Mutex 仅用于保护 HashMap 的同步读写（快操作）；
/// async 操作由 commands 层先 `connection(name)` clone 出 `Arc<McpServerConnection>`、
/// 释放 std::sync::Mutex 锁后再调用，避免 MutexGuard 跨 await。
pub struct McpServerManager {
    /// name -> connection（Arc 以便 clone 出去后 async 操作）
    servers: HashMap<String, Arc<McpServerConnection>>,
}

impl McpServerManager {
    /// 创建空的管理器（AppState 初始化时调用）。
    pub fn new() -> Self {
        Self {
            servers: HashMap::new(),
        }
    }

    /// 列出所有已注册 Server 的配置（无论是否已连接）。
    pub fn list_configs(&self) -> Vec<McpServerConfig> {
        self.servers.values().map(|c| c.config().clone()).collect()
    }

    /// 获取指定名称 Server 的配置。
    /// 非 test 构建下暂无生产调用方（测试在用），故保留 `dead_code` 标注。
    #[allow(dead_code)]
    pub fn get_config(&self, name: &str) -> Option<McpServerConfig> {
        self.servers.get(name).map(|c| c.config().clone())
    }

    /// 检查指定名称的 Server 是否已注册。
    /// 非 test 构建下暂无生产调用方（测试在用），故保留 `dead_code` 标注。
    #[allow(dead_code)]
    pub fn contains(&self, name: &str) -> bool {
        self.servers.contains_key(name)
    }

    /// 注册一个 Server 配置（仅写入 HashMap，不启动连接）。
    /// 若同名 Server 已存在则返回错误。
    pub fn register(&mut self, config: McpServerConfig) -> Result<(), String> {
        if config.name.is_empty() {
            return Err("MCP Server 名称不能为空".to_string());
        }
        // L3：工具名编码为 `mcp__<server>__<tool>`，server 名含 `__` 会破坏
        // parse_mcp_tool_name 的解析（`mcp__my__server__read_file` 会被切错），直接拒绝。
        if config.name.contains("__") {
            return Err(format!(
                "MCP Server 名称不能包含连续下划线 '__'（工具名编码限制）: {}",
                config.name
            ));
        }
        if self.servers.contains_key(&config.name) {
            return Err(format!("MCP Server '{}' already registered", config.name));
        }
        self.servers.insert(
            config.name.clone(),
            Arc::new(McpServerConnection::new(config)),
        );
        Ok(())
    }

    /// 移除一个 Server 配置（不主动停止连接，需先 stop）。
    pub fn unregister(&mut self, name: &str) -> Result<(), String> {
        match self.servers.remove(name) {
            Some(_) => Ok(()),
            None => Err(format!("MCP Server '{}' not found", name)),
        }
    }

    /// 获取指定 Server 的连接句柄（Arc clone）。
    /// commands 层应在释放 std::sync::Mutex 锁后再进行 async 操作。
    pub fn connection(&self, name: &str) -> Option<Arc<McpServerConnection>> {
        self.servers.get(name).cloned()
    }

    /// 获取所有连接句柄（Arc clone）+ 对应名称。
    pub fn connections(&self) -> Vec<(String, Arc<McpServerConnection>)> {
        self.servers
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// 全量替换配置：清空 HashMap 再注册新配置列表。
    /// **不停止现有连接**——调用方需先 stop 所有运行中的 Server。
    pub fn replace_all(&mut self, configs: Vec<McpServerConfig>) {
        self.servers.clear();
        for cfg in configs {
            let _ = self.register(cfg);
        }
    }
}

impl Default for McpServerManager {
    fn default() -> Self {
        Self::new()
    }
}

// ── 工具名前缀工具函数（纯函数，便于单测）──────────────────────────

/// 生成带 Server 前缀的工具名：`mcp__<server>__<tool>`。
pub fn make_tool_name(server: &str, tool: &str) -> String {
    format!("mcp__{}__{}", server, tool)
}

/// 从可能带前缀的工具名中提取原始工具名。
/// 若 `tool_name` 形如 `mcp__<server>__<real>` 则返回 `<real>`，否则原样返回。
pub fn strip_tool_prefix(tool_name: &str, server: &str) -> String {
    let prefix = format!("mcp__{}__", server);
    if let Some(rest) = tool_name.strip_prefix(&prefix) {
        rest.to_string()
    } else {
        tool_name.to_string()
    }
}

// ── 配置持久化辅助（纯函数，便于单测）──────────────────────────────

/// 将配置列表序列化为 JSON 字符串（存入 settings 表）。
pub fn serialize_configs(configs: &[McpServerConfig]) -> Result<String, String> {
    serde_json::to_string(configs).map_err(|e| format!("序列化 MCP 配置失败: {}", e))
}

/// 从 JSON 字符串反序列化配置列表（从 settings 表读取）。
pub fn deserialize_configs(json: &str) -> Result<Vec<McpServerConfig>, String> {
    if json.trim().is_empty() {
        return Ok(Vec::new());
    }
    serde_json::from_str(json).map_err(|e| format!("反序列化 MCP 配置失败: {}", e))
}

// ── 启动时自动重连 ──────────────────────────────────────────────

/// 从 AppState 的 settings 表读取 mcp_servers_config，自动连接所有已配置 Server。
///
/// 在 lib.rs setup 阶段调用（异步 spawn），失败时仅记录日志不阻塞启动。
/// 设计：先注册全部配置（同步，持 std::sync::Mutex 短暂），
/// 再逐个 clone Arc 句柄、释放锁、进行 async start（避免 MutexGuard 跨 await）。
pub async fn auto_connect_from_config(state: &crate::db::AppState) {
    let handles: Vec<Arc<McpServerConnection>> = {
        let db = match state.db.lock() {
            Ok(c) => c,
            Err(e) => {
                log::error!("[mcp] auto_connect db lock failed: error={}", e);
                return;
            }
        };
        let json = db
            .query_row(
                "SELECT value FROM settings WHERE key=?1",
                rusqlite::params![MCP_SERVERS_CONFIG_KEY],
                |r| r.get::<_, String>(0),
            )
            .unwrap_or_else(|e| {
                log::warn!("[mcp] auto_connect settings query failed: error={}", e);
                "[]".to_string()
            });
        drop(db);

        let configs = match deserialize_configs(&json) {
            Ok(c) => c,
            Err(e) => {
                log::error!("[mcp] auto_connect deserialize failed: error={}", e);
                return;
            }
        };

        if configs.is_empty() {
            log::info!("[mcp] auto_connect: no configured servers");
            return;
        }

        log::info!("[mcp] auto_connect: registering {} servers", configs.len());

        // 注册全部配置并取出句柄列表（同步操作，持锁期间不 await）
        let handles: Vec<Arc<McpServerConnection>> = {
            let mut mgr = match state.mcp_manager.lock() {
                Ok(m) => m,
                Err(e) => {
                    log::error!("[mcp] auto_connect manager lock failed: error={}", e);
                    return;
                }
            };
            // 注册所有配置（消费 configs）
            for cfg in configs {
                if let Err(e) = mgr.register(cfg) {
                    log::warn!("[mcp] auto_connect register failed: error={}", e);
                }
            }
            // 收集所有句柄用于后续 async start
            mgr.connections()
                .into_iter()
                .map(|(_, conn)| conn)
                .collect()
        }; // std::sync::Mutex 在此释放

        handles
    };

    // 逐个启动（不持 std::sync::Mutex）
    for conn in handles {
        let name = conn.config().name.clone();
        if let Err(e) = conn.start().await {
            log::warn!("[mcp] auto_connect start failed: name={} error={}", name, e);
        }
    }

    log::info!("[mcp] auto_connect: done");
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── 配置序列化 / 反序列化 ─────────────────────────────────

    #[test]
    fn test_serialize_empty_configs() {
        let json = serialize_configs(&[]).unwrap();
        assert_eq!(json, "[]");
    }

    #[test]
    fn test_serialize_single_stdio_config() {
        let cfg = McpServerConfig {
            name: "filesystem".to_string(),
            command: "npx".to_string(),
            args: vec![
                "-y".to_string(),
                "@modelcontextprotocol/server-filesystem".to_string(),
            ],
            env: HashMap::new(),
            transport_type: TRANSPORT_STDIO.to_string(),
            url: String::new(),
        };
        let json = serialize_configs(std::slice::from_ref(&cfg)).unwrap();
        assert!(json.contains("\"name\":\"filesystem\""));
        assert!(json.contains("\"command\":\"npx\""));
        assert!(json.contains("\"transport_type\":\"stdio\""));
        // 往返一致
        let back = deserialize_configs(&json).unwrap();
        assert_eq!(back, vec![cfg]);
    }

    #[test]
    fn test_serialize_sse_config_with_url() {
        let cfg = McpServerConfig {
            name: "remote".to_string(),
            command: String::new(),
            args: Vec::new(),
            env: HashMap::new(),
            transport_type: TRANSPORT_SSE.to_string(),
            url: "http://localhost:8080/mcp".to_string(),
        };
        let json = serialize_configs(std::slice::from_ref(&cfg)).unwrap();
        assert!(json.contains("\"url\":\"http://localhost:8080/mcp\""));
        assert!(json.contains("\"transport_type\":\"sse\""));
        let back = deserialize_configs(&json).unwrap();
        assert_eq!(back, vec![cfg]);
    }

    #[test]
    fn test_deserialize_empty_string_returns_empty_vec() {
        let cfgs = deserialize_configs("").unwrap();
        assert!(cfgs.is_empty());
    }

    #[test]
    fn test_deserialize_invalid_json_returns_err() {
        let result = deserialize_configs("not a json");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("反序列化"));
    }

    #[test]
    fn test_deserialize_backward_compat_missing_optional_fields() {
        // 旧配置可能缺少 args/env/url 字段（serde default 兜底）
        let json = r#"[{"name":"x","command":"npx","transport_type":"stdio"}]"#;
        let cfgs = deserialize_configs(json).unwrap();
        assert_eq!(cfgs.len(), 1);
        assert!(cfgs[0].args.is_empty());
        assert!(cfgs[0].env.is_empty());
        assert!(cfgs[0].url.is_empty());
    }

    // ── 工具名前缀生成 / 剥离 ───────────────────────────────

    #[test]
    fn test_make_tool_name_format() {
        assert_eq!(
            make_tool_name("filesystem", "read_file"),
            "mcp__filesystem__read_file"
        );
    }

    #[test]
    fn test_strip_tool_prefix_with_prefix() {
        assert_eq!(
            strip_tool_prefix("mcp__filesystem__read_file", "filesystem"),
            "read_file"
        );
    }

    #[test]
    fn test_strip_tool_prefix_without_prefix() {
        // 不带前缀的工具名原样返回
        assert_eq!(strip_tool_prefix("read_file", "filesystem"), "read_file");
    }

    #[test]
    fn test_strip_tool_prefix_other_server() {
        // 前缀属于其他 server，不剥离
        assert_eq!(
            strip_tool_prefix("mcp__other__read_file", "filesystem"),
            "mcp__other__read_file"
        );
    }

    // ── McpServerManager 空状态 ─────────────────────────────

    #[test]
    fn test_manager_new_is_empty() {
        let m = McpServerManager::new();
        assert!(m.list_configs().is_empty());
        assert!(!m.contains("anything"));
        assert!(m.get_config("x").is_none());
        assert!(m.connection("x").is_none());
        assert!(m.connections().is_empty());
    }

    #[test]
    fn test_manager_default_equals_new() {
        let a = McpServerManager::default();
        let b = McpServerManager::new();
        assert_eq!(a.list_configs(), b.list_configs());
    }

    // ── register / unregister / contains / connection ────────

    fn sample_config(name: &str) -> McpServerConfig {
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

    #[test]
    fn test_register_then_contains_and_get() {
        let mut m = McpServerManager::new();
        let cfg = sample_config("fs");
        m.register(cfg.clone()).unwrap();
        assert!(m.contains("fs"));
        assert_eq!(m.get_config("fs"), Some(cfg));
        assert_eq!(m.list_configs().len(), 1);
    }

    #[test]
    fn test_register_duplicate_returns_error() {
        let mut m = McpServerManager::new();
        m.register(sample_config("fs")).unwrap();
        let err = m.register(sample_config("fs")).unwrap_err();
        assert!(err.contains("already registered"), "错误信息: {}", err);
        assert!(err.contains("'fs'"), "错误信息: {}", err);
    }

    #[test]
    fn test_connection_returns_handle_after_register() {
        let mut m = McpServerManager::new();
        m.register(sample_config("fs")).unwrap();
        let conn = m.connection("fs").expect("应返回句柄");
        assert_eq!(conn.config().name, "fs");
    }

    #[test]
    fn test_connection_returns_none_for_missing() {
        let m = McpServerManager::new();
        assert!(m.connection("nope").is_none());
    }

    #[test]
    fn test_connections_returns_all_handles() {
        let mut m = McpServerManager::new();
        m.register(sample_config("a")).unwrap();
        m.register(sample_config("b")).unwrap();
        let hs = m.connections();
        assert_eq!(hs.len(), 2);
        let names: Vec<_> = hs.iter().map(|(n, _)| n.as_str()).collect();
        assert!(names.contains(&"a"));
        assert!(names.contains(&"b"));
    }

    #[test]
    fn test_unregister_existing_succeeds() {
        let mut m = McpServerManager::new();
        m.register(sample_config("fs")).unwrap();
        m.unregister("fs").unwrap();
        assert!(!m.contains("fs"));
    }

    #[test]
    fn test_unregister_missing_returns_error() {
        let mut m = McpServerManager::new();
        let err = m.unregister("nope").unwrap_err();
        assert!(err.contains("not found"), "错误信息: {}", err);
    }

    // ── replace_all ──────────────────────────────────────────

    #[test]
    fn test_replace_all_clears_existing_and_registers_new() {
        let mut m = McpServerManager::new();
        m.register(sample_config("old")).unwrap();
        m.replace_all(vec![sample_config("new")]);
        assert!(!m.contains("old"));
        assert!(m.contains("new"));
    }

    #[test]
    fn test_replace_all_with_empty_clears_all() {
        let mut m = McpServerManager::new();
        m.register(sample_config("a")).unwrap();
        m.register(sample_config("b")).unwrap();
        m.replace_all(Vec::new());
        assert!(m.list_configs().is_empty());
    }

    // ── McpServerConnection 空状态（不依赖真实子进程）────────

    #[tokio::test]
    async fn test_connection_is_running_false_before_start() {
        let conn = McpServerConnection::new(sample_config("fs"));
        assert!(!conn.is_running().await);
    }

    #[tokio::test]
    async fn test_connection_list_tools_empty_before_start() {
        let conn = McpServerConnection::new(sample_config("fs"));
        let tools = conn.list_tools().await;
        assert!(tools.is_empty());
    }

    #[tokio::test]
    async fn test_connection_stop_before_start_returns_not_running_error() {
        let conn = McpServerConnection::new(sample_config("fs"));
        let err = conn.stop().await.unwrap_err();
        assert!(err.contains("not running"), "错误信息: {}", err);
    }

    #[tokio::test]
    async fn test_connection_call_tool_before_start_returns_not_running_error() {
        let conn = McpServerConnection::new(sample_config("fs"));
        let err = conn
            .call_tool("read_file", serde_json::Value::Null)
            .await
            .unwrap_err();
        assert!(err.contains("not running"), "错误信息: {}", err);
    }

    // ── start 错误路径 ───────────────────────────────────────

    /// 配置不存在的命令，start 应返回错误且错误信息包含命令名。
    #[tokio::test]
    async fn test_start_with_missing_command_returns_error_with_command_name() {
        let conn = McpServerConnection::new(McpServerConfig {
            name: "broken".to_string(),
            command: "this-command-does-not-exist-12345".to_string(),
            args: Vec::new(),
            env: HashMap::new(),
            transport_type: TRANSPORT_STDIO.to_string(),
            url: String::new(),
        });
        let err = conn.start().await.unwrap_err();
        assert!(
            err.contains("this-command-does-not-exist-12345"),
            "错误信息应包含命令名: {}",
            err
        );
        // start 失败后仍应为未运行状态
        assert!(!conn.is_running().await);
    }

    /// 配置不支持的传输类型，start 应返回错误。
    #[tokio::test]
    async fn test_start_with_unsupported_transport_returns_error() {
        let conn = McpServerConnection::new(McpServerConfig {
            name: "bad".to_string(),
            command: "echo".to_string(),
            args: Vec::new(),
            env: HashMap::new(),
            transport_type: "ws".to_string(), // 不支持
            url: String::new(),
        });
        let err = conn.start().await.unwrap_err();
        assert!(err.contains("不支持的传输类型"), "错误信息: {}", err);
    }

    /// sse 模式但 url 为空，start 应返回错误。
    #[tokio::test]
    async fn test_start_sse_without_url_returns_error() {
        let conn = McpServerConnection::new(McpServerConfig {
            name: "bad".to_string(),
            command: String::new(),
            args: Vec::new(),
            env: HashMap::new(),
            transport_type: TRANSPORT_SSE.to_string(),
            url: String::new(),
        });
        let err = conn.start().await.unwrap_err();
        assert!(err.contains("未提供 url"), "错误信息: {}", err);
    }

    // ── 配置等价性 ───────────────────────────────────────────

    #[test]
    fn test_config_equality() {
        let a = sample_config("x");
        let b = sample_config("x");
        assert_eq!(a, b);
    }

    #[test]
    fn test_config_name_difference() {
        let a = sample_config("x");
        let b = sample_config("y");
        assert_ne!(a, b);
    }

    // ── 集成测试（需真实 MCP Server，CI 跳过）─────────────────
    //
    // 本地手动运行：
    //   cargo test --lib -- --ignored mcp::
    //
    // 前置条件：
    //   - Node.js + npx 可用
    //   - 网络可达 npm registry（首次下载 @modelcontextprotocol/server-filesystem）

    /// Happy path：启动 filesystem MCP Server，list_tools 返回非空工具列表。
    #[tokio::test]
    #[ignore]
    async fn integration_start_filesystem_server_and_list_tools() {
        let conn = McpServerConnection::new(McpServerConfig {
            name: "filesystem".to_string(),
            command: "npx".to_string(),
            args: vec![
                "-y".to_string(),
                "@modelcontextprotocol/server-filesystem".to_string(),
                std::env::temp_dir().to_string_lossy().to_string(),
            ],
            env: HashMap::new(),
            transport_type: TRANSPORT_STDIO.to_string(),
            url: String::new(),
        });
        conn.start().await.unwrap();
        assert!(conn.is_running().await);

        let tools = conn.list_tools().await;
        assert!(!tools.is_empty(), "应发现至少一个工具");
        // 工具名应带 server 前缀
        assert!(
            tools
                .iter()
                .any(|t| t.name.starts_with("mcp__filesystem__")),
            "工具名应带 mcp__filesystem__ 前缀: {:?}",
            tools.iter().map(|t| &t.name).collect::<Vec<_>>()
        );

        conn.stop().await.unwrap();
        assert!(!conn.is_running().await);
    }

    /// 完整生命周期：start -> list -> call_tool -> stop。
    #[tokio::test]
    #[ignore]
    async fn integration_full_lifecycle_call_tool() {
        let conn = McpServerConnection::new(McpServerConfig {
            name: "fs".to_string(),
            command: "npx".to_string(),
            args: vec![
                "-y".to_string(),
                "@modelcontextprotocol/server-filesystem".to_string(),
                std::env::temp_dir().to_string_lossy().to_string(),
            ],
            env: HashMap::new(),
            transport_type: TRANSPORT_STDIO.to_string(),
            url: String::new(),
        });
        conn.start().await.unwrap();

        // 调用 list_allowed_directories（filesystem server 内置工具）
        let result = conn
            .call_tool("list_allowed_directories", serde_json::Value::Null)
            .await
            .unwrap();
        assert!(!result.is_empty(), "工具调用应返回非空结果");

        conn.stop().await.unwrap();
    }
}
