---
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
execution: code
title: "feat: 融合 nanobot 核心能力 — MCP Client + 飞书 Agent 工具 + Dream 长期记忆"
type: feat
origin: "nanobot 功能评估分析（策略 C：功能级借鉴，选择性实现）"
product_contract_source: ce-plan-bootstrap
date: 2026-07-16
sequence: 003
---

# feat: 融合 nanobot 核心能力 — MCP Client + 飞书 Agent 工具 + Dream 长期记忆

## Goal Capsule

将 nanobot 项目三个 P0 核心能力（MCP 工具生态接入、飞书 API Agent 工具、Dream 长期记忆自动整合）融入 Personal OS，在 Rust + Tauri 技术栈内原生实现，不引入 Python 子进程。

**核心价值**：
- Agent 可连接外部 MCP Server，接入无限工具生态（文件系统、数据库、浏览器、Git 等）
- Agent 可调用飞书 API 发送消息/查询审批/读取文档，实现工作流自动化
- 对话历史定期自动整合为结构化记忆，跨会话保持上下文

**技术栈约束**：Rust + Tauri 2.x + SQLite + React/SemiDesign/TypeScript

## Problem Frame

当前 Personal OS 的 Agent Loop（loop_runner.rs ~200 行）已有 HTTP Provider、5 个 in-process 工具、对话历史持久化等核心能力，但缺少：

1. **外部工具生态**：当前 5 个工具硬编码在 tools.rs，无法接入 MCP Server 生态
2. **外部系统集成**：Agent 无法与飞书等办公平台交互
3. **长期记忆**：对话历史只保留最近 50 条（load_recent_messages），缺乏跨会话记忆整合机制

nanobot 在这三个方面有成熟方案，但技术栈不兼容（Python vs Rust）。本计划借鉴 nanobot 的设计理念，在 Rust 端原生实现等价能力。

## Requirements

- **R1** MCP Client：Agent Loop 可连接外部 MCP Server（stdio + SSE 传输），动态发现并注册 MCP 工具
- **R2** MCP 配置管理：用户可配置多个 MCP Server（名称、命令、参数、环境变量），配置持久化到 settings 表
- **R3** MCP 工具生命周期：MCP Server 启动/停止/重连，工具列表变更时 Agent 感知
- **R4** 飞书 API Client：认证（app_access_token 获取与刷新）、消息发送、审批查询
- **R5** 飞书 Agent 工具：Agent 可调用 `feishu_send_message`、`feishu_list_approvals`、`feishu_read_doc` 工具
- **R6** 飞书配置管理：app_id/app_secret/encrypt_key 持久化到 settings 表，支持测试连接
- **R7** Dream 记忆引擎：定期整合最近 N 条对话历史，生成结构化记忆条目写入 learnings 表
- **R8** Dream 调度：后台定时任务（类似 Sentinel watcher），可配置触发间隔和开关
- **R9** 前端配置 UI：Settings 模块新增 MCP/飞书/Dream 三个配置面板

## Key Technical Decisions

### KTD1: 使用官方 Rust MCP SDK `rmcp` v2.2.0

**决策**：引入 `rmcp` crate（modelcontextprotocol/rust-sdk 官方实现），而非手写 MCP JSON-RPC 协议。

**理由**：
- 官方维护，协议规范跟进及时（支持 2025-11-25 规范）
- 已封装 stdio/SSE 传输层、工具发现、JSON-RPC 消息处理
- 手写 MCP 协议约需 1500+ 行代码，且需持续跟进规范更新
- rmcp 基于 tokio，与项目现有 async 生态一致

**风险**：新增 ~2 个 crate 依赖，编译时间增加 ~30s。

### KTD2: MCP Server 管理器作为 AppState 扩展

**决策**：在 AppState 中新增 `mcp_manager: Arc<Mutex<McpServerManager>>` 字段，管理所有已连接的 MCP Server 连接句柄。

**理由**：
- MCP Server 是长连接（stdio 子进程或 SSE 长连接），生命周期需跨命令复用
- AppState 已是 `Send + Sync`（`Mutex<Connection>` 模式），扩展一致
- Agent Loop 通过 `state.mcp_manager` 获取动态工具列表和调用入口

