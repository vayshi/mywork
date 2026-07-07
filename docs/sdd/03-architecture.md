# 03 — 架构设计

> Personal OS v1.1.0 | 更新日期: 2025-07-05

## 1. 整体架构

```
┌─────────────────────────────────────────────────────────┐
│                    Tauri Window (WebView2)               │
│  ┌─────────────────────────────────────────────────────┐ │
│  │                  React 19 Frontend                   │ │
│  │  ┌──────────┐  ┌──────────────────────────────────┐ │ │
│  │  │ Sidebar  │  │         Main Content Area         │ │ │
│  │  │ + Chat   │  │  ┌──────────────────────────────┐ │ │ │
│  │  │          │  │  │   Active Module (Lazy Load)  │ │ │ │
│  │  │ Nav(6)   │  │  │  Projects / Skills / Writing │ │ │ │
│  │  └──────────┘  │  │  OnlineDocs / Review / Settings│ │ │
│  │                │  └──────────────────────────────┘ │ │ │
│  │  ┌──────────────────────────────────────────────┐  │ │
│  │  │  Topbar (Search Cmd+K / Create Project)      │  │ │
│  │  └──────────────────────────────────────────────┘  │ │
│  └───────────────────────┬─────────────────────────────┘ │
│                          │ invoke()                       │
│  ┌───────────────────────▼─────────────────────────────┐ │
│  │              Tauri IPC Bridge (51 Commands)          │ │
│  └───────────────────────┬─────────────────────────────┘ │
│  ┌───────────────────────▼─────────────────────────────┐ │
│  │                 Rust Backend (Tauri 2)               │ │
│  │  ┌──────────┐  ┌──────────┐  ┌───────────────────┐  │ │
│  │  │ commands │  │    fs    │  │     adapter       │  │ │
│  │  │   .rs    │  │   .rs    │  │  (AI Providers)   │  │ │
│  │  └────┬─────┘  └────┬─────┘  └────────┬──────────┘  │ │
│  │       │              │                  │             │ │
│  │  ┌────▼─────┐  ┌─────▼──────┐  ┌───────▼──────────┐  │ │
│  │  │ SQLite   │  │ Filesystem │  │ CLI Subprocess   │  │ │
│  │  │ (8 tables)│  │ (.md/.txt) │  │ (claude/codex..) │  │ │
│  │  └──────────┘  └────────────┘  └──────────────────┘  │ │
│  └─────────────────────────────────────────────────────┐ │
└─────────────────────────────────────────────────────────┘
```

## 2. 前端架构

### 2.1 组件层次

```
App.tsx (根组件)
├── NotifyProvider (通知上下文)
├── Sidebar (侧边栏：导航 + AI Chat)
├── Topbar (顶栏：全局搜索 + 创建项目)
├── GlobalSearch (Cmd+K 全局搜索弹窗)
└── <Suspense> (模块懒加载)
    ├── ProjectsModule    ← lazy()
    ├── SkillsModule      ← lazy()
    ├── WritingModule     ← lazy()
    ├── ReviewModule      ← lazy()
    ├── OnlineDocsModule  ← lazy()
    └── SettingsModule    ← lazy()
```

### 2.2 状态管理

使用 **Zustand** 单一全局 Store（`appStore.ts`），仅管理跨模块共享的状态：

```typescript
interface AppStore {
  activeModule: ModuleId;           // 当前激活模块
  activeProjectView: ProjectView;   // 项目子视图
  draggedCardId: string | null;     // 看板拖拽状态
  createProjectSignal: number;      // 创建项目信号量
}
```

**设计原则**：
- 模块内部状态使用 React `useState` / `useReducer`，不上提到全局 Store
- 数据获取统一使用 `useAsyncData` Hook（封装了 loading/error/reload/setData）
- 服务层调用统一通过 `services/tauri.ts`，不直接在组件中 `invoke()`

### 2.3 数据获取模式

```
Component
    │
    │ useAsyncData(() => getProjects(), [])
    │
    ▼
hooks/useAsyncData.ts  ← 通用异步数据 Hook
    │
    │ invoke<T>('command_name', { params })
    │
    ▼
services/tauri.ts      ← IPC 封装层（类型安全）
    │
    │ @tauri-apps/api/core invoke()
    │
    ▼
Rust Backend (commands.rs)
```

### 2.4 模块懒加载

所有功能模块通过 `React.lazy()` 按需加载，实现代码分割：

```typescript
const ProjectsModule = lazy(() => import('./modules/projects/ProjectsModule'));
// ...其他模块同理
```

每个模块是独立的 Chunk，首屏只加载 `projects` 模块。

### 2.5 样式系统

