# Personal OS - Apex Dashboard 集成实施方案

> **目标**：将 [apex-dashboard](https://github.com/PandoraReads/apex-dashboard)（Obsidian 插件）的核心功能重新实现并集成到 personal-os 项目，新增一个"工作台"页面承载，与现有模块形成联动闭环。
>
> **目标项目**：`F:\mywork\personal-os`
> **创建日期**：2026-07-05
> **状态**：方案已确认，待实施

---

## 一、项目背景

### 1.1 apex-dashboard 简介
- Obsidian 社区插件，vanilla JS 实现
- 提供 Memo / Todo / Projects / Notes 四类核心卡片
- 含侧边栏小部件：Week Calendar / Weather / Heatmap / Pomodoro / Reading / Countdown
- 11 套主题，支持拖拽、自定义分区、Quick Actions

### 1.2 personal-os 现状
- 技术栈：React 19 + TypeScript + Vite + Tauri 2 + Zustand + SQLite
- 模块化结构：projects / skills / writing / online-docs / review / settings
- 后端：Rust + rusqlite，命令按域分文件（`commands/projects.rs` 等）
- 前端：模块化懒加载，统一 CSS 设计 token（oklch 颜色系统）
- 默认首页：projects

### 1.3 集成策略
- **不直接复用 apex-dashboard 代码**（Obsidian 插件 API 不兼容）
- 在 personal-os 架构中**重新实现**核心功能
- 沿用现有模块化模式（参考 `modules/review/ReviewModule.tsx`）
- Tauri + SQLite 持久化，复用现有 IPC 模式
- 保持 personal-os 现有视觉风格，不引入新 CSS 框架

---

## 二、联动设计闭环方案

### 2.1 联动连接点识别

| 工作台元素 | 现有模块 | 联动关系 | 数据来源 |
|---|---|---|---|
| Projects 卡片 | projects | 只读门面视图，点击跳转项目详情 | `projects` 表 |
| Todo 卡片 | projects (task_subs) | 游离 todo + 关联项目子任务 | `dashboard_cards.content` + `task_subs` |
| Memo 卡片 | review / writing | 即时捕获 → 升级为复盘/草稿 | `dashboard_cards.content` |
| Notes 卡片 | skills / online-docs | 文件引用列表，点击用对应模块打开 | `dashboard_cards.content` 引用 `skills.file_path` |
| Quick Actions | bookmarks | File/Command 快捷入口 | 复用 `bookmarks` 表（`category='_quick_action'`） |
| Pomodoro | review + task_subs | 专注会话关联任务，复盘汇总 | 新表 `pomodoro_sessions` |
| Reading | skills | 阅读笔记升级为 skill | 新表 `reading_books/sessions` |
| Heatmap | review frontmatter + task_subs | 每日数据聚合 | 只读聚合，不存表 |
| Week Calendar | task_subs.due_date | 本周到期任务条 | 只读聚合 |
| Countdown | projects.due_date | 项目截止倒计时 | `countdowns` 表 + `projects.due_date` |
| Weather | 无 | 独立装饰+实用 | Open-Meteo API |

### 2.2 三大数据流闭环

#### 闭环 1：任务执行闭环
```
projects 创建任务 → 工作台 Todo 聚合今日任务 → Pomodoro 关联任务专注
       ↑                                              ↓
       └── review 读取 pomodoro_sessions 汇总今日专注时长 ←─┘
```
- Todo 卡片支持 `source_task_id` 关联 `task_subs`
- Pomodoro 会话可选挂载 `task_sub_id`，会话结束自动回写时长
- review 模块新增"今日专注"区块，读 `pomodoro_sessions`

#### 闭环 2：知识沉淀闭环
```
Memo 即时捕获 → [[wikilink]] 关联 skill/note → 升级为 writing 草稿
       ↑                                              ↓
       └── Notes 卡片展示参考 ← skills 归档 ← 写作完成 ←─┘
```
- Memo 支持 `[[wikilinks]]`，渲染时查 `skills.title` 与 workspace 文件名
- Memo 提供"升级"按钮：转 writing 草稿 / 转 review 今日条目
- Notes 卡片接受拖入 skills 文件或 workspace 任意文档

#### 闭环 3：项目跟踪闭环
```
projects 创建项目 → 工作台 Projects 卡片门面展示
       ↑                    ↓                ↓
       └── 进度回流 ← Countdown 倒计时 ← Week Calendar 周里程碑
```
- Projects 卡片读 `projects` 表，按 `updated_at` 排序，展示封面/标签/进度
- Countdown 支持 `source_project_id`，自动读 `projects.due_date`
- Week Calendar 聚合本周 `task_subs.due_date`，点击跳转 kanban

### 2.3 交互联动闭环

#### 闭环 A：跨模块跳转
扩展 `src/stores/appStore.ts`：
```ts
// 新增字段
dashboardFocusTarget: { module: ModuleId; id?: string } | null;
setDashboardFocusTarget: (t: { module: ModuleId; id?: string } | null) => void;
```
工作台卡片点击 → `setActiveModule('projects') + setDashboardFocusTarget({id})` → 目标模块 useEffect 监听 focusTarget 自动定位。

#### 闭环 B：数据双向刷新
- 工作台写库后 → 通过 appStore 信号量触发 projects 模块刷新（复用现有 `createProjectSignal` 模式）
- projects 模块写库后 → 工作台挂载时 `useAsyncData` 重新拉取

#### 闭环 C：统一通知
- 复用 `src/hooks/useNotify.tsx`
- 番茄钟完成、任务到期（60s 检查器）、倒计时触发统一走 NotifyProvider

---

## 三、数据模型设计

### 3.1 决策原则（DRY 落实）

| 决策 | 说明 |
|---|---|
| **不新建** `dashboard_quick_actions` 表 | 复用 `bookmarks`，`category='_quick_action'` 区分 |
| **不新建** dashboard 内的 projects 副本 | Projects 卡片只读 `projects` 表，排序配置存 `dashboard_cards.content` |
| **不新建** dashboard 内的 todo 表 | 游离 todo 存 `dashboard_cards.content` JSON，关联任务用 `source_task_id` |
| **新建** `pomodoro_sessions` | 含可选 `task_sub_id` 字段 |
| **新建** `reading_books/sessions` | 独立，与 skills 通过"升级"动作单向流转 |
| **新建** `countdowns` | 含可选 `source_project_id` 字段 |
| **不存** heatmap/week calendar 数据 | 纯只读聚合视图，运行时计算 |
| **不存** weather 数据 | 实时调 Open-Meteo，无缓存 |
| **保留** `heatmap_records` 表 | 用于无 frontmatter 时的手动记录兜底 |

### 3.2 SQLite Schema 扩展

在 `src-tauri/src/db.rs` 的 `init_database` 函数末尾追加（`CREATE INDEX IF NOT EXISTS idx_bookmarks_category ...` 之后）：

```sql
-- ── Dashboard (Apex Dashboard integration) ──────────
CREATE TABLE IF NOT EXISTS dashboard_sections (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    section_type TEXT NOT NULL DEFAULT 'memo',  -- memo | todo | projects | notes
    sort_order INTEGER DEFAULT 0,
    collapsed INTEGER DEFAULT 0,
    created_at TEXT DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS dashboard_cards (
    id TEXT PRIMARY KEY,
    section_id TEXT NOT NULL REFERENCES dashboard_sections(id) ON DELETE CASCADE,
    card_type TEXT NOT NULL DEFAULT 'memo',
    content TEXT DEFAULT '{}',                   -- JSON: { text?, items?, file_refs?, project_filter? }
    source_task_id TEXT DEFAULT '',              -- 关联 task_subs.id（todo 卡片可选）
    gcol INTEGER DEFAULT 1,                      -- grid 列宽
    grow INTEGER DEFAULT 1,                      -- grid 行高
    sort_order INTEGER DEFAULT 0,
    created_at TEXT DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS pomodoro_sessions (
    id TEXT PRIMARY KEY,
    activity TEXT DEFAULT 'focus',
    task_sub_id TEXT DEFAULT '',                 -- 关联 task_subs.id
    started_at TEXT NOT NULL,
    duration_sec INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS reading_books (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    author TEXT DEFAULT '',
    cover_url TEXT DEFAULT '',
    total_pages INTEGER DEFAULT 0,
    current_page INTEGER DEFAULT 0,
    created_at TEXT DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS reading_sessions (
    id TEXT PRIMARY KEY,
    book_id TEXT NOT NULL REFERENCES reading_books(id) ON DELETE CASCADE,
    started_at TEXT NOT NULL,
    duration_sec INTEGER NOT NULL,
    from_page INTEGER DEFAULT 0,
    to_page INTEGER DEFAULT 0
);

CREATE TABLE IF NOT EXISTS countdowns (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    target_date TEXT NOT NULL,
    source_project_id TEXT DEFAULT '',           -- 关联 projects.id
    sort_order INTEGER DEFAULT 0
);

CREATE TABLE IF NOT EXISTS heatmap_records (
    date TEXT PRIMARY KEY,
    value REAL DEFAULT 0.0,
    label TEXT DEFAULT ''
);

CREATE INDEX IF NOT EXISTS idx_dashboard_cards_section_id ON dashboard_cards(section_id);
CREATE INDEX IF NOT EXISTS idx_pomodoro_sessions_started_at ON pomodoro_sessions(started_at);
CREATE INDEX IF NOT EXISTS idx_pomodoro_sessions_task_sub_id ON pomodoro_sessions(task_sub_id);
CREATE INDEX IF NOT EXISTS idx_reading_sessions_book_id ON reading_sessions(book_id);
CREATE INDEX IF NOT EXISTS idx_countdowns_source_project_id ON countdowns(source_project_id);
```

---

## 四、实施任务清单

### 4.1 优先级与范围

| 优先级 | 范围 | 闭环目标 |
|---|---|---|
| **P0** | Projects 卡片 + Todo 卡片（游离+关联） + Quick Actions + 跨模块跳转 | 任务执行闭环骨架 |
| **P1** | Pomodoro（关联任务） + Countdown（关联项目） + Week Calendar | 任务执行闭环完整 + 项目跟踪闭环 |
| **P2** | Memo 升级 + Notes 引用 + Heatmap + Reading | 知识沉淀闭环 |
| **P3** | Weather + 拖拽分区调整大小 | 体验增强 |

**本次实施范围**：P0 + P1

### 4.2 详细任务列表

#### 后端（Rust / Tauri）

- [ ] **T1** `src-tauri/src/db.rs`：扩展 schema，按 §3.2 追加 7 张表与 5 个索引
- [ ] **T2** 创建 `src-tauri/src/commands/dashboard.rs`，实现以下命令：
  - Sections: `get_dashboard_sections`, `create_dashboard_section`, `update_dashboard_section`, `delete_dashboard_section`, `reorder_dashboard_sections`
  - Cards: `get_dashboard_cards`, `create_dashboard_card`, `update_dashboard_card`, `delete_dashboard_card`, `reorder_dashboard_cards`
  - Quick Actions: 复用 bookmarks，`category='_quick_action'`（无需新命令）
  - Pomodoro: `start_pomodoro`, `complete_pomodoro`, `get_pomodoro_today`, `get_pomodoro_stats`
  - Countdown: `get_countdowns`, `create_countdown`, `update_countdown`, `delete_countdown`
  - Heatmap: `get_heatmap_records`, `upsert_heatmap_record`
- [ ] **T3** `src-tauri/src/commands/mod.rs`：添加 `pub mod dashboard;` 与共享类型定义
- [ ] **T4** `src-tauri/src/lib.rs`：在 `invoke_handler!` 注册所有新命令

#### 前端（React / TypeScript）

- [ ] **T5** `src/types/index.ts`：
  - `ModuleId` 新增 `'dashboard'`
  - 新增类型：`DashboardSection`, `DashboardCard`, `PomodoroSession`, `Countdown`, `HeatmapRecord`
- [ ] **T6** `src/services/tauri.ts`：新增所有 dashboard 相关 IPC 函数
- [ ] **T7** `src/stores/appStore.ts`：
  - 新增 `dashboardFocusTarget` 字段与 `setDashboardFocusTarget` setter
  - 默认 `activeModule` 改为 `'dashboard'`
- [ ] **T8** `src/components/icons/index.tsx`：新增 `IconDashboard`
- [ ] **T9** `src/components/layout/navConfig.ts`：在列表首位添加 `{ id: 'dashboard', label: '0. 工作台' }`
- [ ] **T10** `src/components/layout/Sidebar.tsx`：在 `iconMap` 添加 `dashboard: IconDashboard`
- [ ] **T11** `src/App.tsx`：
  - 添加 `const DashboardModule = lazy(...)`
  - 在 `renderModule` switch 添加 `case 'dashboard'`
- [ ] **T12** 创建 `src/modules/dashboard/` 目录：
  - `DashboardModule.tsx` - 主页面（侧边栏 + 主区）
  - `dashboard.css` - 样式
  - `Section.tsx` - 分区容器（可折叠、可拖拽）
  - `Card.tsx` - 卡片通用外壳
  - `cards/MemoCard.tsx` - Memo 卡片（textarea + wikilink 渲染）
  - `cards/TodoCard.tsx` - Todo 卡片（清单 + 进度条 + 关联任务）
  - `cards/ProjectsCard.tsx` - Projects 卡片（只读 projects 表）
  - `cards/NotesCard.tsx` - Notes 卡片（文件引用列表）
  - `QuickActions.tsx` - 快捷入口（复用 bookmarks API）
- [ ] **T13** 创建 `src/modules/dashboard/widgets/` 目录：
  - `WeekCalendar.tsx` - 周历条（聚合 task_subs.due_date）
  - `Pomodoro.tsx` - 番茄钟（关联任务，会话入库）
  - `Countdown.tsx` - 倒计时（可关联 projects.due_date）

#### 验证

- [ ] **T14** 运行 `cargo check` 验证后端编译
- [ ] **T15** 运行 `pnpm tsc --noEmit` 验证前端类型
- [ ] **T16** 运行 `pnpm test` 验证现有测试通过
- [ ] **T17** 手动验证：启动 dev，确认工作台首页加载、4 种卡片可创建编辑、P0+P1 闭环可走通

---

## 五、关键约束

1. **ModuleId 新增 `'dashboard'`**，作为默认首页（替换当前 `'projects'`）
2. 工作台所有卡片内容存 `dashboard_cards.content` JSON，避免表爆炸
3. 跨模块数据流必须通过 Tauri IPC，不绕过 SQLite
4. 工作台不引入新 CSS 框架，复用 `src/styles/global.css` 设计 token
5. Weather 调用走前端 `fetch`（Open-Meteo 免费无 key），不经 Rust 后端
6. Quick Actions 复用 bookmarks 表，通过 `category='_quick_action'` 区分
7. Projects 卡片只读 projects 表，不存副本
8. 拖拽实现使用原生 HTML5 Drag and Drop API，不引入新依赖

---

## 六、参考文件位置

| 用途 | 路径 |
|---|---|
| 现有模块参考 | `src/modules/review/ReviewModule.tsx` |
| 后端命令参考 | `src-tauri/src/commands/bookmarks.rs` |
| 类型定义 | `src/types/index.ts` |
| IPC 服务层 | `src/services/tauri.ts` |
| 状态管理 | `src/stores/appStore.ts` |
| 全局样式 | `src/styles/global.css` |
| 应用样式 | `src/styles/app.css` |
| 路由配置 | `src/App.tsx` |
| 导航配置 | `src/components/layout/navConfig.ts` |
| 侧边栏 | `src/components/layout/Sidebar.tsx` |
| 图标 | `src/components/icons/index.tsx` |
| 数据库初始化 | `src-tauri/src/db.rs` |
| 命令注册 | `src-tauri/src/lib.rs` |
| 命令模块 | `src-tauri/src/commands/mod.rs` |

---

## 七、恢复工作的指令

重新打开 `F:\mywork\personal-os` 后，向 AI 发送：

> 读取 dashboard-implementation-plan.md（位于上一个工作目录），按方案继续实施 P0+P1。

AI 应：
1. 读取本文档
2. 从 §4.2 任务列表的 T1 开始顺序执行
3. 每完成一项打勾并继续下一项
4. 遇到设计冲突时回到 §二、§三 确认

---

**文档版本**：v1.0
**最后更新**：2026-07-05
