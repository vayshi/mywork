---
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
execution: code
product_contract_source: ce-plan-bootstrap
title: "fix: HTTP API + Agent 迁移缺陷修复"
date: 2026-07-16
type: fix
status: planning
---

# HTTP API + Agent 迁移缺陷修复计划

## Summary

上一轮完成了 HTTP API + 轻量 Agent 迁移（U1-U6），全盘复查发现 15 项核心 P1 级缺陷与 40+ 个 P2 级缺陷，集中在三协议映射正确性、Agent Loop 时序、对话历史持久化、Sentinel 并发阻塞、安全脱敏五个方面。本计划聚焦 P1 级缺陷修复，确保核心功能可用；P2 级缺陷归入 Deferred。

## Problem Frame

迁移后的实现在编译和单测层面通过，但深度复查发现：

- **协议正确性**：Anthropic 多工具调用触发角色不交替 400；Gemini functionResponse 角色与 name 错误导致工具调用链路完全不可用；SSE 不兼容 `\r\n\r\n` 经代理时卡死。
- **Agent Loop 时序**：历史消息双重加载引发 race condition；同事务时间戳相同导致排序错乱；tool_result 手工 JSON 转义不安全；CLI 回退吞掉错误。
- **对话历史**：`created_at` UTC 字符串被前端当本地时间解析偏移 8h；历史加载与 sendMessage 竞态导致用户消息丢失。
- **Sentinel 并发**：scan/persist 持有 DB 锁时间过长，与 Agent Loop 的 dispatch 互相阻塞。
- **安全脱敏**：Gemini API Key 在 URL 中暴露，错误日志明文记录 url 导致 Key 落盘；HTTP 错误响应 body 可能回显敏感头。

## Requirements

- **R1**: Anthropic 多工具调用必须合并 tool_result 到单条 user 消息，满足角色交替约束。
- **R2**: Gemini functionResponse 必须使用 user 角色，name 字段使用函数名而非 tool_call_id。
- **R3**: SSE 解析必须兼容 `\r\n\r\n` 分隔符，多行 `data:` 必须按规范拼接。
- **R4**: HTTP 错误响应必须读取 body 返回具体错误信息。
- **R5**: Agent Loop 历史消息只加载一次，避免 race condition。
- **R6**: 对话历史排序必须稳定（不受同时间戳影响）。
- **R7**: tool_result 必须用 serde_json 构造，避免手工转义缺陷。
- **R8**: CLI 回退必须返回 execute 错误并 emit 给用户。
- **R9**: dispatch 必须改为 async fn 签名以适配 Agent Loop 的 async 上下文（内部仍为同步 DB 查询，因 dispatch 操作均为毫秒级轻量查询）。
- **R10**: `created_at` 时区必须前后端一致，显示正确。
- **R11**: 前端历史加载必须防止与 sendMessage 竞态。
- **R12**: Sentinel 的 DB 密集操作必须用 spawn_blocking 包裹，不阻塞 IPC。
- **R13**: HTTP 错误响应 body 读取后必须脱敏 API Key 模式再返回；错误日志中的 url 必须脱敏 query 参数。

## Key Technical Decisions

### KTD1: tool_result 合并策略
Anthropic 要求 user/assistant 角色交替。同一轮多个 tool_result 必须合并到单条 `{"role":"user","content":[{tool_result_1},{tool_result_2},...]}` 消息中。在 `message_to_anthropic` 中检测连续 tool 消息并合并 content 数组。

### KTD2: Gemini functionResponse 修正
- `role`: tool 消息映射为 `user`（非 model），因为函数结果由调用方提供。
- `name`: 从 Message 结构中取函数名。当前 `tool_call_id` 存的是 LLM 调用 ID，需额外存储函数名。方案：在 dispatch 时将函数名写入 `tool_call_id`（Gemini 不需要 call_id 匹配，只需 name 匹配），或扩展 Message 增加 `tool_name` 字段。选择后者更清晰。

