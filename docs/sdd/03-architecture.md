# 03 — 架构设计

> Personal OS v1.1.0 | 更新日期: 2026-08-02
>
> 本版对齐：163 个 Tauri IPC 命令、Agent Runtime 子系统、rllm HTTP Provider（CLI 已移除）、24 张表。

## 1. 整体架构

```
┌──────────────────────────────────────────────────────────────┐
│                     Tauri Window (WebView2)                   │
│  ┌──────────────────────────────────────────────────────────┐ │
│  │                    React 19 Frontend                      │ │
│  │  ┌──────────┐  ┌───────────────────────────────────────┐ │ │
│  │  │ Sidebar  │  │            Main Content Area           │ │ │
│  │  │ + AI Chat│  │  ┌───────────────────────────────────┐ │ │ │
│  │  │          │  │  │  Active Module (Lazy Load, 9个)    │ │ │ │
│  │  │ Nav(9)   │  │  │  Dashboard/Projects/Memory/Skills │ │ │ │
│  │  └──────────┘  │  │  Writing/OnlineDocs/Review/...     │ │ │ │
│  │                │  └───────────────────────────────────┘ │ │ │
│  │  ┌────────────────────────────────────────────────────┐  │ │
│  │  │ Topbar (全局搜索 Cmd+K / 创建项目 / 哨兵状态)        │  │ │
│  │  └───────────────────────────┬────────────────────────┘  │ │
│  └───────────────────────────────┬───────────────────────────┘ │
│                                  │ invoke() / listen()         │
│  ┌───────────────────────────────▼───────────────────────────┐ │
│  │            Tauri IPC Bridge（163 Commands + 5 Events）     │ │
│  └───────────────────────────────┬───────────────────────────┘ │
│  ┌───────────────────────────────▼───────────────────────────┐ │
│  │                Rust Backend（Tauri 2）                     │ │
│  │  ┌──────────────┐ ┌───────────┐ ┌──────────────────────┐  │ │
│  │  │ commands/    │ │   fs.rs   │ │        agent/        │  │ │
│  │  │ (15 模块文件) │ │  路径校验  │ │  Loop/Sentinel/Dream │  │ │
│  │  └──────┬───────┘ └─────┬─────┘ └─────────┬────────────┘  │ │
│  │         │               │                 │                │ │
│  │  ┌──────▼─────────┐ ┌───▼──────────┐ ┌────▼─────────────┐  │ │
│  │  │ SQLite (24表)   │ │ Filesystem   │ │ adapter/         │  │ │
│  │  │ rusqlite       │ │ (.md/.txt)   │ │ rllm HTTP LLM    │  │ │
│  │  │                │ │ wiki 目录     │ │ Feishu SDK       │  │ │
│  │  └────────────────┘ └──────────────┘ │ MCP Client(rmcp) │  │ │
│  │  flowix-core（vendored 知识存储核心）  └──────────────────┘  │ │
│  └───────────────────────────────────────────────────────────┘ │
└───────────────────────────────────────────────────────────────┘
```

## 2. 前端架构

### 2.1 组件层次

```
App.tsx (根组件)
├── useDueNotify()                # 全局到期通知（5 分钟轮询）
├── NotifyProvider                # 通知上下文
├── Sidebar                       # 侧边栏：9 项导航 + AI Chat 面板
├── Topbar                        # 顶栏：全局搜索 + 创建项目
├── GlobalSearch                  # Cmd+K 全局搜索弹窗
└── <Suspense> (模块懒加载)
    ├── DashboardModule   ← lazy()
    ├── ProjectsModule    ← lazy()
    ├── MemoryModule      ← lazy()
    ├── SkillsModule      ← lazy()
    ├── WritingModule     ← lazy()
    ├── OnlineDocsModule  ← lazy()
    ├── ReviewModule      ← lazy()
    ├── KnowledgeModule   ← lazy()
    └── SettingsModule    ← lazy()
```

### 2.2 状态管理

使用 **Zustand** 全局 Store（`appStore.ts`），仅管理**跨模块共享**的状态：

```typescript
interface AppStore {
  activeModule: ModuleId;              // 当前激活模块（9 个之一）
  setActiveModule: (m: ModuleId) => void;
  createProjectSignal: number;         // 创建项目信号量（跨模块触发）
  triggerCreateProject: () => void;
  dashboardFocusTarget: DashboardFocusTarget | null;  // 仪表盘聚焦目标
  setDashboardFocusTarget: (t) => void;
}
```

**设计原则**：
- 模块内部状态使用 React `useState` / `useReducer`，不上提到全局 Store
- 数据获取统一使用 `useAsyncData` Hook（封装 loading/error/reload/setData）
- 服务层调用统一通过 `services/tauri.ts`，不直接在组件中 `invoke()`
- 子模块级状态（如项目子视图、看板拖拽）由模块内部管理，不再上提全局

