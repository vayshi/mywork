---
title: HTTP API Provider and In-App Lightweight Agent Migration
date: 2026-07-16
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
execution: code
product_contract_source: ce-plan-bootstrap
---

# HTTP API Provider and In-App Lightweight Agent Migration

## Goal Capsule

将项目的 AI 调用从「依赖本地 CLI 子进程」迁移到「应用内 HTTP API + 轻量 Agent」，让对话成为应用内置能力，并把已有知识库 (`kb_fts` + `upsert_kb_entry`)、技能、项目数据注入 Agent 上下文，实现「记忆与知识库融合」。

迁移目标：
1. 通过 HTTP API 调用 LLM（支持 Anthropic / OpenAI / Gemini 三类协议），消除对本地 CLI 的硬依赖
2. 在 `src-tauri` 内嵌一个 ~200 行的轻量 Agent Loop，支持 tool_calls 解析、工具分发、流式 SSE
3. 复用已有 Tauri 命令作为 Agent 工具，新增 `search_kb` 工具暴露知识库检索能力
4. 修复现有三处缺陷：`test_provider_connection` stub、`ProviderConfig` 死配置、`active_provider` 写而不读
5. 对话历史持久化到 SQLite，替代前端 localStorage 的 50 条上限

## Problem Frame

### 现状审计结果

**调用链收敛点**：所有 AI 调用收敛于 `src-tauri/src/adapter/mod.rs`，通过 `AiProvider` trait 抽象 4 个 CLI Provider（ClaudeProvider / CodexProvider / OpencodeProvider / GeminiProvider）。`first_available_provider()` 永远按固定顺序选择第一个 `is_available()` 的 provider。

**`chat_execute` 路径**：
- 收到消息后分发 slash 命令，否则走 `first_available_provider()`
- `tokio::task::spawn_blocking` 包裹 `provider.execute(&message, &|line| emit("chat-stream", line))`
- 一次性 prompt，无 tool_calls 概念，无上下文累积

**前端 `useChat.ts`**：完整的流式输出（监听 `chat-stream` 事件）+ 消息历史 + localStorage 持久化（最近 50 条）。基础设施已就绪，仅作为 Agent Loop 的展示层。

**知识库基础设施**：
- `kb_fts` 虚拟表已建（FTS5 + trigram，支持中文 CJK 子串检索，位于 `src-tauri/src/db.rs` 第 264 行）
- `upsert_kb_entry` / `delete_kb_entry`（位于 `src-tauri/src/commands/knowledge.rs`）已被 projects/skills/memory/wiki 同步调用
- `search_kb` Tauri 命令已暴露并注册（`src-tauri/src/lib.rs` 第 215 行），支持 FTS5 排名 + 短查询 LIKE 回退

**三处已知缺陷**：
1. `test_provider_connection`（`src-tauri/src/commands/system.rs`）：忽略入参 `_config: ProviderConfig`，仅检测本地 CLI 是否存在 — **stub 误导用户**
2. 设置页 14 个厂商预设的 `ProviderConfig` JSON（`ai_provider_config` settings key）：从未被任何 AI 调用路径读取 — **死配置**
3. `/provider <name>`（`src-tauri/src/commands/chat.rs` 第 122 行）写入 `active_provider` settings 但 `first_available_provider()` 永远按固定顺序选择 — **写而不读**

### 范围边界

**In scope**：
- 新增 HTTP Provider（reqwest + rustls-tls），支持三类协议请求体映射 + 流式 SSE 解析
- 新增轻量 Agent Loop（手写 ~200 行，非 langchain/auto-gpt）
- 新增工具注册中心，复用现有 Tauri 命令实现
- 改造 `chat_execute` 走 Agent Loop 路径
- 对话历史持久化到 SQLite
- 修复三处已知缺陷

**Out of scope**：
- 不引入 langchain / auto-gpt / anthropic-sdk / async-openai 等重型 SDK（保持手写轻量）
- 不改造 8 个非 chat 的 AI 功能（skill SOP 生成、wiki ingest、sentinel amplify、plan decompose、analyze、decompose、context、git），它们继续走 CLI；后续可逐步迁至 HttpProvider
- 不引入向量数据库（FTS5 + trigram 已满足中文检索需求）
- 不做用户登录/多用户/云同步（local-first 原则）
- 不做工具权限沙箱（用户主动触发对话，信任模型）

