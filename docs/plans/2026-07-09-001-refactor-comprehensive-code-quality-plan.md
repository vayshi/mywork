---
title: Comprehensive Code Quality Review and Fix
date: 2026-07-09
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
execution: code
product_contract_source: ce-plan-bootstrap
supersedes: docs/plans/full-review-fix.md
---

# Comprehensive Code Quality Review and Fix

## Goal Capsule

全面检查 Personal OS 项目（Tauri 2 + React 19 + Rust）代码，修复已发现的 Bug（功能失效、安全漏洞、内存泄漏）、消除过度设计与冗余代码（DRY 违规、死代码、重复模板）、优化代码质量（性能、一致性、可维护性），通过测试验收循环直到无问题。本计划取代 `docs/plans/full-review-fix.md`，合并其未完成项并扩展为更全面的审查。

## Problem Frame

通过对 Rust 后端（`src-tauri/src/`）和前端（`src/`）的深度审查，共发现 38 个问题：

- **Bug 类（11 项）**：3 个 Rust 后端功能失效（命令未注册、表缺失、哨兵失明）、1 个 XSS 安全漏洞、4 个前端功能/性能 Bug（输入串台、展开重载、N+1 查询、事件泄漏）、3 个状态一致性问题。
- **过度设计/冗余（11 项）**：AI 调用模板 4 处重复、schema 重复建表、CodeMirror 配置重复、状态/优先级常量 4 处重复、日期工具 3 处重复、parseTags 重复实现、3 个无意义包装函数。
- **代码质量（16 项）**：N+1 查询、O(S×R) 与 O(F×D) 复杂度、原生 confirm/prompt 与 ConfirmDialog 不一致、未使用 state、内嵌组件定义、`as any` 类型断言、数组索引 key 等。

## Scope Boundaries

### In Scope

- 修复所有高/中严重度 Bug（命令未注册、表缺失、哨兵失明、XSS、输入串台、展开重载、事件泄漏、N+1 查询）
- 消除主要 DRY 违规（AI 调用模板、schema 建表、CodeMirror、常量、日期工具、parseTags）
- 移除死代码与无意义包装函数
- 修复明确的代码质量问题（O(n²)、未使用 state、内嵌组件、原生 confirm 统一）

### Out of Scope

- `completed`/`status` 双字段长期迁移到单一 `status`（涉及数据库 schema 重构，风险高，单独处理）
- `services/tauri.ts` 按模块拆分（当前规模可控，非必要）
- 引入 markdown 解析 crate（`pulldown-cmark`）替换手写解析（依赖新增，单独评估）
- `useAsyncData` 条件加载能力扩展（接口设计变更，单独规划）

### Deferred to Follow-Up Work

- `task_subs.completed`/`status` 双字段统一迁移
- `services/tauri.ts` 按业务域拆分
- 手写 markdown 解析器替换为 crate

## Key Technical Decisions

### KTD-1: 命令注册策略 — 补注册而非删除

8 个未注册命令中，`update_project`、`get_completion_trend`、`get_pomodoro_today`、`reorder_dashboard_sections`、`reorder_dashboard_cards`、`get_context` 是功能缺口，应补注册；`get_heatmap_records`/`upsert_heatmap_record` 因 `heatmap_records` 表不存在且前端无调用，删除命令与 `HeatmapRecord` 结构体（热力图功能从未落地）。

### KTD-2: AI 调用模板收敛为 `run_provider_capture`

在 `adapter/mod.rs` 新增 `run_provider_capture(provider, prompt, on_line: Option<Arc<dyn Fn(String)+Send+Sync>>) -> Result<String, String>`，统一 `ai_tag_bookmark`、`ai_summarize_bookmark`、`build_plan_from_provider`、`translate_to_chinese` 四处调用。保持行为不变（spawn_blocking + 流式回调 + 错误捕获），仅消除重复。

### KTD-3: CodeMirror 共享 Hook — `useCodeMirror`

抽取 `useCodeMirror(filePath: string)` Hook 到 `src/hooks/useCodeMirror.ts`，封装 EditorState 创建、主题常量、basicSetup、updateListener。`EditorPane` 与 `ReviewModule` 共用，消除约 100 行重复。主题常量 `editorTheme` 单独导出。

### KTD-4: 项目常量与日期工具集中化