### KTD3: 飞书 API 使用 reqwest 直接调用

**决策**：飞书 API Client 使用项目已有的 `reqwest` crate 直接调用 REST API，不引入飞书官方 SDK。

**理由**：
- 飞书官方无 Rust SDK
- 项目已有 reqwest 依赖（HttpProvider 使用）
- 飞书 REST API 规范清晰，认证流程简单（app_id + app_secret → app_access_token）
- 仅需封装 3 个 API（发消息、查审批、读文档），不值得引入重型依赖

### KTD4: Dream 作为 tokio::spawn 后台任务

**决策**：Dream 记忆整合引擎作为 `tokio::spawn` 后台任务运行，类似 `start_sentinel_watcher` 模式。

**理由**：
- Sentinel watcher 已验证了后台任务 + Notify 唤醒模式
- Dream 不需要独立进程，与 Sentinel 共享 AppState
- 定时触发（默认每 6 小时）+ 手动触发（前端按钮）

### KTD5: Dream 生成的记忆写入现有 learnings 表

**决策**：Dream 引擎生成的记忆条目写入现有 `learnings` 表，`source_file` 字段标记为 `dream`。

**理由**：
- learnings 表已有完整的 CRUD + FTS5 索引基础设施
- 避免新建表和重复的检索逻辑
- 前端 Memory 模块已有 Learning 列表展示，Dream 生成的记忆自然融入

## Implementation Units

### U1. MCP Client 基础设施

**Goal**: 集成 rmcp SDK，实现 MCP Server 连接管理器和配置持久化。

**Requirements**: R1, R2, R3

**Dependencies**: 无

**Files**:
- Create: `src-tauri/src/agent/mcp.rs` — MCP Server 管理器
- Modify: `src-tauri/src/agent/mod.rs` — 注册 mcp 模块
- Modify: `src-tauri/src/db.rs` — settings 默认值 `mcp_servers_config`
- Modify: `src-tauri/Cargo.toml` — 添加 rmcp 依赖
- Test: `src-tauri/src/agent/mcp.rs` — 单元测试

**Approach**:
1. 在 Cargo.toml 添加 `rmcp = { version = "2", features = ["client", "transport-child-process", "transport-sse"] }`
2. 定义 `McpServerConfig` 结构：`{ name, command, args, env, transport_type: "stdio"|"sse", url }`
3. 定义 `McpServerManager` 结构：管理 `HashMap<String, McpServerConnection>`
4. `McpServerConnection` 封装 rmcp client 句柄 + 工具列表缓存
5. 实现 `start_server(config) -> Result<(), String>`：启动 MCP Server 并发现工具
6. 实现 `stop_server(name) -> Result<(), String>`：停止 MCP Server
7. 实现 `list_all_tools() -> Vec<ToolSpec>`：聚合所有已连接 MCP Server 的工具
8. 实现 `call_tool(server_name, tool_name, args) -> Result<String, String>`：调用指定 MCP Server 的工具
9. 在 AppState 新增 `mcp_manager: Arc<Mutex<McpServerManager>>` 字段
10. 在 lib.rs 启动时从 settings 读取 `mcp_servers_config` 并自动连接已配置的 server

**Patterns to follow**:
- `src-tauri/src/agent/sentinel.rs` — 后台任务 + AppState 集成模式
- `src-tauri/src/adapter/http.rs` — reqwest + async 模式
- `src-tauri/src/commands/system.rs` — settings 读写模式（get_provider_config/set_provider_config）

**Test scenarios**:
- Happy path: 配置一个 stdio MCP Server（如 `npx -y @modelcontextprotocol/server-filesystem`），start_server 成功，list_all_tools 返回非空工具列表
- Edge case: 配置不存在的命令，start_server 返回错误，错误信息包含命令名
- Edge case: 重复 start 同名 server，第二次返回 "already running" 错误
- Error path: MCP Server 进程崩溃后，call_tool 返回连接错误
- Integration: start_server → list_all_tools → call_tool → stop_server 完整生命周期

**Verification**: MCP Server 配置可持久化到 settings 表，重启应用后自动重连已配置的 server。

---

### U2. MCP 工具动态注册到 Agent Loop