## Requirements

- **R1**: 新增 `HttpProvider`，实现 `AiProvider` trait 的同名替代（保留原 CLI provider 作为回退），通过 reqwest 发起流式 HTTP 请求，支持 Anthropic Messages API / OpenAI Chat Completions / Gemini generateContent 三类协议
- **R2**: Provider 配置从 `ai_provider_config` settings 读取，`active_provider` settings 决定当前激活 provider；`first_available_provider()` 改为优先返回 HTTP 配置中已激活且配置完整的 provider，CLI 仅作回退
- **R3**: 新增 `src-tauri/src/agent/loop.rs`，实现 Agent Loop：组装 system prompt（用户画像 + kb 检索 + skills 摘要）→ 发 HTTP 请求 → 解析 tool_calls → 分发工具 → 结果塞回上下文 → 循环直到无 tool_call 或达到 max_iterations
- **R4**: 新增 `src-tauri/src/agent/tools.rs`，注册工具：`search_kb`、`list_projects`、`list_skills`、`list_tasks`、`list_recent_decisions`。工具签名以 JSON Schema 形式声明给 LLM
- **R5**: 改造 `chat_execute`：非 slash 命令路径走 `agent::loop::run()`，保留 `chat-stream` 事件流；slash 命令保持现有 CLI 行为不变
- **R6**: 新增 `chat_messages` 表（id / role / content / tool_calls / created_at），每次对话轮次结束后持久化；前端 `useChat.ts` 启动时从 DB 加载历史，替代 localStorage 50 条限制
- **R7**: 修复 `test_provider_connection`：用传入的 `ProviderConfig` 发起真实 HTTP ping 请求（如 OpenAI `/models` 端点或 Anthropic `/v1/messages` 最小消息），返回真实结果
- **R8**: 三类协议的请求体映射与 SSE 解析均有单测覆盖（使用 `mockito` mock HTTP server）
- **R9**: Agent Loop 的 tool_calls 解析与分发逻辑有单测覆盖（mock HttpProvider 返回预设 tool_call）

## Key Technical Decisions

### KTD-1: HTTP Provider 与 CLI Provider 共存，配置优先

不删除 4 个 CLI Provider，而是新增 `HttpProvider`，调整 `first_available_provider()` 的优先级：
1. 优先返回 settings 表 `ai_provider_config` 中已配置（api_key 非空）且 `active_provider` 匹配的 HttpProvider
2. 若 HTTP 配置缺失或测试失败，回退到第一个可用的 CLI Provider

理由：8 个非 chat AI 功能（skill SOP、wiki ingest 等）短期内不迁移，CLI Provider 必须保留；同时 chat 路径优先走 HTTP，让用户感受到「应用内直接调 API」的体验。

### KTD-2: 手写 Agent Loop，不引入 SDK

不使用 langchain / async-openai / anthropic-sdk，手写 ~200 行 Rust agent loop。理由：
- 项目已收敛于 `adapter/mod.rs`，引入 SDK 会破坏现有抽象
- 三类协议的请求体映射逻辑简单（Anthropic 用 `system` 字段，OpenAI 在 `messages` 首条插入 system，Gemini 用 `systemInstruction`）
- tool_calls 解析是 JSON 反序列化，无需 SDK 封装
- 手写代码可控、可测、可维护，避免 SDK 版本升级带来的破坏性变更

### KTD-3: 工具复用现有 Tauri 命令实现，不重复造轮子

Agent 工具不重新实现业务逻辑，而是直接调用 `commands::knowledge::search_kb_impl`、`commands::projects::list_projects` 等已存在的同步函数。`agent/tools.rs` 仅做：
1. 声明工具的 JSON Schema（name / description / parameters）
2. 在分发时调用对应的 `*_impl` 函数
3. 把返回值序列化为 LLM 可读的字符串

理由：DRY 原则，避免业务逻辑分叉；现有 `*_impl` 函数已有单测覆盖。

