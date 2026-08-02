# 06 — 模块规格

> Personal OS v1.1.0 | 更新日期: 2026-08-02
>
> 本版对齐：**9 个导航模块 + 3 个全局组件**。Concierge 为规划能力（非独立 UI 模块，见 §4.10）。

## 1. 模块总览

| # | 模块 | 目录 | 入口 | 核心视图 |
|---|------|------|------|----------|
| 0 | 工作台 | `modules/dashboard/` | DashboardModule.tsx | 周历/番茄钟/倒计时/哨兵条/今日摘要/健康度/分区卡片 |
| 1 | 项目计划 | `modules/projects/` | ProjectsModule.tsx | 列表/详情/看板/甘特/Backlog/时间视图 |
| 2 | 记忆库 | `modules/memory/` | MemoryModule.tsx | 知识沉淀/决策/策略文档（三 Tab） |
| 3 | Skill | `modules/skills/` | SkillsModule.tsx | 泳道分类/SOP |
| 4 | 写作 | `modules/writing/` | WritingModule.tsx | 文件树/编辑器双栏 |
| 5 | 在线文档 | `modules/online-docs/` | OnlineDocsModule.tsx | 书签列表/分类/AI 标签/摘要 |
| 6 | 复盘 | `modules/review/` | ReviewModule.tsx | 日期列表/模板编辑器 |
| 7 | 知识库 | `modules/knowledge/` | KnowledgeModule.tsx | KB 树/笔记编辑器/搜索 |
| 8 | 设置 | `modules/settings/` | SettingsModule.tsx | 环境目录/Provider/Feishu/MCP/哨兵/Dream/单价 |

**全局组件**：Sidebar（+AI Chat 面板）、Topbar（全局搜索/创建项目）、GlobalSearch（Cmd+K）。

## 2. 导航配置（navConfig.ts）

```typescript
// Sidebar 导航顺序（ModuleId）：
// dashboard「0. 工作台」→ projects → memory → skills → writing
//   → online-docs → review → knowledge → settings
```

## 3. 全局组件

### 3.1 Sidebar + SidebarChat
- 左侧固定导航（9 项），底部为 **AI Chat 面板**（SidebarChat.tsx）
- Chat 面板：流式输出（listen `chat-stream`）、`/clear` 后监听 `chat-clear` 清空、
  斜杠命令 `/help` `/status` `/clear` `/decompose` `/analyze`
- 依赖：`chat_execute` / `list_chat_messages` / `clear_chat_messages`

### 3.2 Topbar
- 全局搜索入口（Cmd+K）、创建项目按钮（经 `triggerCreateProject` 信号跨模块触发）
- 哨兵状态条（listen `sentinel-findings` / `sentinel-report`，滚动/常驻模式）

### 3.3 GlobalSearch
- Cmd+K 弹出，调用 `global_search`（跨 projects/tasks/notes/skills）
- 结果分区展示，Enter 跳转对应模块

## 4. 模块规格

### 4.0 工作台 dashboard

**文件**：DashboardModule.tsx、Section.tsx、Card.tsx、HealthOverview.tsx、TodayDigest.tsx、
QuickActions.tsx、InspirationWidget.tsx、SentinelBar.tsx、
widgets/{WeekCalendar,Pomodoro,Countdown}.tsx、cards/{TodoCard,ProjectsCard}.tsx

**数据**：`get_dashboard_sections` / `get_dashboard_cards`（分区+卡片渲染）、
`get_dashboard_week_tasks`（周历）、`get_pomodoro_today` / `get_focus_seconds`（番茄钟）、
`get_countdowns`（倒计时）、`get_health_scores`（健康度）、`get_due_subs`（到期）、
`get_due_tasks` / `get_completion_trend` / `get_project_recent_subs`（今日摘要）、
`get_risk_findings` / `get_sentinel_report`（哨兵条）。

**关键交互**：
- 分区可折叠/重排（`reorder_dashboard_sections`）；卡片网格拖拽（gcol/grow）
- 番茄钟：完成 → `complete_pomodoro` 落库；倒计时 CRUD
- 项目工作区：固定分区（is_fixed）+ 项目节点卡片（source_project_id）
- 哨兵条：显示本地规则健康分 + AI 研判；`set_sentinel_enabled` 开关

### 4.1 项目计划 projects

**文件**：ProjectsModule.tsx、ProjectList.tsx、ProjectDetail.tsx、KanbanBoard.tsx、
GanttChart.tsx、BacklogView.tsx、TimeViews.tsx、constants.ts

**数据**：§05-3.1 全部 30 个 projects 命令。

**关键交互**：
- **列表**：进度/到期/owner 展示，创建项目（`create_project`），点击进详情
- **详情**：阶段（milestone/iteration）→ 主任务 → 子任务三层；子任务状态/优先级/标签/负责人；
  完成切换写 `task_activity_log`（审计）
- **看板**：`get_kanban_cards` / `move_kanban_card` 拖拽；卡片可关联子任务（source_task_id）
- **甘特**：`get_gantt_data` 三层时间轴，依赖线（task_relations）
- **Backlog**：批量创建/勾选（`bulk_toggle_task_subs`）
- **时间视图**：周/月维度到期分布
- **Concierge 入口**：项目列表顶部可将自然语言计划落为项目
  （`concierge_plan` → `create_project_from_plan`）