### KTD3: 对话历史排序
`chat_messages` 表增加 `seq INTEGER` 自增列，`load_recent_messages` 和 `list_chat_messages` 按 `seq ASC` 排序。`save_messages` 时按 messages 数组顺序设置 seq（事务内 `SELECT COALESCE(MAX(seq),0)+rownum`）。

### KTD4: dispatch 异步化
经可行性评审确认 `AppState` 实际是 `Send + Sync`（`Mutex<Connection>: Send+Sync`，`AtomicBool`/`Notify` 均为 Send+Sync），但 `state: &AppState` 引用不满足 `spawn_blocking` 的 `'static` 约束。采用方案 A（最小改动）：dispatch 改为 `async fn` 签名但内部直接 `state.db.lock()` 同步执行 DB 查询。理由：dispatch_* 内部均为毫秒级轻量查询，不构成真正的 runtime 阻塞。签名改为 async 仅为未来扩展预留，不引入 spawn_blocking 复杂度。

### KTD5: 时区统一
`chat_messages.created_at` 改用 `datetime('now','localtime')`，与 `risk_findings` 一致。前端 `new Date(r.created_at)` 解析本地时间字符串正确。旧数据（如有）无需迁移，因为是新表。

### KTD6: 前端竞态防护
useChat.ts 增加 `historyLoaded` ref 标志，`sendMessage` 在历史未加载完成时等待（或直接拒绝并提示）。更简洁方案：用 AbortController 在组件卸载时取消 fetch。

## Scope Boundaries

### In Scope
- HTTP Provider 三协议映射正确性修复（Anthropic 多工具、Gemini functionResponse、SSE 兼容）
- Agent Loop 时序与错误处理修复
- 对话历史持久化时区与排序修复
- 前端竞态防护
- Tools dispatch 异步化
- Sentinel DB 操作 spawn_blocking 包裹

### Out of Scope
- P2 级健壮性改进（max_tokens 可配置、重试逻辑、API Key header 化等）
- `/decompose`、`/analyze` 切换到 HTTP Provider（独立后续工作）
- sentinel.rs 的 TOCTOU 竞态（需重构 persist_findings，独立后续工作）
- scan_project_risks 的 N+1 查询优化（性能改进，独立后续工作）

### Deferred to Follow-Up Work
- max_tokens 可配置化
- HTTP 重试逻辑（指数退避）
- Gemini API Key 改用 x-goog-api-key header（注：安全评审建议提升为 In Scope，但考虑到当前日志脱敏已覆盖最大风险，header 化作为后续改进）
- 日志/错误信息 API Key 脱敏（安全 P1，应优先实施）
- ping_openai 校验配置模型是否存在
- /decompose、/analyze 复用 HTTP Provider
- first_provider_with_http 死代码清理
- sentinel TOCTOU 竞态修复
- scan_project_risks N+1 查询优化
- amplify_findings_with_llm 批量 UPDATE 优化
- scan+persist 锁分离优化
- role 枚举化（types.rs Role enum，影响面大，独立后续工作）
- list_tasks description 修正、dispatch_list_skills DRY 合并、ToolSpec number→integer（P2 健壮性改进，随 U3 附带或独立后续）

## Implementation Units

### U1. HTTP Provider 协议正确性修复

**Goal**: 修复三协议映射的关键缺陷，确保多工具调用和 Gemini 工具调用链路可用。

**Requirements**: R1, R2, R3, R4, R13

**Dependencies**: 无

**Files**:
- src-tauri/src/adapter/http.rs
- src-tauri/src/agent/types.rs（扩展 Message 增加 tool_name 字段）
- src-tauri/src/agent/loop_runner.rs（dispatch 时填充 tool_name）