### KTD-4: 对话历史持久化，替代 localStorage 50 条限制

新增 `chat_messages` 表，字段：`id` (TEXT PK) / `session_id` (TEXT) / `role` (TEXT: user|assistant|tool) / `content` (TEXT) / `tool_calls` (TEXT, nullable JSON) / `tool_call_id` (TEXT, nullable) / `created_at` (INTEGER ms)。

前端 `useChat.ts` 启动时调用新增 `list_chat_messages(session_id)` 命令加载历史；每次 user 发送 + assistant 完成后批量插入。localStorage 仅保留当前 session_id（用于刷新后恢复会话）。

理由：localStorage 50 条限制导致历史丢失；持久化到 SQLite 后可支持跨会话检索与 agent 上下文累积。

### KTD-5: 三类协议映射的统一抽象

定义 `HttpProtocol` enum（Anthropic / OpenAI / Gemini），在 `HttpProvider` 内根据 `ProviderConfig.protocol` 字段分发：
- `build_request_body(messages, system, tools)` → 各协议的请求体
- `parse_sse_chunk(chunk) -> Option<StreamEvent>` → 统一事件流（text_delta / tool_call_delta / done）
- `parse_final_response(body) -> (text, tool_calls)` → 最终聚合

理由：屏蔽协议差异，Agent Loop 只需处理统一的 `StreamEvent` 与 `(text, tool_calls)` 结构。

## High-Level Technical Design

### 架构图

```
┌──────────────────────────────────────────────────────────┐
│  前端 useChat.ts（已存在，仅改造加载历史）              │
│  └─ listen('chat-stream') + chatExecute(msg)             │
└──────────────────────┬───────────────────────────────────┘
                       │ Tauri IPC
┌──────────────────────▼───────────────────────────────────┐
│  commands/chat.rs::chat_execute                           │
│  ├─ slash 命令 → 现有 CLI 路径（不变）                   │
│  └─ 自然语言 → agent::loop::run(app, message)            │
└──────────────────────┬───────────────────────────────────┘
                       │
┌──────────────────────▼───────────────────────────────────┐
│  agent/loop.rs（新增，~200 行）                          │
│  1. 组装 system prompt                                   │
│     = 用户画像 + search_kb(top user_msg) + skills 摘要   │
│  2. messages.push(user)                                  │
│  3. loop:                                                │
│     a. HttpProvider.stream(messages, tools)              │
│     b. emit('chat-stream', text_delta)  ← 实时输出       │
│     c. 累积 tool_calls                                   │
│     d. 若无 tool_call → break                            │
│     e. 工具分发：tools::dispatch(call) → result          │
│     f. messages.push(assistant_with_tool_calls)          │
│     g. messages.push(tool_result)                        │
│     h. max_iterations 检查                               │
│  4. persist_messages(session_id, messages)              │
└────────┬──────────────────────────────┬──────────────────┘
         │                              │
         ▼                              ▼
┌─────────────────────┐      ┌─────────────────────────┐
│ adapter/http.rs     │      │ agent/tools.rs          │
│ HttpProvider        │      │ dispatch(call) -> str   │
│ ├─ reqwest::Client  │      │ ├─ search_kb_impl       │
│ ├─ build_body()     │      │ ├─ list_projects_impl   │
│ │   分发三协议      │      │ ├─ list_skills_impl     │
│ ├─ parse_sse()      │      │ ├─ list_tasks_impl      │
│ └─ parse_final()    │      │ └─ list_recent_decisions│
└─────────────────────┘      └─────────────────────────┘
```

### Agent Loop 流程伪代码

