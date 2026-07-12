# 06 — 模块规格说明

> Personal OS v1.1.0 | 更新日期: 2025-07-05
>
> 本文档定义 6 大功能模块的边界、职责和实现约束。**模块数量固定为 6 个，不可新增或删除**。

## 模块总览

| # | 模块 ID | 名称 | 导航标签 | 懒加载入口 |
|---|---------|------|----------|------------|
| 1 | `projects` | 项目计划 | 1. 项目计划 | `modules/projects/ProjectsModule.tsx` |
| 2 | `skills` | Skill 管理 | 2. Skill 管理 | `modules/skills/SkillsModule.tsx` |
| 3 | `writing` | 写作室 | 3. 写作室 | `modules/writing/WritingModule.tsx` |
| 4 | `online-docs` | 在线文档 | 4. 在线文档 | `modules/online-docs/OnlineDocsModule.tsx` |
| 5 | `review` | 每日复盘 | 5. 每日复盘 | `modules/review/ReviewModule.tsx` |
| 6 | `settings` | 环境设置 | 环境设置 | `modules/settings/SettingsModule.tsx` |

---

## 1. 项目计划 (`projects`)

### 职责
管理项目全生命周期，支持三级任务分解、看板视图和时间视图。

### 子视图
| 视图 | Store 状态值 | 说明 |
|------|-------------|------|
| 项目列表 | `list` | 默认视图，展示所有项目卡片 |
| 项目详情 | `detail` | 展示三级任务分解（阶段→主任务→子任务），支持优先级/状态机/依赖/里程碑 |
| 看板视图 | `kanban` | 拖拽式看板（todo / in_progress / done），关联卡片拖拽联动 task_subs.status |
| 今日任务 | `today` | 筛选今日到期的子任务 |
| 已逾期 | `overdue` | 筛选已逾期未完成的子任务 |
| 甘特图 | `gantt` | 轻量时间轴（v1.2 新增）：子任务横条 + 依赖箭头 + 里程碑节点，原生 CSS Grid/SVG 实现 |

### 文件结构
```
modules/projects/
├── ProjectsModule.tsx    # 模块入口，根据 activeProjectView 切换子视图
├── ProjectList.tsx       # 项目列表视图
├── ProjectDetail.tsx     # 项目详情（三级任务分解）
├── KanbanBoard.tsx       # 看板视图（支持拖拽）
├── TimeViews.tsx         # 时间视图（今日/逾期）
└── projects.css          # 模块样式
```

### 关键交互
- 子任务打勾 → 调用 `toggle_task_sub`（推进 `status` 并回写 `completed`）→ 重新计算项目进度 (`get_project_progress`)
- 子任务状态机 → 状态下拉 (todo/in_progress/done/blocked/cancelled) → `update_task_sub`
- 子任务优先级 → 优先级选择器 (low/normal/high/urgent) → `update_task_sub`
- 任务依赖 → 依赖弹层 `create_task_relation` / `get_task_relations` / `delete_task_relation`（环检测）
- 阶段里程碑 → 阶段「里程碑开关」+ 目标日期 → `update_phase`（`phase_type='milestone'`）
- 看板拖拽 → `setDraggedCardId` → `move_kanban_card`；若卡片 `source_task_id` 非空则联动 `update_task_sub(status)`
- 子任务「发布到看板」→ `create_kanban_card(projectId, col, title, tags, sourceTaskId)`
- 甘特图 → 读取 `task_subs`(start_date/due_date/status) + `task_relations` + `task_phases`(里程碑) 渲染时间轴
- 全局创建项目信号 → `createProjectSignal` 触发列表视图打开创建表单

---

## 2. Skill 管理 (`skills`)

### 职责
管理 Skill 知识库，支持目录扫描、GitHub 克隆和内容编辑。

### 文件结构
```
modules/skills/
├── SkillsModule.tsx    # 模块入口
└── skills.css          # 模块样式
```

### 关键交互
- 扫描目录 → `scan_skills_directory` → 递归读取 `.md` 文件 → 解析 Frontmatter → upsert 到 SQLite
- GitHub 克隆 → `git_clone_skills` → `git clone` 到本地目录
- 编辑内容 → Modal 弹窗 → `read_text_file` / `write_text_file`

### Frontmatter 规范
```yaml
---
title: 必填
excerpt: 可选
tags: tag1, tag2  # 逗号分隔
---
```

---

## 3. 写作室 (`writing`)

### 职责
Markdown 编辑器，支持文件树浏览、CodeMirror 6 编辑、自动保存。