新建 `src/modules/projects/constants.ts` 导出 `PRIORITY_ORDER`、`STATUS_LABELS`、`STATUS_LIST`；新建 `src/utils/date.ts` 导出 `daysUntil(target)`、`dueUrgencyClass(target)`、`formatDueDate(target)`。各模块删除本地定义改为 import。

### KTD-5: 事件监听清理模式 — `cancelled` 标志

`listen()` 返回 Promise，cleanup 在 resolve 前执行时 `unlisten` 为 undefined。统一引入 `let cancelled = false` 模式：`.then(fn => { if (cancelled) fn(); else unlisten = fn })`，cleanup 中 `if (unlisten) unlisten()`。

### KTD-6: 哨兵脏标记补齐策略

在 `create_task_main`、`update_task_main`、`delete_task_main`、`move_kanban_card`、`create_kanban_card`、`delete_kanban_card`、`create_task_relation`、`delete_task_relation` 8 个命令的 `db.execute` 成功后补 `state.mark_sentinel_dirty()`，与现有 `create_task_sub` 等保持一致。

## Implementation Units

### U1. 补注册未注册的 Tauri 命令

- **Goal**: 让前端可调用 `update_project` 等 6 个已定义但未注册的命令
- **Requirements**: 修复功能失效 Bug
- **Dependencies**: 无
- **Files**:
  - `src-tauri/src/lib.rs` (修改 `generate_handler!` 列表)
- **Approach**: 在 `lib.rs` 的 `generate_handler!` 宏中补齐 `update_project`、`get_completion_trend`、`get_pomodoro_today`、`reorder_dashboard_sections`、`reorder_dashboard_cards`、`get_context` 6 个命令
- **Patterns to follow**: 现有 `generate_handler!` 注册风格
- **Test scenarios**:
  - Happy path: 编译通过，`cargo test --lib` 全部通过
  - Integration: 前端调用 `update_project` 能正常更新项目
- **Verification**: `cargo build` 成功，`cargo test` 通过

### U2. 删除未落地的 heatmap 功能（死代码清理）

- **Goal**: 移除 `heatmap_records` 表缺失导致的死代码
- **Requirements**: 修复运行时错误风险
- **Dependencies**: 无
- **Files**:
  - `src-tauri/src/commands/dashboard.rs` (删除 `get_heatmap_records`、`upsert_heatmap_record` 函数)
  - `src-tauri/src/commands/mod.rs` (删除 `HeatmapRecord` 结构体)
  - `src-tauri/src/db.rs` (若有相关引用则清理)
- **Approach**: 删除 `get_heatmap_records`/`upsert_heatmap_record` 命令函数、`HeatmapRecord` 结构体及相关 import。不建表（功能从未落地，前端无调用）
- **Test scenarios**:
  - Happy path: 编译通过，无未使用警告
  - Edge case: 确认无其他代码引用 `HeatmapRecord`
- **Verification**: `cargo build` 成功，`cargo clippy` 无相关警告

### U3. 补齐哨兵脏标记调用

- **Goal**: 让风险扫描感知 task_main/kanban/relation 的写操作
- **Requirements**: 修复哨兵失明 Bug
- **Dependencies**: 无
- **Files**:
  - `src-tauri/src/commands/projects.rs` (8 个命令函数)
- **Approach**: 在 `create_task_main`、`update_task_main`、`delete_task_main`、`move_kanban_card`、`create_kanban_card`、`delete_kanban_card`、`create_task_relation`、`delete_task_relation` 的 `db.execute`/`db.execute_batch` 成功后添加 `state.mark_sentinel_dirty();`
- **Patterns to follow**: 现有 `create_task_sub`（第 345 行）的 `mark_sentinel_dirty` 调用风格
- **Test scenarios**:
  - Happy path: `cargo test` 全部通过
  - Integration: 写操作后哨兵 `is_dirty` 为 true（若已有相关测试则扩展）
- **Verification**: `cargo test` 通过，`cargo clippy` 无警告

### U4. 修复 EditorPane XSS 漏洞

- **Goal**: 防止 Markdown 预览执行恶意 HTML/JS
- **Requirements**: 修复安全漏洞 P0
- **Dependencies**: 无
- **Files**:
  - `src/modules/writing/EditorPane.tsx` (修改 `simpleMarkdownToHtml` 函数)