```rust
pub async fn run(app: &AppHandle, session_id: &str, user_msg: &str) -> Result<(), String> {
    let provider = first_available_provider().ok_or("no provider")?;
    let mut messages = load_history(session_id);  // 从 DB
    let kb_hits = search_kb_impl(&state, user_msg, 5)?;
    let system = build_system_prompt(kb_hits);
    messages.push(Message::user(user_msg));

    emit_text(app, &format!("Thinking ({}...)", provider.display_name())).await?;

    let mut iter = 0;
    loop {
        iter += 1;
        if iter > MAX_ITERATIONS { break; }

        let (text, tool_calls) = provider.chat(&messages, &system, &tools()).await?;
        // 流式已通过 callback 实时 emit，text 是最终聚合

        if tool_calls.is_empty() {
            messages.push(Message::assistant(text));
            break;
        }

        messages.push(Message::assistant_with_tool_calls(text, tool_calls.clone()));
        for call in &tool_calls {
            let result = tools::dispatch(app, call).await?;
            messages.push(Message::tool_result(call.id, result));
        }
    }

    persist_messages(session_id, &messages)?;
    Ok(())
}
```

### 三类协议映射要点

| 字段 | Anthropic Messages | OpenAI Chat Completions | Gemini generateContent |
|------|-------------------|------------------------|----------------------|
| 端点 | `/v1/messages` | `/v1/chat/completions` | `/v1beta/models/{model}:generateContent` |
| system | 顶层 `system` 字段 | `messages[0]` 插入 role=system | `systemInstruction` 字段 |
| messages | `[{role, content}]` | `[{role, content}]` | `contents: [{role: 'user'/'model', parts: [{text}]}]` |
| tools | `tools: [{name, description, input_schema}]` | `tools: [{type: 'function', function: {...}}]` | `tools: [{functionDeclarations: [...]}]` |
| tool_calls | `content: [{type: 'tool_use', id, name, input}]` | `message.tool_calls: [{id, function: {name, arguments}}]` | `candidates[0].content.parts: [{functionCall: {name, args}}]` |
| 流式 | `event: content_block_delta` | `choices[0].delta.tool_calls` | `candidates[0].content.parts` |

## Implementation Units

### U1: HttpProvider

**文件**:
- `src-tauri/Cargo.toml` — 加 `reqwest = { version = "0.12", default-features = false, features = ["rustls-tls", "json", "stream"] }`、`futures-util = "0.3"`（流式）
- `src-tauri/src/adapter/http.rs`（新增，~180 行）
- `src-tauri/src/adapter/mod.rs` — 注册 `HttpProvider`，调整 `first_available_provider()` 优先级

**职责**:
- `HttpProtocol` enum + `from_str`
- `HttpProvider { config: ProviderConfig, client: reqwest::Client }`
- 实现 `AiProvider` trait（`name` / `display_name` / `is_available` / `execute`）
- 新增 `chat(&messages, system, tools) -> (text, tool_calls)` 方法供 Agent Loop 调用
- `build_request_body()` 三协议分发
- `parse_sse_line(line) -> Option<StreamEvent>` 三协议解析
- `parse_final_response(body)` 聚合最终结果

**测试文件**: `src-tauri/src/adapter/http.rs` 内 `#[cfg(test)] mod tests`

**测试场景**:
1. Anthropic 请求体构建：含 `system` 字段、`messages` 数组、`tools` 数组结构正确
2. OpenAI 请求体构建：`messages[0]` 为 system role，`tools` 为 `[{type: 'function', function: {...}}]`
3. Gemini 请求体构建：`systemInstruction` 字段存在，`contents` 结构正确，`tools[0].functionDeclarations` 数组
4. Anthropic SSE 解析：模拟 `event: content_block_delta` + `data: {...}` 行，提取 `text_delta`
5. OpenAI SSE 解析：模拟 `data: {...}` 行，提取 `choices[0].delta.tool_calls`
6. Gemini SSE 解析：模拟 `data: {...}` 行，提取 `candidates[0].content.parts`
7. 最终响应解析（Anthropic）：返回 `(text, vec![tool_call])`
8. 最终响应解析（OpenAI）：返回 `(text, vec![tool_call])`
9. 最终响应解析（Gemini）：返回 `(text, vec![tool_call])`
10. HTTP 错误处理：401 返回 `"auth failed: invalid api key"`，429 返回 `"rate limit exceeded"`

### U2: Agent Loop

**文件**:
- `src-tauri/src/agent/mod.rs`（新增，~20 行，模块声明）
- `src-tauri/src/agent/loop.rs`（新增，~200 行）