**Goal**: Agent Loop 的工具列表动态合并 MCP 工具，dispatch 支持路由到 MCP Server。

**Requirements**: R1, R3

**Dependencies**: U1

**Files**:
- Modify: `src-tauri/src/agent/tools.rs` — `list_tools()` 合并 MCP 工具，`dispatch()` 路由 MCP 调用
- Modify: `src-tauri/src/agent/loop_runner.rs` — 传入 mcp_manager 引用
- Test: `src-tauri/src/agent/tools.rs` — 单元测试

**Approach**:
1. 修改 `list_tools()` 签名为 `list_tools(mcp_manager: &McpServerManager) -> Vec<ToolSpec>`，合并内置 5 个工具 + MCP 动态工具
2. MCP 工具名加前缀 `mcp__{server_name}__{tool_name}` 避免与内置工具冲突
3. 修改 `dispatch()` 签名为 `dispatch(state: &AppState, call: &ToolCall).await`，增加对 `mcp__` 前缀工具的路由
4. MCP 工具调用通过 `state.mcp_manager.lock().call_tool(server, tool, args)` 执行
5. 在 loop_runner.rs 中 `list_tools(&mcp_manager)` 获取合并后的完整工具列表传给 Provider

**Patterns to follow**:
- `src-tauri/src/agent/tools.rs` 现有 `dispatch_*` 函数模式 — 返回 JSON 字符串
- `src-tauri/src/agent/types.rs` `ToolSpec` 结构 — MCP 工具转换为 ToolSpec

**Test scenarios**:
- Happy path: MCP Server 已连接，list_tools 返回内置工具 + MCP 工具，MCP 工具名有 `mcp__` 前缀
- Integration: Agent Loop 收到 `mcp__filesystem__read_file` 调用，dispatch 路由到 MCP Server，返回文件内容
- Edge case: MCP Server 未连接时调用其工具，返回 "MCP server not connected" 错误
- Error path: MCP Server 超时，dispatch 返回超时错误，Agent Loop 继续执行

**Verification**: Agent 对话中提到 "读取 ~/.config/下的文件"，Agent 自动选择 `mcp__filesystem__read_file` 工具执行。

---

### U3. 飞书 API Client

**Goal**: 实现飞书开放平台 API Client，支持认证、消息发送、审批查询。

**Requirements**: R4, R6

**Dependencies**: 无

**Files**:
- Create: `src-tauri/src/adapter/feishu.rs` — 飞书 API Client
- Modify: `src-tauri/src/adapter/mod.rs` — 注册 feishu 模块
- Modify: `src-tauri/src/db.rs` — settings 默认值 `feishu_app_config`
- Test: `src-tauri/src/adapter/feishu.rs` — 单元测试

**Approach**:
1. 定义 `FeishuConfig` 结构：`{ app_id, app_secret, encrypt_key, verification_token }`
2. 定义 `FeishuClient` 结构：持有 reqwest::Client + token 缓存（`app_access_token` + 过期时间）
3. 实现 `get_app_access_token() -> Result<String, String>`：调用 `https://open.feishu.cn/open-apis/auth/v3/app_access_token/internal`，token 缓存到内存，过期前 5 分钟自动刷新
4. 实现 `send_message(receive_id_type, receive_id, msg_type, content) -> Result<String, String>`：调用 `/open-apis/im/v1/messages` 发送消息
5. 实现 `list_approvals(user_id, limit) -> Result<Vec<ApprovalInstance>, String>`：调用 `/open-apis/approval/v4/instances` 查询审批列表
6. 实现 `read_doc(doc_token) -> Result<String, String>`：调用 `/open-apis/docx/v1/documents/{doc_token}/raw_content` 读取文档内容
7. 实现 `test_connection(config) -> Result<String, String>`：验证 app_id/app_secret 并返回租户名称
8. 配置存储：settings 表 key=`feishu_app_config`，JSON 序列化

**Patterns to follow**:
- `src-tauri/src/adapter/http.rs` — reqwest + async HTTP 模式
- `src-tauri/src/commands/system.rs` — `get_provider_config`/`set_provider_config` 配置读写模式