### 4.2 记忆库 memory

**文件**：MemoryModule.tsx、KnowledgeView.tsx、KnowledgeAssets.tsx

**数据**：§05-3.5 memory 15 命令。

**关键交互**：三 Tab（Learnings / Decisions / Strategy）CRUD；AI 沉淀来源
（写作室/复盘 → `trigger_dream` 整合为 learnings）；决策状态流转
（active → superseded → archived）；可被全局搜索命中。

### 4.3 Skill skills

**文件**：SkillsModule.tsx、SkillLane.tsx

**数据**：§05-3.2 skills 19 命令。

**关键交互**：
- 泳道（`skill_categories`）+ 泳道内 Skill；`_uncategorized` 内置泳道
- `scan_skills_directory` 扫描 skills_root；`translate_skill_excerpts` AI 翻译摘要
- **SOP**：Skill 下可展开 SOP 列表，`generate_sop_from_skill` AI 逆向生成操作化拆解

### 4.4 写作 writing

**文件**：WritingModule.tsx、FileTree.tsx、EditorPane.tsx

**数据**：fs 命令（`read_directory_tree` / `read_text_file` / `write_text_file` /
`create_directory` / `rename_file` / `delete_file`）。

**关键交互**：双栏文件树 + Markdown 编辑器；写作内容按 `writing_root` 落盘；
可触发 AI 沉淀至记忆库（配合 Dream）。

### 4.5 在线文档 online-docs

**文件**：OnlineDocsModule.tsx

**数据**：§05-3.3 bookmarks 13 命令。

**关键交互**：
- 分类分组列表；收藏/归档过滤视图
- `ai_tag_bookmark` / `ai_summarize_bookmark`：AI 打标签与摘要（写入增强字段）
- `open_external_url` 系统浏览器打开；笔记编辑（update_bookmark_notes）

### 4.6 复盘 review

**文件**：ReviewModule.tsx

**数据**：§05-3.6 reviews 3 命令。

**关键交互**：日期列表（reviews.date 主键）→ 模板编辑器（template_used）；
`generate_daily_review` AI 生成草稿；按 `review_root` 落盘 Markdown。

### 4.7 知识库 knowledge

**文件**：KnowledgeModule.tsx

**数据**：§05-3.10 knowledge/wiki 命令（wiki_get_index / wiki_ingest / wiki_lint、
KB 笔记 CRUD、search_knowledge）。

**关键交互**：
- KB 树（flowix-core Markdown 真源）；`wiki_ingest` 导入外部内容（流式进度）
- 笔记 CRUD 走 knowledge_core → MemoFile；`wiki_lint` 链接完整性检查
- FTS：`search_kb`（trigram 中文子串检索）

### 4.8 设置 settings

**文件**：SettingsModule.tsx

**数据**：§05-3.7 system 命令 + mcp + sentinel + dream 配置命令。

**关键交互**：
- 环境目录：workspace_root / skills_root / review_root / writing_root（set_setting）
- AI Provider：`list_ai_providers`（cc-switch 预设）→ `set_provider_config`（Key 本地存储）、`test_provider_connection`
- 飞书：`set_feishu_config` / `test_feishu_connection`
- MCP：`mcp_get_config` / `mcp_set_config` 管理 Server 清单
- 哨兵：`set_sentinel_enabled`；Dream：`set_dream_config`
- 模型单价：`set_model_pricing_config`；日志路径：`get_log_file_path`

### 4.9 Concierge（规划能力，非独立 UI 模块）

- `src/modules/concierge/` 为**空目录**（历史遗留，未实现 UI）
- 能力入口：项目列表顶部按钮 → `concierge_plan`（自然语言→结构化计划）→
  `create_project_from_plan`（递归创建 phase/main/sub）
- 类型定义在 `types/index.ts`，封装在 `services/tauri.ts`

## 5. 模块间协作

| 协作 | 链路 |
|------|------|
| 创建项目 | Topbar → appStore.triggerCreateProject → ProjectsModule 监听信号 |
| 仪表盘聚焦 | appStore.dashboardFocusTarget → 工作台定位卡片 |
| 全局搜索跳转 | GlobalSearch → setActiveModule → 目标模块 |
| AI 沉淀记忆 | SidebarChat → chat_execute → dream/手动 → learnings 表 |
| 哨兵反馈 | 写命令 → mark_sentinel_dirty → sentinel → Topbar 状态条 |
| 知识检索 | knowledge/search_kb 与全局 search 共享 FTS（kb_fts） |

## 6. 新增模块约束

- 模块目录必须位于 `src/modules/<name>/`，入口文件 `<Name>Module.tsx`
- 必须在 `navConfig.ts` 注册 ModuleId + 在 `MODULE_COMPONENTS` 注册 lazy 组件
- 模块级 CSS 独立文件；状态只放本地，跨模块共享才入 appStore
- 完成后同步更新本文档 §1 总览与 README 索引