**职责**:
- `Message` 结构体（role / content / tool_calls / tool_call_id）
- `StreamEvent` enum（TextDelta / ToolCallDelta / Done）
- `MAX_ITERATIONS = 8`
- `pub async fn run(app, session_id, user_msg) -> Result<(), String>` — 主循环
- `build_system_prompt(kb_hits, skills) -> String` — 组装系统提示
- `load_history(state, session_id) -> Vec<Message>` — 从 DB 加载
- `persist_messages(state, session_id, messages) -> Result<(), String>` — 持久化

**测试文件**: `src-tauri/src/agent/loop.rs` 内 `#[cfg(test)] mod tests`

**测试场景**:
1. `build_system_prompt`：含 kb_hits 时 prompt 中出现 hit 标题；空 kb_hits 时 prompt 不含检索段落
2. `load_history`：空 session 返回空 Vec；有历史返回按 created_at 排序
3. `persist_messages`：写入后 `load_history` 能读回，字段完整
4. Agent Loop 单轮（无 tool_call）：mock provider 返回 `(text, vec![])`，messages 末尾是 assistant，emit 事件触发
5. Agent Loop 多轮（1 个 tool_call）：mock provider 第一次返回 `(text, vec![call])`，第二次返回 `(text2, vec![])`，messages 长度 +4
6. Agent Loop 达到 max_iterations：mock provider 每次都返回 tool_call，循环 8 次后 break
7. Agent Loop tool 分发：mock provider 返回 `search_kb` tool_call，dispatch 调用 `search_kb_impl`，结果塞回 messages

### U3: Tools 注册与分发

**文件**:
- `src-tauri/src/agent/tools.rs`（新增，~120 行）

**职责**:
- `ToolSpec` 结构体（name / description / parameters: serde_json::Value）
- `pub fn list_tools() -> Vec<ToolSpec>` — 返回 5 个工具的 JSON Schema
- `pub async fn dispatch(app, call: &ToolCall) -> Result<String, String>` — 根据 `call.name` 路由到对应 `*_impl` 函数
- 工具清单：
  - `search_kb`（query: string, limit?: number）→ `commands::knowledge::search_kb_impl`
  - `list_projects`（limit?: number）→ `commands::projects::list_projects_impl`（若存在，否则内联查询）
  - `list_skills`（category?: string）→ `commands::skills::list_skills_impl`（若存在，否则内联查询）
  - `list_tasks`（project_id: string）→ `commands::projects::list_tasks_impl`（若存在，否则内联查询）
  - `list_recent_decisions`（limit?: number）→ `commands::decisions::list_recent_impl`（若存在，否则内联查询）

**测试文件**: `src-tauri/src/agent/tools.rs` 内 `#[cfg(test)] mod tests`

**测试场景**:
1. `list_tools`：返回 5 个工具，每个含 name/description/parameters
2. `dispatch(search_kb)`：传入合法 query，返回 JSON 字符串含 hits 数组
3. `dispatch(list_projects)`：返回项目列表 JSON
4. `dispatch(unknown_tool)`：返回 `Err("unknown tool: ...")`
5. `dispatch(search_kb, empty_query)`：返回空 hits 数组（不 panic）

### U4: chat.rs 改造走 Agent Loop

**文件**:
- `src-tauri/src/commands/chat.rs`（修改，~50 行变更）

**职责**:
- 非 slash 命令路径：原 `first_available_provider().execute(...)` 改为 `agent::loop::run(&app, &session_id, &message).await`
- 保留 slash 命令路径不变（CLI 行为）
- 新增 `session_id` 参数：从消息首行提取 `#session <id>` 或默认 `"default"`
- 错误处理：Agent Loop 失败时 emit_text 友好提示

**测试文件**: `src-tauri/src/commands/chat.rs` 内已有 `#[cfg(test)]` 扩展

**测试场景**:
1. slash 命令路径不受影响（`/help`、`/status` 行为不变）
2. 自然语言路径：mock agent::loop::run，验证调用参数正确
3. session_id 提取：`#session abc123 你好` → `session_id="abc123"`、`message="你好"`
4. Agent Loop 失败时 emit_text 错误提示