**Test scenarios**:
- Happy path: 有效 app_id/app_secret，get_app_access_token 返回非空 token
- Happy path: send_message 发送文本消息到指定用户，返回 message_id
- Edge case: token 过期后自动刷新，第二次调用 get_app_access_token 返回新 token
- Error path: 无效 app_id，test_connection 返回 "invalid app_id or app_secret"
- Error path: API 返回 429 限流，错误信息包含 "rate limit exceeded"

**Verification**: 飞书配置可持久化，test_connection 成功返回租户名称。

---

### U4. 飞书 Agent 工具集成

**Goal**: 将飞书 API 封装为 3 个 Agent 工具，注册到 tools.rs。

**Requirements**: R5

**Dependencies**: U3

**Files**:
- Modify: `src-tauri/src/agent/tools.rs` — 新增 feishu 工具注册和 dispatch
- Modify: `src-tauri/src/commands/system.rs` — 新增 `get_feishu_config`/`set_feishu_config`/`test_feishu_connection` 命令
- Modify: `src-tauri/src/lib.rs` — 注册新 Tauri 命令
- Test: `src-tauri/src/agent/tools.rs` — feishu 工具 dispatch 测试

**Approach**:
1. 在 `list_tools()` 中根据飞书配置是否有效，动态添加 3 个工具：
   - `feishu_send_message`：参数 `{ receive_id_type, receive_id, msg_type, content }`
   - `feishu_list_approvals`：参数 `{ user_id, limit? }`
   - `feishu_read_doc`：参数 `{ doc_token }`
2. 在 `dispatch()` 中新增 `feishu_send_message` / `feishu_list_approvals` / `feishu_read_doc` 分支
3. 飞书配置无效时（app_id 为空），不注册这 3 个工具，Agent 不会尝试调用
4. 新增 Tauri 命令：`get_feishu_config` / `set_feishu_config` / `test_feishu_connection`

**Patterns to follow**:
- `src-tauri/src/agent/tools.rs` 现有 `dispatch_list_projects` 函数模式
- `src-tauri/src/commands/system.rs` `get_provider_config`/`set_provider_config` 模式

**Test scenarios**:
- Happy path: 飞书配置有效，list_tools 包含 3 个 feishu 工具
- Happy path: dispatch `feishu_send_message` 成功发送，返回 message_id
- Edge case: 飞书配置无效（app_id 为空），list_tools 不包含 feishu 工具
- Error path: dispatch `feishu_read_doc` 传入无效 doc_token，返回错误信息
- Integration: Agent 对话中 "给张三发飞书消息说项目延期"，Agent 自动选择 `feishu_send_message`

**Verification**: Agent 对话中可自然语言触发飞书工具调用。

---

### U5. Dream 记忆整合引擎

**Goal**: 实现定期对话历史整合引擎，生成结构化记忆写入 learnings 表。

**Requirements**: R7, R8

**Dependencies**: 无

**Files**:
- Create: `src-tauri/src/agent/dream.rs` — Dream 引擎
- Modify: `src-tauri/src/agent/mod.rs` — 注册 dream 模块
- Modify: `src-tauri/src/db.rs` — settings 默认值 `dream_enabled`/`dream_interval_hours`
- Modify: `src-tauri/src/commands/memory.rs` — 新增 `trigger_dream`/`get_dream_status` 命令
- Modify: `src-tauri/src/lib.rs` — 注册新 Tauri 命令 + 启动 dream watcher
- Test: `src-tauri/src/agent/dream.rs` — 单元测试

**Approach**:
1. 定义 `DreamEngine` 结构：持有对 AppState 的引用
2. 实现 `run_dream_cycle(app: &AppHandle).await`：
   a. 从 chat_messages 表加载最近 100 条消息（`load_recent_messages`）
   b. 找出上次 Dream 整合后的新消息（记录上次整合的 seq）
   c. 构建 Prompt：要求 AI 从对话中提取关键知识/决策/偏好/事实
   d. 调用 HttpProvider（复用现有 `first_available_provider` 或 HTTP 配置）
   e. 解析 AI 返回的 JSON：`[{ title, content, tags }]`
   f. 批量写入 learnings 表，`source_file` 字段标记为 `dream`
   g. 更新 settings `dream_last_seq` 为当前最大 seq