### 文件结构
```
modules/writing/
├── WritingModule.tsx   # 模块入口
├── FileTree.tsx        # 文件树组件（递归展开/折叠）
├── EditorPane.tsx      # CodeMirror 6 编辑器面板
└── writing.css         # 模块样式
```

### 关键交互
- 文件树 → `read_directory_tree(workspaceRoot)` → 递归渲染
- 打开文件 → `read_text_file` → CodeMirror 加载内容
- 自动保存 → 1.5s 防抖 → `write_text_file`
- 工具栏 → 插入 Markdown 语法（B/I/H/Link）

### CodeMirror 扩展
- `@codemirror/lang-markdown` — Markdown 语法
- `@codemirror/autocomplete` — 自动补全
- `@codemirror/search` — 搜索
- `@codemirror/lint` — Lint
- `@codemirror/commands` — 命令

---

## 4. 在线文档 (`online-docs`)

### 职责
管理在线文档书签，支持内嵌浏览和外链打开。

### 文件结构
```
modules/online-docs/
├── OnlineDocsModule.tsx  # 模块入口
└── online-docs.css       # 模块样式
```

### 关键交互
- 书签 CRUD → `create_bookmark` / `update_bookmark` / `delete_bookmark`
- 内嵌浏览 → `<iframe>` 加载 URL
- 外链打开 → `open_external_url` → 调用系统默认浏览器

---

## 5. 每日复盘 (`review`)

### 职责
每日复盘模板生成与文件管理。

### 文件结构
```
modules/review/
├── ReviewModule.tsx   # 模块入口
└── review.css         # 模块样式
```

### 关键交互
- 生成模板 → `generate_daily_review(reviewRoot)` → 创建 `YYYY-MM/YYYY-MM-DD.md`
- 文件路径 → `reviews` 表索引
- 模板内容 → 固定格式（目标达成 / 问题反思 / 明日规划）

### 文件组织
```
{review_root}/
├── 2025-07/
│   ├── 2025-07-01.md
│   ├── 2025-07-02.md
│   └── 2025-07-05.md
└── 2025-08/
    └── ...
```

---

## 6. 环境设置 (`settings`)

### 职责
工作区配置、CLI 工具检测、Git 状态展示与操作。

### 文件结构
```
modules/settings/
├── SettingsModule.tsx  # 模块入口
└── settings.css        # 模块样式
```

### 关键交互
- 工作区路径 → `set_setting('workspace_root', path)` / `set_setting('skills_root', path)` / `set_setting('review_root', path)`
- CLI 检测 → `detect_cli_tool('git')` / `detect_cli_tool('claude')` 等
- Git 状态 → `git_status(repoPath)` → 显示分支/变更数/最近提交
- Git 提交 → `git_commit_push(repoPath, message)` → `git add . && git commit -m && git push`

---

## 全局组件

### Sidebar (`components/layout/Sidebar.tsx`)
- 渲染 6 个导航项（`navConfig.ts`）
- 内嵌 AI Chat 面板（`SidebarChat.tsx`）
- 活跃 Tab 高亮

### Topbar (`components/layout/Topbar.tsx`)
- 全局搜索按钮（`Cmd+K` / `Ctrl+K`）
- 创建项目按钮（触发 `createProjectSignal`）

### GlobalSearch (`components/common/GlobalSearch.tsx`)
- 跨项目/任务/Skill 搜索
- 调用 `global_search` 命令
- 搜索结果导航到对应模块

### ProgressBar (`components/common/ProgressBar.tsx`)
- 通用进度条组件

### ConfirmDialog (`components/common/ConfirmDialog.tsx`)
- 通用确认弹窗（人性化安全原语）。Portal 渲染至 `document.body`。
- 可达性契约：`role="alertdialog"` + `aria-modal`；打开即聚焦（danger 时聚焦取消钮避免误触）；
  `Esc` 关闭、点击遮罩关闭、`Tab` 焦点陷阱。
- `danger` 属性：确认钮用 error 强调色并显示 ⚠️ 图标，提示不可逆。
- 使用方：在线文档删书签、技能删分类均接入此组件，杜绝无确认的直接删除。

## 导航配置 (`navConfig.ts`)

```typescript
const navItems = [
  { id: 'projects',    label: '1. 项目计划' },
  { id: 'skills',      label: '2. Skill 管理' },
  { id: 'writing',     label: '3. 写作室' },
  { id: 'online-docs', label: '4. 在线文档' },
  { id: 'review',      label: '5. 每日复盘' },
  { id: 'settings',    label: '环境设置' },
];
```