- **Approach**: 在 `simpleMarkdownToHtml` 中对所有非代码块的文本内容先做 HTML 实体转义（`&`、`<`、`>`、`"`、`'`），再做 Markdown 替换；链接 URL 校验只允许 `http:`/`https:`/`mailto:` 协议，拒绝 `javascript:`。不引入新依赖（项目规则禁止引入 UI 库）
- **Test scenarios**:
  - Happy path: 正常 Markdown 渲染不受影响（标题、列表、代码块、链接）
  - Error path: `<img src=x onerror=alert(1)>` 被转义不执行
  - Error path: `<script>alert(1)</script>` 被转义不执行
  - Edge case: `[link](javascript:alert(1))` 链接被拒绝
- **Verification**: 手动验证恶意输入不执行，`npx vitest run` 通过

### U5. 修复 KanbanBoard 三列输入串台

- **Goal**: 让 3 个 Kanban 列拥有独立的输入状态
- **Requirements**: 修复功能 Bug P1
- **Dependencies**: 无
- **Files**:
  - `src/modules/projects/KanbanBoard.tsx`
- **Approach**: 将 `newTitle`/`newTags` 从单例 `useState` 改为 `Record<string, { title: string; tags: string }>`，key 为列 ID（todo/in_progress/done）。每列输入框读写 `newTitle[column.id]`
- **Patterns to follow**: React 受控组件模式
- **Test scenarios**:
  - Happy path: A 列输入不影响 B 列输入框
  - Happy path: 在 A 列输入并点击 B 列「+」时使用 B 列的（空）输入
  - Edge case: 清空一列输入不影响其他列
- **Verification**: `npx vitest run` 通过

### U6. 修复 ProjectDetail 展开触发全量重载

- **Goal**: 展开/折叠阶段不重新拉取整个项目树
- **Requirements**: 修复性能 Bug P1
- **Dependencies**: 无
- **Files**:
  - `src/modules/projects/ProjectDetail.tsx`
- **Approach**: 将 `loadData` 的 `useCallback` 依赖数组移除 `expandedPhases.size`，只保留 `projectId`。首次自动展开逻辑移到独立的 `useEffect`（依赖 `projectId` + phases 首次加载）
- **Test scenarios**:
  - Happy path: 展开阶段不触发 `loadData` 重建
  - Happy path: 切换项目时正确触发 `loadData`
  - Integration: 首次加载仍能自动展开第一个阶段
- **Verification**: `npx vitest run` 通过

### U7. 修复事件监听泄漏（SentinelBar + SkillsModule）

- **Goal**: 组件卸载时正确取消 Tauri 事件订阅
- **Requirements**: 修复内存泄漏 P1
- **Dependencies**: 无
- **Files**:
  - `src/modules/dashboard/SentinelBar.tsx`
  - `src/modules/skills/SkillsModule.tsx`
- **Approach**: 引入 `cancelled` 标志模式（KTD-5）：`listen()` 的 `.then(fn => { if (cancelled) fn(); else unlisten = fn })`，cleanup 中 `if (unlisten) unlisten(); cancelled = true`
- **Patterns to follow**: Tauri 事件监听清理的标准模式
- **Test scenarios**:
  - Happy path: 组件正常挂载时事件订阅生效
  - Edge case: 组件在 `listen()` resolve 前卸载时不泄漏
- **Verification**: `npx vitest run` 通过

### U8. 收敛 AI Provider 调用模板

- **Goal**: 消除 4 处重复的 `spawn_blocking` + 流式捕获模板
- **Requirements**: DRY 优化
- **Dependencies**: 无
- **Files**:
  - `src-tauri/src/adapter/mod.rs` (新增 `run_provider_capture`)
  - `src-tauri/src/commands/bookmarks.rs` (改用 `run_provider_capture`)
  - `src-tauri/src/commands/plan.rs` (改用 `run_provider_capture`)
  - `src-tauri/src/commands/skills.rs` (改用 `run_provider_capture`)
- **Approach**: 在 `adapter/mod.rs` 新增 `pub async fn run_provider_capture(provider: Box<dyn AiProvider>, prompt: &str, on_line: Option<Arc<dyn Fn(String) + Send + Sync>>) -> Result<String, String>`，封装 spawn_blocking + 流式回调 + 错误捕获。四处调用点改为调用它
- **Patterns to follow**: 现有 `bookmarks.rs:381-399` 的模板（作为提取基准）
- **Test scenarios**:
  - Happy path: `ai_tag_bookmark` 行为不变（流式输出 + 最终结果）
  - Happy path: `build_plan_from_provider` 行为不变
  - Happy path: `translate_to_chinese` 行为不变
  - Error path: provider 错误正确传播