3. 实现 `start_dream_watcher(app: &AppHandle)`：
   a. `tokio::spawn` 后台任务
   b. 读取 `dream_enabled` 和 `dream_interval_hours` 配置
   c. 使用 `tokio::time::interval` 定时触发
   d. 类似 `start_sentinel_watcher` 的 Notify 唤醒模式
4. 新增命令：`trigger_dream`（手动触发）、`get_dream_status`（上次运行时间/状态）

**Dream Prompt 设计**：
```
你是 Personal OS 的记忆整合引擎。请从以下对话历史中提取值得长期记住的信息：
1. 用户的关键偏好和习惯
2. 重要决策及其理由
3. 学到的新知识或技能
4. 项目相关的重要事实

输出 JSON 数组，每项格式：{ "title": "简短标题", "content": "详细内容", "tags": ["标签1"] }
如果没有值得记住的信息，返回空数组 []。
```

**Patterns to follow**:
- `src-tauri/src/agent/sentinel.rs` — 后台 watcher + Notify + spawn_blocking 模式
- `src-tauri/src/commands/chat.rs` — `load_recent_messages` / `save_messages` 模式
- `src-tauri/src/wiki/ingest.rs` — AI 输出 JSON 解析模式（`parse_ai_output`）

**Test scenarios**:
- Happy path: 有 50 条新消息，Dream 生成 3 条记忆写入 learnings 表，source_file=dream
- Happy path: 无新消息（seq <= dream_last_seq），Dream 跳过，不调用 AI
- Edge case: AI 返回空数组（无值得记住的信息），learnings 表不变
- Error path: AI 返回非 JSON，Dream 记录错误日志，不写入任何记忆
- Error path: 无可用 AI Provider，Dream 返回错误并跳过本轮
- Integration: Dream 运行后，前端 Memory 模块可看到 source_file=dream 的新条目

**Verification**: Dream 运行后 learnings 表新增条目，前端 Memory 模块可见。

---

### U6. 前端配置 UI 与 Tauri 命令注册

**Goal**: Settings 模块新增 MCP/飞书/Dream 三个配置面板，暴露所有新命令。

**Requirements**: R2, R6, R8, R9

**Dependencies**: U1, U3, U5

**Files**:
- Modify: `src/modules/settings/` — 新增三个配置面板组件
- Modify: `src/services/tauri.ts` — 新增 Tauri 命令调用函数
- Modify: `src/types/index.ts` — 新增 McpServerConfig/FeishuConfig/DreamConfig 类型
- Modify: `src-tauri/src/lib.rs` — 注册所有新命令
- Test: `src/modules/settings/SettingsModule.test.tsx` — 配置面板测试

**Approach**:
1. 新增类型定义（src/types/index.ts）：
   - `McpServerConfig { name, command, args, env, transport_type, url }`
   - `FeishuConfig { app_id, app_secret, encrypt_key, verification_token }`
   - `DreamConfig { enabled, interval_hours, last_seq, last_run_at }`
2. 新增 Tauri 命令调用（src/services/tauri.ts）：
   - MCP：`mcpListServers` / `mcpStartServer` / `mcpStopServer` / `mcpGetTools` / `mcpSetConfig` / `mcpGetConfig`
   - 飞书：`getFeishuConfig` / `setFeishuConfig` / `testFeishuConnection`
   - Dream：`triggerDream` / `getDreamStatus` / `getDreamConfig` / `setDreamConfig`
3. Settings 模块新增三个 Tab/面板：
   - **MCP Server 管理**：列表展示已配置 server + 添加/删除/启停按钮 + 工具列表查看
   - **飞书集成**：app_id/app_secret 输入 + 测试连接按钮 + 连接状态显示
   - **Dream 记忆**：开关 + 间隔小时输入 + 手动触发按钮 + 上次运行时间/状态
4. 在 lib.rs 注册所有新命令到 `generate_handler!`

**Patterns to follow**:
- `src/modules/settings/` 现有面板 — SemiDesign Form 组件模式
- `src/services/tauri.ts` `safeInvoke` 模式

**Test scenarios**:
- Happy path: MCP 面板添加一个 server 配置，保存后列表显示
- Happy path: 飞书面板输入配置，点击测试连接，显示成功状态
- Happy path: Dream 面板开启开关，点击手动触发，显示运行中状态
- Edge case: MCP server 配置缺少必填字段，保存按钮禁用
- Edge case: 飞书 app_secret 为空，测试连接按钮禁用