**Approach**:
1. **Anthropic 多工具合并**：在 `build_anthropic_body` 中显式遍历 messages，维护「上一条角色」状态；连续 `role=="tool"` 的消息合并 content 数组到同一条 `{"role":"user","content":[tool_result_1, tool_result_2, ...]}`。`message_to_anthropic` 保留为单消息转换的纯函数，不承担合并职责（经可行性评审 G1 确认：`message_to_anthropic` 接收 `&Message` 无法访问前一条消息角色，必须在 `build_anthropic_body` 层处理）。
2. **Gemini functionResponse 修正**：
   - types.rs: Message 增加 `pub tool_name: String` 字段（`#[serde(default)]`）。
   - loop_runner.rs: dispatch 时 `Message::tool_result(&call.id, &result, &call.name)`。
   - http.rs: Gemini tool 消息 role 改为 `user`（非 model），`functionResponse.name` 用 `m.tool_name`（非 `m.tool_call_id`）。
   - **持久化**：`chat_messages` 表新增 `tool_name TEXT DEFAULT ''` 列（随 U2 的 `ensure_chat_messages_schema` 迁移）；`save_messages` 与 `load_recent_messages` 同步更新（经可行性评审 G2 确认：tool_name 必须持久化，否则历史消息重新加载时再次出错）。
3. **SSE 兼容**：`send_stream` 的 `buf.find("\n\n")` 预处理 `buf.replace("\r\n", "\n")` 后再匹配，或 `find("\n\n").or_else(|| buf.find("\r\n\r\n"))`。`extract_sse_data` 遍历所有 `data:` 行以 `\n` 拼接后返回（SSE 规范要求多行 data 拼接）。
4. **错误 body 读取**：`check_http_status` 改为 `async fn`，消费 resp 读取 `resp.text()` 后拼入错误信息。body 截断至 500 字符避免巨量日志。**安全约束**：读取 body 后经 `redact_secrets(body)` 过滤常见 API Key 模式（`AIza[0-9A-Za-z_-]{35}`、`sk-[A-Za-z0-9]{20,}`、`Bearer\s+\S+`）再拼入错误信息（经安全评审 G1 确认）。
5. **日志脱敏**：`send_stream` 错误日志中的 url 必须先经 `redact_url_query(url, "key")` 脱敏（替换为 `key=***`），避免 Gemini API Key 明文落盘（经安全评审 G2 确认：这是 P1 级安全缺陷）。

**Patterns to follow**: 现有 `build_anthropic_body` / `build_openai_body` / `build_gemini_body` 的手动 JSON 构建模式。

**Test scenarios**:
- Anthropic 多工具调用：assistant 返回 2 个 tool_call → 2 个 tool_result 合并为单条 user 消息，content 数组长度为 2
- Anthropic 单工具调用不合并：单条 tool_result 仍为独立 user 消息
- Gemini functionResponse：role 为 user，name 为函数名（非 call_id）
- OpenAI tool_call 链路回归：assistant 返回 tool_call → tool 消息含 tool_call_id，请求体结构正确（回归保护）
- SSE `\r\n\r\n` 分隔：模拟 CRLF 事件流，正确解析事件
- SSE 多行 data：`data: {"a":\ndata: 1}\n\n` → 拼接为 `{"a":\n1}`
- HTTP 4xx 错误：返回包含 body 的错误信息（且 body 中 API Key 已脱敏）
- HTTP 5xx 错误：返回包含 body 的错误信息
- 日志脱敏：错误日志中 url 的 key 参数被替换为 `key=***`

**Verification**: `cargo test --lib adapter::http::` 全部通过；手动用 curl 模拟 Anthropic 多工具请求体验证无 400。

---

### U2. Agent Loop 时序与错误处理修复

**Goal**: 修复历史消息双重加载、时间戳排序、tool_result 转义、CLI 错误吞没四个时序/错误缺陷。

**Requirements**: R5, R6, R7, R8

**Dependencies**: U1（Message 结构扩展）

**Files**:
- src-tauri/src/agent/loop_runner.rs
- src-tauri/src/commands/chat.rs（save_messages 增加 seq，load_recent_messages 与 list_chat_messages 按 seq 排序）
- src-tauri/src/db.rs（chat_messages 表增加 seq INTEGER 列 + ensure_chat_messages_schema 迁移函数）