- **Verification**: `cargo test` 通过，`cargo clippy` 无警告

### U9. 删除 schema 重复建表

- **Goal**: 消除 `ensure_memory_schema`/`ensure_projects_schema` 中的冗余 CREATE TABLE
- **Requirements**: DRY 优化
- **Dependencies**: 无
- **Files**:
  - `src-tauri/src/db.rs` (清理 `ensure_memory_schema`、`ensure_projects_schema`)
- **Approach**: 保留 `init_database` 中的 CREATE TABLE IF NOT EXISTS；`ensure_memory_schema`/`ensure_projects_schema` 只保留 ALTER TABLE ADD COLUMN 迁移逻辑，删除重复的 CREATE TABLE 块
- **Test scenarios**:
  - Happy path: 数据库初始化正常，表存在
  - Edge case: 已有数据库迁移不报错
- **Verification**: `cargo test` 通过

### U10. 抽取 CodeMirror 共享 Hook

- **Goal**: 消除 EditorPane 与 ReviewModule 约 100 行重复
- **Requirements**: DRY 优化
- **Dependencies**: 无
- **Files**:
  - `src/hooks/useCodeMirror.ts` (新建)
  - `src/modules/writing/EditorPane.tsx` (改用 Hook)
  - `src/modules/review/ReviewModule.tsx` (改用 Hook)
- **Approach**: 新建 `useCodeMirror(filePath: string)` Hook，返回 `{ editorRef, setContent, getContent, insertMarkdown }`。主题常量 `editorTheme` 导出。`formatInsert`/`insertMarkdown` 工具函数也共享
- **Patterns to follow**: 现有 EditorPane 的 CodeMirror 初始化逻辑
- **Test scenarios**:
  - Happy path: EditorPane 编辑/保存行为不变
  - Happy path: ReviewModule 编辑/保存行为不变
  - Integration: 自动保存防抖仍为 1500ms
- **Verification**: `npx tsc --noEmit` 通过，`npx vitest run` 通过

### U11. 集中项目常量与日期工具

- **Goal**: 消除状态/优先级常量 4 处重复、日期工具 3 处重复、parseTags 重复
- **Requirements**: DRY 优化
- **Dependencies**: 无
- **Files**:
  - `src/modules/projects/constants.ts` (新建)
  - `src/utils/date.ts` (新建)
  - `src/modules/projects/BacklogView.tsx` (改用共享常量)
  - `src/modules/projects/TimeViews.tsx` (改用共享常量)
  - `src/modules/projects/ProjectDetail.tsx` (改用共享常量)
  - `src/modules/projects/ProjectList.tsx` (改用共享常量 + 外提函数)
  - `src/modules/dashboard/cards/ProjectsCard.tsx` (改用共享日期工具)
  - `src/modules/dashboard/widgets/Countdown.tsx` (改用共享日期工具)
  - `src/modules/online-docs/OnlineDocsModule.tsx` (改用 `utils/tags.ts` 的 parseTags)
- **Approach**: 新建 `constants.ts` 导出 `PRIORITY_ORDER`、`STATUS_LABELS`、`STATUS_LIST`；新建 `date.ts` 导出 `daysUntil`、`dueUrgencyClass`、`formatDueDate`；各模块删除本地定义改为 import。`ProjectList` 中的纯函数（`parseTags`、`formatDueDate`、`getDueDateStatus`、`getProjectStatus`、`getAvatarChar`）移到组件外部或 utils
- **Test scenarios**:
  - Happy path: 各模块渲染结果不变
  - Edge case: parseTags 兼容旧逗号分隔格式（OnlineDocsModule）
- **Verification**: `npx tsc --noEmit` 通过，`npx vitest run` 通过

### U12. 统一原生 confirm/prompt 为 ConfirmDialog

- **Goal**: 消除 5 处原生对话框与 ConfirmDialog 不一致
- **Requirements**: UX 一致性
- **Dependencies**: 无
- **Files**:
  - `src/modules/writing/FileTree.tsx` (行 58、104)
  - `src/modules/projects/ProjectList.tsx` (行 75)
  - `src/modules/dashboard/Section.tsx` (行 104)
  - `src/modules/skills/SkillLane.tsx` (行 171，删除双重确认)