### 2.3 数据获取模式

```
Component
    │
    │ useAsyncData(() => getProjects(), [])
    │
    ▼
hooks/useAsyncData.ts  ← 通用异步数据 Hook
    │
    │ safeInvoke<T>('command_name', { params })
    │
    ▼
services/tauri.ts      ← IPC 封装层（类型安全，统一错误包装）
    │
    │ @tauri-apps/api/core invoke()
    │
    ▼
Rust Backend (commands/*.rs)
```

### 2.4 模块懒加载

所有功能模块通过 `React.lazy()` 按需加载，实现代码分割；每个模块独立 Chunk，
首屏默认加载 `dashboard` 模块（默认激活页）。

### 2.5 样式系统

- **纯 CSS + CSS 变量**，不使用 CSS 框架
- 主题通过 CSS 变量切换（`--bg`, `--fg`, `--muted`, `--accent` 等）
- 每个模块有独立的 CSS 文件
- 全局样式在 `styles/`

## 3. 后端架构

### 3.1 模块划分

| Rust 模块 | 职责 | 对应文件 |
|-----------|------|----------|
| `lib.rs` | Tauri Builder、插件注册、163 个 Command 注册、setup | `lib.rs` |
| `db.rs` | SQLite 连接管理、`AppState`、24 表 Schema 初始化 | `db.rs` |
| `commands/` | 按领域拆分的命令模块（projects/skills/bookmarks/dashboard/memory/knowledge/wiki/chat/concierge/mcp/system/...） | `commands/*.rs` |
| `fs.rs` | 文件系统操作（目录树、读写、Frontmatter、路径安全校验） | `fs.rs` |
| `agent/` | Agent Runtime：Loop、哨兵、Dream、MCP 工具、消息类型 | `agent/*.rs` |
| `adapter/` | LLM 适配（rllm 1.1 HTTP）、Feishu SDK、Provider 预设 | `adapter/*.rs` |
| `wiki/` | Wiki 子系统（index/ingest/lint） | `wiki/*.rs` |
| `knowledge_core/` | 知识核心 | `knowledge_core/mod.rs` |
| `flowix-core/` | vendored 知识存储核心 crate（memo_file 子系统） | `flowix-core/src/*` |

### 3.2 AppState

```rust
pub struct AppState {
    pub db: Mutex<Connection>,              // SQLite 连接（线程安全）
    pub sentinel_dirty: Arc<AtomicBool>,    // 哨兵脏标记：数据写入后置 true，后台扫描据此触发
    pub sentinel_notify: Arc<Notify>,       // 哨兵唤醒信号（tokio Notify）
    pub sentinel_enabled: Arc<AtomicBool>,  // 哨兵总开关（用户可关，默认关避免盲目扫描）
    pub mcp_manager: Arc<Mutex<McpServerManager>>,  // MCP Server 生命周期管理
    pub feishu_client: ...,                 // Feishu API Client（app_access_token 缓存）
}
```

- 通过 `app.manage()` 注入 Tauri 状态
- 命令通过 `State<AppState>` 获取数据库连接与哨兵/MCP/Feishu 句柄
- 使用 `Mutex` / `Arc<AtomicBool>` / `tokio::sync::Notify` 保证线程安全与后台唤醒

### 3.3 数据库初始化流程

```
app.setup()
    │
    ├── resolve app_data_dir()
    ├── create_dir_all()  (确保目录存在)
    ├── Connection::open("personal-os.db")
    ├── db::init_database()  (CREATE TABLE IF NOT EXISTS × 24 + 迁移)
    └── app.manage(AppState { ... })
```

### 3.4 文件系统安全

`fs.rs` 中的路径校验（`fs.rs` 独立模块，取代旧 `validate_path` 单函数）：
1. **拒绝 `..` 路径组件** — 防止目录遍历
2. **Canonicalize 后复检符号链接** — 二次校验防链接绕过
3. **验证路径在 workspace_root 内** — 防止越权访问
4. **目录列举配额**（`DEFAULT_MAX_ENTRIES = 5000`）— 防止超大数据目录拖垮 UI

### 3.5 AI / Agent 架构（v1.2 重大重构）

> **2026-07-30 (`ffb0ada`)：完全移除 AI CLI 子系统**（Claude/Codex/OpenCode/Gemini CLI），
> 统一为 **rllm 1.1 HTTP Provider**。CLI 不再是架构的一部分。