**Verification**: 三个配置面板可正常使用，配置持久化到后端。

---

## Verification Contract

| 需求 | 验证方式 | 通过标准 |
|------|----------|----------|
| R1 MCP Client | U1 单元测试 + 集成测试 | 连接 stdio MCP Server，发现工具，调用成功 |
| R2 MCP 配置 | U6 前端测试 | 配置保存后重启应用，server 自动重连 |
| R3 MCP 生命周期 | U1 单元测试 | start/stop/crash 重连机制正常 |
| R4 飞书 API | U3 单元测试 | 认证、发消息、查审批、读文档均可调用 |
| R5 飞书工具 | U2+U4 集成测试 | Agent 对话中自然语言触发飞书工具 |
| R6 飞书配置 | U6 前端测试 | 配置持久化 + 测试连接 |
| R7 Dream 引擎 | U5 单元测试 | 整合对话历史生成记忆条目 |
| R8 Dream 调度 | U5+U6 集成测试 | 定时触发 + 手动触发 + 开关控制 |
| R9 前端 UI | U6 前端测试 | 三个面板可操作 |

## Definition of Done

- [ ] U1-U6 全部实现，单元测试通过
- [ ] `cargo test --lib` 全部通过（新增测试 + 现有 134 个不回归）
- [ ] `cargo build --release` 0 error 0 warning
- [ ] `npx vitest run` 全部通过
- [ ] MCP：可连接 `npx -y @modelcontextprotocol/server-filesystem` 并调用其工具
- [ ] 飞书：配置有效 app_id/app_secret 后 Agent 可发送消息
- [ ] Dream：手动触发后 learnings 表新增条目，前端 Memory 可见

## Scope Boundaries

### In Scope
- MCP Client（stdio + SSE 传输）
- 飞书 API Client（发消息/查审批/读文档）
- Dream 记忆引擎（定期整合 + 手动触发）
- 前端配置 UI

### Deferred for Later
- 飞书消息接收频道（飞书 → Agent 触发，本期只做 Agent → 飞书工具调用方向）
- MCP Resources 和 Prompts 支持（本期只做 Tools）
- Dream 记忆的向量检索（本期用 FTS5 全文检索，向量检索后续）
- OpenAI 兼容 API 对外暴露
- 子代理（subagents）
- 图像生成工具
- Python SDK

### Outside This Product's Identity
- 不引入 Python 子进程（保持纯 Rust + Tauri）
- 不做 Gateway 模式（保持桌面应用定位）
- 不直接融合 nanobot 代码（仅借鉴设计理念）

## Risks & Dependencies

| 风险 | 影响 | 缓解 |
|------|------|------|
| rmcp crate 编译时间增加 | ~30s | 可接受，MCP 生态价值大于编译成本 |
| MCP Server 子进程管理复杂 | 进程泄漏 | 参考 Sentinel 的 spawn_blocking 模式，drop 时自动 kill |
| 飞书 API 限流 | 429 错误 | 指数退避重试 + 错误信息透传给 Agent |
| Dream AI 输出格式不稳定 | JSON 解析失败 | 容错解析（参考 wiki ingest 的 parse_ai_output）+ 空结果降级 |
| MCP stdio 传输在 Windows 的编码问题 | 中文乱码 | rmcp SDK 已处理 UTF-8，额外做编码归一化 |

## Dependencies

- `rmcp` v2.2.0+（官方 Rust MCP SDK）
- `reqwest`（已有，飞书 API Client 复用）
- `tokio`（已有，Dream watcher 复用）
- `serde_json`（已有，配置序列化复用）

## Sources & Research

- nanobot 架构文档：https://github.com/HKUDS/nanobot/blob/main/docs/architecture.md
- nanobot 概念文档：https://github.com/HKUDS/nanobot/blob/main/docs/concepts.md
- MCP 官方规范：https://spec.modelcontextprotocol.io/specification/2025-11-25
- rmcp Rust SDK：https://crates.io/crates/rmcp
- 飞书开放平台 API：https://open.feishu.cn/document/server-docs/