### U5: 对话历史持久化

**文件**:
- `src-tauri/src/db.rs`（修改，新增 `chat_messages` 表 schema，~15 行）
- `src-tauri/src/commands/chat.rs`（修改，新增 `list_chat_messages` / `save_chat_messages` 命令，~40 行）
- `src-tauri/src/lib.rs`（修改，注册新命令）
- `src/hooks/useChat.ts`（修改，启动时从 DB 加载历史，~30 行变更）

**职责**:
- `chat_messages` 表：`id TEXT PK / session_id TEXT / role TEXT / content TEXT / tool_calls TEXT NULL / tool_call_id TEXT NULL / created_at INTEGER`
- 索引：`idx_chat_messages_session_created ON chat_messages(session_id, created_at)`
- `list_chat_messages(session_id, limit?) -> Vec<ChatMessageRow>`
- `save_chat_messages(session_id, messages) -> ()` — 事务包裹，先删 session 旧消息再插新
- 前端 `useChat.ts`：启动时 `await invoke('list_chat_messages', { sessionId: 'default' })` 加载；发送后 `await invoke('save_chat_messages', ...)` 持久化

**测试文件**: `src-tauri/src/commands/chat.rs` 内 `#[cfg(test)]` + 前端 `src/hooks/__tests__/useChat.test.ts`

**测试场景**:
1. `list_chat_messages('default', 100)` 空表返回 `vec![]`
2. `save_chat_messages` 后 `list_chat_messages` 能读回，字段完整
3. `save_chat_messages` 幂等性：连续两次保存相同 session 不同消息，第二次覆盖第一次
4. `save_chat_messages` 事务原子性：模拟中途失败，原数据保留
5. 前端 `useChat` 启动加载历史：mock `invoke('list_chat_messages')` 返回 3 条，组件渲染 3 条消息
6. 前端 `useChat` 发送后持久化：调用 `invoke('save_chat_messages')`，参数含完整 messages

### U6: test_provider_connection 修复 + active_provider 生效

**文件**:
- `src-tauri/src/commands/system.rs`（修改 `test_provider_connection`，~30 行变更）
- `src-tauri/src/adapter/mod.rs`（修改 `first_available_provider`，~10 行变更）

**职责**:
- `test_provider_connection(config: ProviderConfig)`：
  - 根据 `config.protocol` 选择端点（OpenAI: `GET /models`，Anthropic: `POST /v1/messages` 最小消息，Gemini: `GET /models/{model}`）
  - 发起真实 HTTP 请求，2xx 返回 `Ok`，4xx/5xx 返回 `Err` 含错误信息
- `first_available_provider()`：
  - 读 `active_provider` settings，若匹配的 `ai_provider_config` 已配置 api_key，返回 `HttpProvider`
  - 否则回退到现有 CLI 优先级

**测试文件**: `src-tauri/src/commands/system.rs` 内 `#[cfg(test)] mod tests`

**测试场景**:
1. `test_provider_connection` OpenAI 成功：mock `/models` 返回 200，函数返回 `Ok`
2. `test_provider_connection` OpenAI 401：mock 返回 401，函数返回 `Err` 含 "invalid api key"
3. `test_provider_connection` Anthropic 成功：mock `/v1/messages` 返回 200
4. `test_provider_connection` Gemini 成功：mock `/models/{model}` 返回 200
5. `first_available_provider` HTTP 优先：settings 含完整 config + api_key，返回 `HttpProvider`
6. `first_available_provider` 回退 CLI：settings 无 HTTP config，返回第一个可用 CLI Provider

## Out of Scope

- 8 个非 chat AI 功能（skill SOP、wiki ingest、sentinel amplify、plan decompose、analyze、decompose、context、git）保持 CLI 路径不变，本计划不改造
- 不引入向量数据库 / 嵌入模型
- 不做工具权限沙箱（用户主动对话，信任模型）
- 不做多 session 切换 UI（前端仅显示 default session，未来扩展）
- 不做 token 计数与成本追踪（后续可作为独立功能）
- 不引入 langchain / anthropic-sdk / async-openai 等 SDK
- 不改造 Skill 卡片「生成 SOP」按钮的 CLI 调用路径