```
adapter/  (LLM 访问收口层，前端零 Key)
├── rllm_provider.rs   # rllm 1.1：抹平 anthropic / openai 兼容 / gemini / ollama 协议差异
├── feishu.rs          # 飞书开放平台（消息 / 审批 / 云文档）
└── mod.rs             # ProviderPreset 预设列表（cc-switch 数据源）+ list_provider_presets()

agent/   (Agent Runtime)
├── loop_runner.rs     # Agent Loop：迭代调用 LLM → 解析工具调用 → 执行 → 再调用
├── sentinel.rs        # 哨兵扫描引擎：本地规则气压表（零 LLM）+ AI 风险研判（5+1 类）
├── dream.rs           # Dream 记忆整合：后台把对话历史整合为结构化 learnings
├── mcp.rs             # Agent 侧 MCP 工具接入（复用 rmcp client）
├── tools.rs           # 工具定义（供 Agent Loop 调用）
├── types.rs           # Message / ToolCall / ToolSpec / Usage / StreamEvent
└── mod.rs             # call_ai_text / emit_text / read_http_config / redact_url_secrets
```

- **Provider 配置**：存于 `settings` 表 `ai_provider_config` 键（base_url / api_key / model），
  由设置页通过 `get_provider_config` / `set_provider_config` 管理；**Key 永不下发前端**
- **错误脱敏**：`redact_url_secrets` 在错误信息输出前抹掉 URL 中的凭据（user:pass / api_key 参数）
- **MCP**：`rmcp` client 支持 stdio 子进程 / SSE / streamable-HTTP 三种传输，
  Server 配置经 `mcp_get_config` / `mcp_set_config` 管理

### 3.6 事件推送（后端 → 前端）

| 事件 | 方向 | 载荷 | 用途 |
|------|------|------|------|
| `chat-stream` | 后端→前端 | `String`（文本行） | AI Chat 流式输出 |
| `chat-clear` | 后端→前端 | `()` | Chat 历史清除（`/clear` 后通知前端清空界面） |
| `sentinel-findings` | 后端→前端 | `RiskFinding[]` | 哨兵扫描完成推送风险发现 |
| `sentinel-report` | 后端→前端 | `SentinelReport` | 哨兵 AI 综合研判报告 |
| `wiki-ingest-stream` | 后端→前端 | `String` | Wiki 导入进度流 |

## 4. IPC 通信模式

### 4.1 命令调用（invoke）

```typescript
// 前端（经 services/tauri.ts 封装）
const projects = await getProjects();

// 后端
#[tauri::command]
pub fn get_projects(state: State<AppState>) -> Result<Vec<Project>, String> { ... }
```

### 4.2 事件订阅（listen）

```typescript
import { listen } from '@tauri-apps/api/event';
listen('chat-stream', (event) => { /* 处理流式输出 */ });
```

### 4.3 命令注册

全部 **163 个**命令在 `lib.rs` 的 `invoke_handler` 中集中注册。
**新增命令必须在此注册，否则前端调用会失败**。完整清单见 `05-api-contract.md`。

## 5. 数据流总结

| 场景 | 数据流 |
|------|--------|
| 读取数据 | Component → useAsyncData → tauri.ts → invoke → commands/*.rs → SQLite → 返回 |
| 写入数据 | Component → tauri.ts → invoke → commands/*.rs → SQLite → 前端 setData 乐观更新 |
| AI 对话 | Component → chatExecute → invoke → chat.rs → agent::loop_runner → adapter/rllm → HTTP LLM → emit("chat-stream") → 前端 listen |
| 哨兵扫描 | 数据写入 → `sentinel_dirty=true` + `sentinel_notify` → 后台扫描 → 本地规则 + AI 研判 → emit("sentinel-findings"/"sentinel-report") |
| Dream 整合 | 触发 `trigger_dream` → agent::dream → 对话历史 → LLM 总结 → 写入 learnings 表 |
| MCP 工具 | Agent Loop → agent::mcp → rmcp client → stdio/SSE/HTTP Server → 工具结果回传 |
| 文件读写 | Component → tauri.ts → invoke → fs.rs → 路径校验 → std::fs → 返回 |
| 全局搜索 | Cmd+K → GlobalSearch → globalSearch → invoke → search.rs → SQLite LIKE 查询 → 返回 |
| 到期通知 | useDueNotify 轮询 → get_due_tasks → projects.rs → SQLite → 前端系统通知 |

## 6. 安全架构

| 层 | 措施 |
|----|------|
| CSP | `default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'` 等 |
| 文件系统 | `fs.rs` 路径校验：`..` 拒绝、Canonicalize 复检、workspace_root 限制、条目配额 |
| IPC | 所有命令显式注册，无动态调用 |
| 权限 | capabilities/ 中最小化声明（fs / dialog / notification 插件权限） |
| LLM Key | Key 仅存 `settings` 表（本地 SQLite），前端零 Key |
| 错误脱敏 | `redact_url_secrets` 过滤 URL 凭据后输出日志 |
| MCP | Server 配置本地化；工具调用记录于 `tool_calls_log`（含成本估算） |