**Approach**:
1. **双重加载修复**：`run_agent_loop` 中只调用一次 `load_recent_messages`，`let messages = load_recent_messages(...); let history_len = messages.len();`。
2. **时间戳排序**：chat.rs `save_messages` 按 messages 数组顺序设置 `seq`（事务内 `SELECT COALESCE(MAX(seq),0) + offset`）。`load_recent_messages` 和 `list_chat_messages` 按 `seq ASC` 排序。`ensure_chat_messages_schema` 迁移函数同时添加 `seq INTEGER DEFAULT 0` 和 `tool_name TEXT DEFAULT ''` 两列。
3. **tool_result 转义**：`loop_runner.rs:190` 改为 `serde_json::json!({"error": e}).to_string()`。
4. **CLI 错误处理**：`run_cli_fallback` 的 `spawn_blocking` 闭包返回 `Result<(), String>`，外层 `.await` 后检查结果，失败时 emit 错误提示。闭包内 `provider.execute(...).map_err(|e| { log::error!("[agent] cli execute failed: {}", e); e })`，外层 `??` 传播。
5. **tool_name 持久化**：`save_messages` 和 `load_recent_messages` 同步更新以处理 U1 引入的 `tool_name` 字段（INSERT 增加 tool_name 列，SELECT 增加 tool_name 字段）。

**Patterns to follow**: 现有 `save_messages` 事务模式。

**Test scenarios**:
- 历史加载一次：mock DB 返回 3 条历史，`load_recent_messages` 只调用 1 次，`history_len == 3`
- seq 排序：插入 5 条消息（同时间戳），按 seq 升序返回
- tool_result 错误转义：错误信息含换行和引号，生成合法 JSON
- CLI execute 失败：emit 错误提示到前端

**Verification**: `cargo test --lib agent::loop_runner:: commands::chat::` 全部通过。

---

### U3. Tools dispatch 异步化

**Goal**: dispatch 改为 async fn，避免同步阻塞 tokio runtime。P2 改进（role 枚举化、list_tasks 语义、DRY、number→integer）归入 Deferred。

**Requirements**: R9

**Dependencies**: U1（Message 结构）、U2（loop_runner 调用方更新）

**Files**:
- src-tauri/src/agent/tools.rs
- src-tauri/src/agent/loop_runner.rs（dispatch 调用改为 .await）

**Approach**:
1. **dispatch 异步化**：`pub async fn dispatch(state: &AppState, call: &ToolCall) -> Result<String, String>`。经可行性评审确认 `AppState` 实际是 `Send + Sync`（`Mutex<Connection>` 是 Send+Sync，`AtomicBool`/`Notify` 均为 Send+Sync），但 `state: &AppState` 引用不满足 `'static` 约束无法直接传入 `spawn_blocking`。采用方案 A（最小改动）：dispatch 改为 `async fn` 签名但内部直接 `state.db.lock()` 同步执行 DB 查询。理由：dispatch_* 内部均为毫秒级轻量查询，不构成真正的 runtime 阻塞。签名改为 async 仅为未来扩展预留，不引入 spawn_blocking 复杂度。

**Patterns to follow**: 现有 dispatch 同步签名模式，仅改 async。

**Test scenarios**:
- dispatch async 调用：`dispatch(state, call).await` 正常返回结果
- dispatch 不阻塞：tokio::time::timeout 验证调用在预期时间内完成

**Verification**: `cargo test --lib agent::tools::` 全部通过；`cargo build --release` 成功。

---

### U4. 对话历史时区与前端竞态修复

**Goal**: 修复 created_at 时区偏移和前端历史加载竞态。

**Requirements**: R10, R11

**Dependencies**: U2（seq 列已添加）

**Files**:
- src-tauri/src/db.rs（created_at 改 localtime，ensure_chat_messages_schema 已在 U2 中创建，此处仅调整 created_at DEFAULT）
- src/hooks/useChat.ts（竞态防护）
- src/hooks/useChat.test.ts（更新测试）