- **Approach**: 删除 `window.confirm()`/`window.prompt()` 调用，改用项目已有的 `ConfirmDialog` 组件。`SkillLane` 删除本地 `confirm()`，由父组件 `SkillsModule` 的 `ConfirmDialog` 统一确认。`FileTree` 的右键 prompt 改为内联输入或简化交互
- **Patterns to follow**: 现有 `SkillsModule` 的 `ConfirmDialog` 用法
- **Test scenarios**:
  - Happy path: 删除项目时弹出 ConfirmDialog
  - Happy path: 重命名文件时通过 ConfirmDialog 输入新名
  - Edge case: SkillLane 删除只弹一次确认
- **Verification**: `npx vitest run` 通过

### U13. 清理死代码与无意义包装

- **Goal**: 移除 3 个无意义包装函数 + GlobalSearch 死代码
- **Requirements**: 冗余清理
- **Dependencies**: 无
- **Files**:
  - `src-tauri/src/commands/chat.rs` (删除 `first_available` 包装，直接调 `first_available_provider`)
  - `src-tauri/src/commands/skills.rs` (删除 `walk_dir_for_md` 包装，直接调 `crate::fs::walk_dir_for_md`)
  - `src-tauri/src/agent.rs` (删除 `make_finding` 的 `_conn` 参数)
  - `src/components/common/GlobalSearch.tsx` (删除空操作 Cmd+K 注册)
- **Approach**: 删除包装函数，调用点直接调用底层函数；删除 `make_finding` 的 `_conn` 参数及所有调用点的 `conn,` 实参；删除 GlobalSearch 的 `useCmdK(() => {})` 空注册
- **Test scenarios**:
  - Happy path: `cargo test` 通过
  - Happy path: `npx vitest run` 通过
- **Verification**: `cargo clippy` 无未使用警告，`npx tsc --noEmit` 通过

### U14. 修复前端代码质量问题

- **Goal**: 修复 O(n²)、未使用 state、内嵌组件、ref 重复、as any 等问题
- **Requirements**: 代码质量优化
- **Dependencies**: 无
- **Files**:
  - `src/modules/projects/ProjectDetail.tsx` (indexOf → map idx)
  - `src/modules/writing/EditorPane.tsx` (移除未使用的 `setContent` state)
  - `src/modules/review/ReviewModule.tsx` (`SaveStatus` 移到模块顶层)
  - `src/components/layout/SidebarChat.tsx` (删除重复 ref、复用 split 结果)
  - `src/modules/concierge/KnowledgeView.tsx` (key 改用稳定 id)
  - `src/vite-env.d.ts` (声明 `__TAURI_INTERNALS__` 类型)
  - `src/hooks/useChat.ts` (去掉 `as any`)
- **Approach**: 逐项修复，保持行为不变
- **Test scenarios**:
  - Happy path: `npx vitest run` 全部通过
  - Integration: ProjectDetail 渲染结果不变
- **Verification**: `npx tsc --noEmit` 通过，`npx vitest run` 通过

## Verification Contract

- `npx tsc --noEmit` — TypeScript 零错误
- `npx vitest run` — 所有前端测试通过
- `cd src-tauri && cargo test --lib` — 所有 Rust 测试通过
- `cd src-tauri && cargo clippy` — 零警告（已知 `too_many_arguments` 已有 allow）
- `cd src-tauri && cargo fmt --check` — 格式化检查通过
- `npm run build` — 构建成功
- 手动验证：EditorPane XSS 输入不执行、KanbanBoard 各列输入独立、ProjectDetail 展开不重载

## Definition of Done

- 所有 14 个 Implementation Unit 完成且通过 Verification Contract 全部门槛
- `cargo test` + `npx vitest run` 全绿
- `cargo clippy` + `npx tsc --noEmit` 零警告/错误
- 无新增的 `as any`、未使用 import、死代码
- 安全漏洞（XSS）已修复并验证

## Risks

- U8（AI 调用模板收敛）可能因 `Arc<dyn Fn>` 生命周期处理不当引入编译错误，需仔细处理 Send + Sync bound
- U10（CodeMirror Hook 抽取）可能因 EditorView 生命周期管理复杂导致内存泄漏，需确保 cleanup 正确
- U12（FileTree 右键菜单）改为 ConfirmDialog 可能影响交互体验，需保留原有功能完整性
- 命令补注册（U1）后前端可能有未发现的调用路径暴露新 Bug