## Test Scenarios（端到端验证）

| 编号 | 场景 | 验证点 |
|------|------|--------|
| E2E-1 | 用户配置 OpenAI API key 后重启应用，发送「你好」 | 对话返回 LLM 响应，不弹出 CLI 窗口 |
| E2E-2 | 用户发送「搜索一下量子计算的项目」 | Agent 调用 `search_kb` 工具，结果出现在回复中 |
| E2E-3 | 用户发送「列出所有项目」 | Agent 调用 `list_projects` 工具，返回项目列表 |
| E2E-4 | 用户连续发送 3 条消息后重启应用 | 历史消息从 DB 加载，3 条消息完整显示 |
| E2E-5 | 设置页点击「测试连接」 | 返回真实结果（✅ 连接成功 / ❌ 失败原因） |
| E2E-6 | 未配置 API key 但本地有 claude CLI | Agent 回退到 CLI Provider，对话仍可用 |
| E2E-7 | Agent Loop 达到 max_iterations | 不无限循环，返回「达到最大迭代次数」提示 |
| E2E-8 | LLM 返回无效 JSON tool_call | 不 panic，返回友好错误，对话可继续 |

## Verification Contract

### 构建与测试命令

```bash
# 后端单测
cd src-tauri && cargo test --lib

# 后端构建
cd src-tauri && cargo build --release

# 前端测试
pnpm test

# 前端构建
pnpm build

# Tauri 打包（前端 + 后端）
npx tauri build
```

### 验收标准

1. `cargo test --lib` 全部通过，新增测试覆盖 U1-U6 的所有测试场景
2. `pnpm test` 全部通过，新增前端测试覆盖 useChat 历史加载与持久化
3. `npx tauri build` 成功生成可执行文件
4. 启动应用，配置 API key 后对话返回 LLM 响应（E2E-1）
5. 对话中触发 `search_kb` 工具调用（E2E-2）
6. 重启应用后历史消息完整显示（E2E-4）
7. 设置页「测试连接」返回真实结果（E2E-5）

## Dependencies and Sequencing

```
U1 (HttpProvider) ──┬──> U2 (Agent Loop) ──> U4 (chat.rs 改造) ──> U5 (持久化)
                    │                              │
                    └──> U6 (system.rs 修复)       └──> U3 (tools.rs)
                                                    ↑
                            U3 (tools.rs) ──────────┘
```

- **U1 必须先完成**：Agent Loop 与 system.rs 修复都依赖 HttpProvider
- **U3 可与 U2 并行**：tools.rs 仅依赖现有 `*_impl` 函数，不依赖 Agent Loop
- **U4 依赖 U2 + U3**：chat.rs 调用 agent::loop::run，loop 调用 tools::dispatch
- **U5 依赖 U4**：持久化在 Agent Loop 完成后触发
- **U6 可与 U2/U3 并行**：仅依赖 U1 的 HttpProvider

建议执行顺序：U1 → U2 + U3 并行 → U4 → U5 → U6（最后修复 stub，避免阻塞主线）

## Risks

| 风险 | 概率 | 影响 | 缓解 |
|------|------|------|------|
| reqwest + rustls-tls 在 Windows 打包体积增大 | 中 | 中 | 仅启用必要 features（rustls-tls / json / stream），不启用 default-tls 避免重复 |
| LLM 返回的 tool_call JSON 格式不规范 | 中 | 高 | 用 `serde_json::from_str` 容错解析，失败时返回错误消息给 LLM 让其自我修正 |
| Agent Loop 死循环 | 低 | 高 | `MAX_ITERATIONS = 8` 硬上限，超限即 break |
| 流式 SSE 解析在弱网下断包 | 中 | 中 | 累积 buffer，按 `\n\n` 分割事件，不完整则保留到下一个 chunk |
| Tauri build 因 reqwest 依赖编译失败 | 低 | 高 | 先 `cargo build --release` 验证后端，再 `npx tauri build` |
| 现有 CLI 路径被误改 | 低 | 高 | slash 命令路径保持原样，仅自然语言路径走 Agent Loop |