- **纯 CSS + CSS 变量**，不使用 CSS 框架
- 主题通过 CSS 变量切换（`--bg`, `--fg`, `--muted`, `--accent` 等）
- 每个模块有独立的 CSS 文件（`projects.css`, `writing.css` 等）
- 全局样式在 `styles/global.css` 和 `styles/app.css`

## 3. 后端架构

### 3.1 模块划分

| Rust 模块 | 职责 | 对应文件 |
|-----------|------|----------|
| `lib.rs` | Tauri Builder、插件注册、Command 注册、数据库初始化 | `lib.rs` |
| `db.rs` | SQLite 连接管理、`AppState`、数据库 Schema 初始化 | `db.rs` |
| `commands.rs` | 全部业务 CRUD 命令（Projects/Tasks/Kanban/Skills/Bookmarks/Reviews/Settings/Search/Backlinks/Git/Chat） | `commands.rs` |
| `fs.rs` | 文件系统操作（目录树、读写文件、Frontmatter 解析、路径安全校验） | `fs.rs` |
| `adapter/` | AI CLI Provider 适配器（Claude/Codex/OpenCode/Gemini） | `adapter/mod.rs` |

### 3.2 AppState

```rust
pub struct AppState {
    pub db: Mutex<Connection>,  // SQLite 连接（线程安全）
}
```

- 通过 `app.manage()` 注入 Tauri 状态
- 命令通过 `State<AppState>` 获取数据库连接
- 使用 `Mutex` 保证线程安全

### 3.3 数据库初始化流程

```
app.setup()
    │
    ├── resolve app_data_dir()
    ├── create_dir_all()  (确保目录存在)
    ├── Connection::open("personal-os.db")
    ├── db::init_database()  (CREATE TABLE IF NOT EXISTS × 8)
    └── app.manage(AppState { db: Mutex::new(conn) })
```

### 3.4 文件系统安全

`fs.rs` 中的 `validate_path()` 函数实现路径安全校验：

1. **拒绝 `..` 路径组件** — 防止目录遍历
2. **Canonicalize 路径** — 解析符号链接
3. **验证路径在 workspace_root 内** — 防止越权访问
4. **文件类型白名单** — 只处理 `.md` / `.txt`

### 3.5 AI Provider 适配器模式

```rust
pub trait AiProvider: Send + Sync {
    fn name(&self) -> &str;
    fn display_name(&self) -> &str;
    fn execute(&self, message: &str, on_line: &dyn Fn(String)) -> Result<(), String>;
    fn is_available(&self) -> bool;
}
```

- 4 个实现：`ClaudeProvider`, `CodexProvider`, `OpenCodeProvider`, `GeminiProvider`
- `first_available()` 按优先级返回第一个可用的 Provider
- 通过 `spawn_and_stream()` 启动子进程，逐行流式输出
- 输出通过 Tauri Event (`chat-stream`) 推送到前端

## 4. IPC 通信模式

### 4.1 命令调用（invoke）

前端 → 后端的标准调用模式：

```typescript
// 前端
const projects = await invoke<Project[]>('get_projects');

// 后端
#[tauri::command]
pub fn get_projects(state: State<AppState>) -> Result<Vec<Project>, String> { ... }
```

### 4.2 事件推送（emit/listen）

后端 → 前端的流式推送模式（用于 AI Chat）：

```typescript
// 前端监听
import { listen } from '@tauri-apps/api/event';
listen('chat-stream', (event) => { /* 处理流式输出 */ });

// 后端推送
app.emit("chat-stream", line.to_string())?;
```

### 4.3 命令注册

全部 51 个命令在 `lib.rs` 的 `invoke_handler` 中集中注册。**新增命令必须在此注册，否则前端调用会失败**。

## 5. 数据流总结

| 场景 | 数据流 |
|------|--------|
| 读取数据 | Component → useAsyncData → tauri.ts → invoke → commands.rs → SQLite → 返回 |
| 写入数据 | Component → tauri.ts → invoke → commands.rs → SQLite → 前端 setData 乐观更新 |
| AI 对话 | Component → chatExecute → invoke → commands.rs → adapter → CLI 子进程 → emit("chat-stream") → 前端 listen |
| 文件读写 | Component → tauri.ts → invoke → fs.rs → validate_path → std::fs → 返回 |
| 全局搜索 | Cmd+K → GlobalSearch → globalSearch → invoke → commands.rs → SQLite LIKE 查询 → 返回 |

## 6. 安全架构

| 层 | 措施 |
|----|------|
| CSP | `default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'` |
| 文件系统 | 路径校验（validate_path）、`..` 拒绝、workspace_root 限制 |
| IPC | 所有命令显式注册，无动态调用 |
| 权限 | capabilities/ 中最小化声明 |
| AI 子进程 | 通过 CLI 适配器间接调用，不直接执行用户输入的 shell 命令 |