**Approach**:
1. **时区统一**：db.rs `chat_messages` 表 `created_at TEXT DEFAULT (datetime('now','localtime'))`。U2 已创建 `ensure_chat_messages_schema` 迁移函数，此处仅调整 created_at DEFAULT 表达式。
2. **前端竞态防护**：useChat.ts 采用 `isRunning` 守卫方案 — 初始 `isRunning=true`，历史加载完成后 `setIsRunning(false)`，`sendMessage` 在 `isRunning` 为 true 时拒绝调用。这是最小改动方案（复用现有 isRunning 字段）。

**Patterns to follow**: 现有 `ensure_skills_schema` / `ensure_projects_schema` 模式。

**Test scenarios**:
- 时区：DB 插入消息，`list_chat_messages` 返回的 created_at 为本地时间格式
- 竞态：历史加载中调用 sendMessage，用户消息不被覆盖
- ensure_chat_messages_schema：调用不报错

**Verification**: `cargo test --lib db:: commands::chat::` 通过；`npx vitest run useChat` 通过。

---

### U5. Sentinel 并发阻塞修复

**Goal**: Sentinel 的 DB 密集操作用 spawn_blocking 包裹，避免与 Agent Loop 互相阻塞。

**Requirements**: R12

**Dependencies**: 无（独立于 U1-U4）

**Files**:
- src-tauri/src/agent/sentinel.rs

**Approach**:
1. **run_scan_and_emit spawn_blocking**：`start_sentinel_watcher` 的 async 任务中，`run_scan_and_emit` 用 `tokio::task::spawn_blocking` 包裹。scan+persist+emit 作为一个 blocking 闭包（注意：amplify_findings_with_llm 的 `tauri::async_runtime::spawn` 在闭包返回后由调用方触发，spawn 不要求 await 上下文）。
2. **rescan_sentinel async**：`#[tauri::command] pub async fn rescan_sentinel`，内部 `spawn_blocking` 包裹 `run_scan_and_emit`。
3. ~~amplify 批量 UPDATE~~：移入 Deferred（性能优化，非 P1 阻塞缺陷）。
4. ~~scan+persist 锁分离~~：移入 Deferred（性能优化，非 P1 阻塞缺陷）。

**Test scenarios**:
- run_scan_and_emit 不阻塞：async 任务中调用，runtime 不冻结
- rescan_sentinel async：前端调用不阻塞其他 IPC

**Verification**: `cargo test --lib agent::sentinel::` 通过；`cargo build --release` 成功；手动触发 rescan 期间 Agent 仍可响应。

---

## Risks & Dependencies

| 风险 | 缓解措施 |
|------|----------|
| U3 dispatch 异步化改变签名，影响 loop_runner 和测试 | U3 依赖 U1/U2，统一更新所有调用方；采用方案 A（仅改 async 签名，不引入 spawn_blocking）降低复杂度 |
| U5 sentinel spawn_blocking 改动，amplify_findings_with_llm 仍持锁做 LLM 调用 | U5 仅包裹 run_scan_and_emit；amplify 批量 UPDATE 移入 Deferred，不在本计划重构 |
| Message 结构扩展 tool_name 字段影响序列化 | 用 `#[serde(default)]` 保证向后兼容；U2 同步更新 DB 持久化 |
| 日志脱敏 regex 可能遗漏非标准 Key 格式 | 覆盖三大主流格式（AIza、sk-、Bearer），后续可扩展 |
| U1 check_http_status 改 async 影响 ping_* 调用方 | 调用点固定（ping_anthropic/openai/gemini + send_stream），统一加 .await |

## Definition of Done

- 所有 P1 级缺陷修复完成（协议正确性 5 项、Agent Loop 时序 4 项、dispatch 异步化 1 项、时区+竞态 2 项、sentinel 阻塞 1 项 + 安全脱敏 2 项，共 15 项核心 P1）
- `cargo test --lib` 全量通过（允许既有 1 个环境相关失败）
- `npx vitest run` 全量通过
- `cargo build --release` 成功
- 手动验证：Anthropic 多工具调用无 400；Gemini 工具调用可用；对话历史时间显示正确；Sentinel 扫描期间 Agent 可响应；日志无 API Key 明文
