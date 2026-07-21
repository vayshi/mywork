# 项目计划板块重构 · 今日视图下线 + 固定项目工作区

> 基于 `F:/dbDownloads/watchtower.jsx` 需求的第二期改造（第一期「智能瞭望」已交付）。

## 改动总览

### 1. 下线「今日视图」
- `ProjectsModule.tsx`：`ProjectView` 联合类型移除 `'today'`；删除「今日视图」tab；`TimeViews` 渲染条件由 `(view==='today'||view==='overdue')` 收紧为仅 `view==='overdue'`。
- `TimeViews.tsx`：清除全部 `today` 分支，仅保留「已逾期」逻辑，组件签名收敛为 `view: 'overdue'`。
- 保留「已逾期」时间视图，与项目阶段、看板、甘特图、Backlog、智能瞭望并列。

### 2. 新增「固定的项目工作区」（工作台联动）
进入工作台自动预置一个**不可删除、不可重命名**的分区「项目工作区」（`is_fixed` 标记）。

**后端（Rust）**
- `db.rs`：新增 `ensure_dashboard_schema` 迁移，为 `dashboard_sections` 加 `is_fixed`、`dashboard_cards` 加 `source_project_id`；在 `init_database` 中调用。
- `commands/mod.rs`：`DashboardSection` 加 `is_fixed`；`DashboardCard` 加 `source_project_id`。
- `commands/dashboard.rs`：
  - `get_dashboard_sections` / `create_dashboard_section` 支持 `is_fixed`；
  - `delete_dashboard_section` 对 `is_fixed` 分区拒绝删除；
  - `get_dashboard_cards` 读取 `source_project_id`；
  - `create_dashboard_card` 接受 `source_project_id`；
  - 新增 `ensure_project_workspace`：无 `isFixed` 分区时创建「项目工作区」。
- `lib.rs`：注册 `ensure_project_workspace`。

**前端**
- `services/tauri.ts`：新增 `ensureProjectWorkspace`；`createDashboardSection` 增 `isFixed` 参数；`createDashboardCard` 增 `sourceProjectId` 参数。
- `DashboardModule.tsx`：挂载时调用 `ensureProjectWorkspace` 预置固定工作区。
- `Section.tsx`：`is_fixed` 分区隐藏删除按钮 + 标题前显示 🔒；固定工作区「+ 卡片」改为「绑定项目」——弹出项目选择器，创建 `project_nodes` 卡片。
- `Card.tsx`：`project_nodes` 路由到新卡片，标签 `PROJECT NODES`。

### 3. 新增「项目节点」卡片
- `types/index.ts`：`DashboardCardType` 增 `'project_nodes'`；`DashboardCard` 增 `source_project_id`；新增 `ProjectNodesCardContent { project_id?, project_title? }`。
- `ProjectNodesCard.tsx`（新增）：
  - 未绑定项目 → 显示项目选择器（经 `content` JSON 绑定，复用 `updateDashboardCard`）；
  - 已绑定 → 经 `getGanttData` 拉取子任务，筛选 **due ∈ [今天, 今天+3天] 且未完成** 的节点；
  - 节点列表显示：标题 / 所属主任务 / 到期标签（今、明、后天 / 紧急红色态）；点击经 `setDashboardFocusTarget` + `setActiveModule('projects')` 跳转项目详情。

## 验证结果
| 检查项 | 结果 |
|--------|------|
| `tsc -p tsconfig.json --noEmit` | ✅ 0 错误 |
| 项目+dashboard 测试套件 | ✅ 11/11 通过（含 ProjectNodesCard 4 例冒烟） |
| `cargo check --manifest-path src-tauri/Cargo.toml` | ✅ 编译通过 |

未新增任何 npm 依赖；IPC 全经 `services/tauri`；Rust 迁移向后兼容（旧表自动补列）。

## 涉及文件
- 后端：`src-tauri/src/db.rs`、`commands/mod.rs`、`commands/dashboard.rs`、`lib.rs`
- 前端：`src/types/index.ts`、`src/services/tauri.ts`
- 工作台：`modules/dashboard/DashboardModule.tsx`、`Section.tsx`、`Card.tsx`、`cards/ProjectNodesCard.tsx`（新增）、`dashboard.css`
- 项目计划：`modules/projects/ProjectsModule.tsx`、`TimeViews.tsx`
- 文档：`docs/sdd/06-module-specs.md`
