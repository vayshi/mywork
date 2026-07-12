---
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
execution: code
product_contract_source: ce-plan-bootstrap
title: "refactor: 移除 Concierge 板块，AI 下沉各模块，新建记忆库板块"
date: 2026-07-09
sequence: 002
plan_type: refactor
---

# 移除 Concierge 板块 → AI 下沉各模块 → 新建记忆库板块

## Goal Capsule

**目标**：消除板块 2「Concierge」的存在问题（与 SidebarChat 功能重叠、CLI 检测与 HTTP Provider 架构脱节、记忆库地基闲置），将 AI 能力下沉到各业务模块，同时通电 `learnings`/`decisions`/`strategy_docs` 三张记忆库表，新建「记忆库」板块填补编号 2。

**决策来源**：用户确认三个方向——①移除 Concierge 板块，AI 下沉各模块；②新建记忆库板块；③AI 日志复用记忆库，不单独建表。

**核心交付**：
- 删除 `src/modules/concierge/` 整个板块
- 新建 `src/modules/memory/` 记忆库板块（占用编号 2）
- 后端新增记忆库 CRUD 命令 + FTS5 纳入记忆库三类
- Projects 模块内嵌 AI 拆解能力（复用 `concierge_plan` 后端）
- SidebarChat 的 `/decompose`、`/analyze` 输出增加「收藏为 learning」动作

---

## Problem Frame

板块 2「Concierge」存在三个结构性问题：

1. **功能重叠**：Concierge 的对话规划 tab 与 SidebarChat 的 `/decompose` 后端共享 `build_plan_from_provider`，用户面临两个功能相同的入口
2. **架构脱节**：`ConciergeModule.tsx` 仍在调用 `detectCliTool` 检测本地 CLI 可用性，但项目已迁移到 HTTP API 直连架构（Anthropic/OpenAI/Gemini），CLI 检测逻辑已失效
3. **记忆库闲置**：`learnings`、`decisions`、`strategy_docs` 三张 P1-3 记忆库表已在 `db.rs` 中建表+建索引，但无 CRUD 命令、未纳入 FTS 索引、UI 未处理这三类

**用户期望**：AI 能力应融入各业务模块（Projects 内嵌拆解、Skills 翻译、Bookmarks AI 标签等），而非集中在一个独立板块；记忆库作为独立板块存在，承载 AI 思考过程的关键输出沉淀。

---

## Scope Boundaries

### In Scope
- 删除 Concierge 板块（前端 + 清理后端无用代码）
- 新建记忆库板块（后端 CRUD + 前端 UI + FTS5 通电）
- Projects 模块内嵌 AI 拆解入口
- SidebarChat AI 输出「收藏为 learning」动作
- 修复 KnowledgeView 的 bookmark 类型遗漏 + learning/decision/strategy 类型支持
- 导航编号调整

### Out of Scope
- 不新建 `ai_logs` 全量日志表（复用记忆库，由用户手动收藏）
- 不迁移 SidebarChat 的 `/decompose`、`/analyze` 斜杠命令（保留 power-user 快捷入口）
- 不改动 Skills/OnlineDocs/Sentinel 等已落地的 AI 能力（这些已是「下沉到各模块」的正确形态）
- 不做增量 FTS 索引（维持启动全量 rebuild + 手动重建按钮的现有模式）
- 不改动后端 `concierge_plan` 命令本身（Projects 前端复用，后端逻辑稳定）

### Deferred to Follow-Up Work
- 增量 FTS 索引（写即索引，见 p1-minimal-loop-prd.md REQ-10）
- 记忆库的标签筛选与全文搜索（记忆库板块内独立实现，非本计划范围）
- AI 输出自动沉淀为 learning（当前先做手动收藏，自动沉淀需 prompt 工程设计）

---

## Requirements

**REQ-01｜记忆库 CRUD 后端命令**
- 新增 `src-tauri/src/commands/memory.rs`，对 `learnings`、`decisions`、`strategy_docs` 三张表提供完整 CRUD
- 统一接口：`list_<type>`、`get_<type>`、`create_<type>`、`update_<type>`、`delete_<type>`（共 15 个命令）
- 注册到 `lib.rs` 的 `generate_handler!`

**REQ-02｜FTS5 纳入记忆库三类**
- 修改 `knowledge.rs::rebuild_kb_index_impl`，INSERT `learnings`、`decisions`、`strategy_docs` 数据到 `kb_fts`
- 更新 `KbHit` 结构体注释，声明完整的 source_type 枚举
- 更新 `KbSourceType` 前端类型，纳入 `'learning' | 'decision' | 'strategy' | 'bookmark'`

**REQ-03｜记忆库前端板块**
- 新建 `src/modules/memory/MemoryModule.tsx`，三 tab 布局（Learnings / Decisions / Strategy Docs）
- 每 tab 支持：列表 + 详情编辑 + 新增/删除
- `navConfig.ts` 编号 2 改为 `memory` 板块

**REQ-04｜Projects AI 拆解内嵌**
- `ProjectsModule.tsx` 新建项目表单内嵌「AI 拆解」按钮
- 复用 `conciergePlan(input)` 后端命令
- 生成的计划直接走 `createProjectFromPlan` 落库，无需 Concierge 板块中转

**REQ-05｜SidebarChat 收藏为 learning**
- `/decompose`、`/analyze` 的 AI 输出消息增加「收藏为 learning」按钮
- 点击后弹出表单（title + content 预填），调用 `createLearning` 命令

**REQ-06｜KnowledgeView 修复与迁移**
- `KnowledgeView.tsx` 补齐 `bookmark`、`learning`、`decision`、`strategy` 类型的中文标签和跳转
- bookmark 跳转到 `online-docs`；learning/decision/strategy 跳转到 `memory`

**REQ-07｜删除 Concierge 板块**
- 删除 `src/modules/concierge/` 整个目录
- 更新 `App.tsx` 的 `MODULE_COMPONENTS` 和 `ALL_MODULE_IDS`
- 更新 `types/index.ts` 的 `ModuleId` 类型：移除 `'concierge'`，新增 `'memory'`
- 清理 `services/tauri.ts` 中已无调用者的 Concierge 专用函数（`conciergePlan`、`createProjectFromPlan` 保留——Projects 复用；`detectCliTool` 移除——已脱节）

---

## Key Technical Decisions

**KTD-01：记忆库板块占用编号 2，替代 Concierge**
- 理由：用户期望 AI 能力下沉到各模块，而非集中在一个板块；记忆库作为独立板块承载 AI 思考沉淀，是「AI 作为本地记忆库」这一愿景的正确落点
- 替代方案：并入 Dashboard 卡片——检索不便，且记忆库需要 CRUD 操作而非仅展示

**KTD-2：复用 `concierge_plan` 后端命令，不迁移**
- 理由：`concierge_plan` 后端逻辑稳定（调 `build_plan_from_provider`），只是前端入口从 Concierge 板块迁移到 Projects 板块。后端命令名保留 `concierge_plan` 避免破坏性重命名
- 替代方案：重命名为 `plan_project_from_ai`——语义更清晰但增加无谓改动面

**KTD-3：AI 日志复用记忆库，不新建 ai_logs 表**
- 理由：全量 AI 调用日志会快速膨胀（每次对话、拆解、分析都写一条），且大部分输出无回溯价值；改为「用户手动收藏关键输出为 learning」，只保留有价值的思考结果
- 替代方案：新建 ai_logs 表全量记录——数据量大、需定期清理、实际回溯率低

**KTD-4：FTS5 修复采用最小改动，不重构索引架构**
- 理由：当前 FTS5 架构（启动全量 rebuild + 手动重建按钮）已可用，只需在 `rebuild_kb_index_impl` 中补齐三类 INSERT，不改索引触发机制
- 替代方案：增量写即索引——改动面大，列为 Deferred

**KTD-5：KnowledgeView 迁移到记忆库板块**
- 理由：知识库检索（FTS5）是跨模块能力，但放在记忆库板块更合理——记忆库本身是 FTS5 的重要数据源，且用户在记忆库板块可以「检索 → 跳转到来源」形成闭环
- 替代方案：并入全局搜索（Cmd+K 的 GlobalSearch）——GlobalSearch 当前是模块导航，改为全文搜索会混淆两种检索心智模型

---

## Implementation Units

### U1. 记忆库 CRUD 后端命令

**Goal**：为 `learnings`、`decisions`、`strategy_docs` 三张表提供完整 CRUD 后端命令

**Requirements**：REQ-01

**Dependencies**：无（表已建好，仅需新增命令）

**Files**：
- Create: `src-tauri/src/commands/memory.rs`
- Modify: `src-tauri/src/commands/mod.rs`（新增 `pub mod memory;`）
- Modify: `src-tauri/src/lib.rs`（`generate_handler!` 注册 15 个命令）
- Modify: `src/services/tauri.ts`（新增 15 个 IPC 封装函数）

**Approach**：
- 三张表的字段结构已在 `db.rs` 中定义（`learnings`: title/content/source_file/tags/created_at/updated_at；`decisions`: title/rationale/alternatives/source_file/status/created_at/updated_at；`strategy_docs`: title/content/category/source_file/created_at/updated_at）
- 命令签名遵循现有模式（如 `projects.rs`）：`create_learning(title: String, content: String, source_file: Option<String>, tags: Option<String>) -> Result<Learning, String>`
- `tags` 字段存储为 JSON 字符串（与现有 `bookmarks.tags` 一致）
- `alternatives` 字段存储为 JSON 数组字符串
- 所有命令使用 `state.conn` 获取数据库连接，遵循 `projects.rs` 的 `State` 模式
- 时间戳使用 `datetime('now')`（与现有模式一致）

**Patterns to follow**：`src-tauri/src/commands/projects.rs`（State 获取、SQL 执行、错误处理模式）

**Test scenarios**：
- `create_learning` 插入后 `list_learnings` 返回包含新条目
- `update_learning` 修改后 `get_learning` 返回更新后的内容
- `delete_learning` 删除后 `list_learnings` 不再包含该条目
- `create_decision` 的 `alternatives` JSON 字段正确序列化/反序列化
- `create_strategy_doc` 的 `category` 字段正确存储
- 空表 `list_learnings` 返回空数组而非报错

**Verification**：`cargo test --lib` 通过；`cargo clippy --lib` 零警告

---

### U2. FTS5 纳入记忆库三类 + 类型修复

**Goal**：修复 `rebuild_kb_index_impl` 未索引记忆库三类的问题，补齐 `KbHit` 类型声明

**Requirements**：REQ-02

**Dependencies**：U1（需要记忆库表有数据才能验证索引）

**Files**：
- Modify: `src-tauri/src/commands/knowledge.rs`（`rebuild_kb_index_impl` 补齐三类 INSERT；`KbHit` 注释更新；LIKE 回退补齐三类扫描）
- Modify: `src-tauri/src/db.rs`（`kb_fts` 建表注释更新 source_type 枚举）
- Modify: `src/types/index.ts`（`KbSourceType` 纳入新类型）

**Approach**：
- 在 `rebuild_kb_index_impl` 中，参照 `bookmarks` 的 INSERT 模式，新增三段 INSERT：
  - `learnings` → source_type=`'learning'`，索引 title + content
  - `decisions` → source_type=`'decision'`，索引 title + rationale
  - `strategy_docs` → source_type=`'strategy'`，索引 title + content
- `KbHit` 结构体注释更新为完整枚举
- LIKE 回退（短查询）补齐三类扫描
- 前端 `KbSourceType` 扩展为 `'project' | 'task' | 'note' | 'skill' | 'bookmark' | 'learning' | 'decision' | 'strategy'`

**Patterns to follow**：`knowledge.rs` 现有 `bookmarks` INSERT 模式（行 70-82）

**Test scenarios**：
- `rebuild_kb_index` 后，`search_kb("learning标题关键词")` 返回 source_type=`'learning'` 的命中
- `search_kb("decision标题关键词")` 返回 source_type=`'decision'` 的命中
- `search_kb("strategy标题关键词")` 返回 source_type=`'strategy'` 的命中
- 短查询（<3 字符）LIKE 回退能扫描到记忆库三类
- 空表时 `rebuild_kb_index` 不报错

**Verification**：`cargo test --lib` 通过；手动验证 `search_kb` 返回记忆库命中

---

### U3. 记忆库前端板块

**Goal**：新建记忆库板块 UI，三 tab 布局支持 CRUD

**Requirements**：REQ-03

**Dependencies**：U1（后端 CRUD 命令）、U2（FTS5 索引）

**Files**：
- Create: `src/modules/memory/MemoryModule.tsx`
- Create: `src/modules/memory/memory.css`
- Modify: `src/types/index.ts`（新增 `Learning`、`Decision`、`StrategyDoc` 接口）
- Modify: `src/components/layout/navConfig.ts`（编号 2 改为 `memory`）
- Modify: `src/components/layout/Sidebar.tsx`（iconMap 新增 `memory`）
- Create: `src/components/icons/IconMemory.tsx`

**Approach**：
- 三 tab 布局：`learnings` / `decisions` / `strategy_docs`
- 每 tab：左侧列表（可搜索）+ 右侧详情编辑面板
- 新增按钮：弹出表单（title + content/rationale + 可选 tags/category）
- 编辑：详情面板支持 inline 编辑 + 自动保存（复用 `useCodeMirror` hook）
- 删除：使用 `useConfirm` hook 确认
- `Learning`/`Decision`/`StrategyDoc` 类型定义在 `types/index.ts`

**Patterns to follow**：`src/modules/review/ReviewModule.tsx`（左侧树 + 右侧编辑器布局）、`src/modules/skills/SkillsModule.tsx`（列表 + 详情模式）

**Test scenarios**：
- 新增 learning → 列表出现 → 刷新后仍在
- 编辑 learning content → 自动保存 → 刷新后内容保留
- 删除 learning → 确认弹窗 → 列表移除
- 三 tab 切换时各自状态独立
- 空列表显示友好占位文案

**Verification**：`npx tsc --noEmit` 通过；`npx vitest run` 通过；手动验证 CRUD 流程

---

### U4. KnowledgeView 修复与迁移到记忆库板块

**Goal**：修复 KnowledgeView 的类型遗漏，并迁移到记忆库板块

**Requirements**：REQ-06

**Dependencies**：U2（FTS5 类型扩展）、U3（记忆库板块存在）

**Files**：
- Move: `src/modules/concierge/KnowledgeView.tsx` → `src/modules/memory/KnowledgeView.tsx`
- Modify: `src/modules/memory/MemoryModule.tsx`（新增「知识库」tab）
- Modify: `src/modules/memory/memory.css`（KnowledgeView 样式）

**Approach**：
- MemoryModule 改为四 tab：`learnings` / `decisions` / `strategy_docs` / `knowledge`（知识库检索）
- KnowledgeView 补齐 `TYPE_LABEL`：`bookmark`→「书签」、`learning`→「学习」、`decision`→「决策」、`strategy`→「策略」
- KnowledgeView 补齐 `navigate` 跳转：`bookmark`→`'online-docs'`；`learning`/`decision`/`strategy`→`'memory'`

**Patterns to follow**：`KnowledgeView.tsx` 现有 `navigate` 函数模式

**Test scenarios**：
- 搜索返回 `bookmark` 类型 → 标签显示「书签」→ 点击跳转到 online-docs
- 搜索返回 `learning` 类型 → 标签显示「学习」→ 点击跳转到 memory
- 搜索返回 `decision` 类型 → 标签显示「决策」→ 点击跳转到 memory
- 搜索返回 `strategy` 类型 → 标签显示「策略」→ 点击跳转到 memory
- 重建索引按钮在记忆库板块内可用

**Verification**：`npx tsc --noEmit` 通过；手动验证搜索与跳转

---

### U5. Projects AI 拆解内嵌

**Goal**：在 Projects 模块新建项目表单内嵌 AI 拆解能力

**Requirements**：REQ-04

**Dependencies**：无（复用现有 `conciergePlan` 后端命令）

**Files**：
- Modify: `src/modules/projects/ProjectsModule.tsx`（新建项目表单新增 AI 拆解入口）
- Modify: `src/modules/projects/ProjectList.tsx`（表单内新增「🧠 AI 拆解」按钮）
- Modify: `src/modules/projects/projects.css`（AI 拆解按钮样式）

**Approach**：
- `ProjectList.tsx` 的新建项目表单底部新增「🧠 AI 拆解」按钮
- 点击后：将表单中的 title/description 作为 prompt，调用 `conciergePlan(input)`
- 返回计划后：直接调 `createProjectFromPlan(plan)` 落库，并跳转到项目详情
- loading 状态禁用按钮并显示「AI 拆解中…」
- 错误时显示 `useNotify` 提示

**Patterns to follow**：`ConciergeModule.tsx` 的 `send` 和 `adopt` 函数模式（行 46-70）

**Test scenarios**：
- 输入目标 → 点击 AI 拆解 → loading 状态 → 成功后跳转到新项目详情
- AI 拆解失败（Provider 不可用）→ 显示错误提示，表单不丢失
- 空输入点击 → 按钮禁用或无响应

**Verification**：`npx tsc --noEmit` 通过；手动验证 AI 拆解 → 落库 → 跳转流程

---

### U6. SidebarChat 收藏为 learning

**Goal**：SidebarChat 的 AI 输出消息增加「收藏为 learning」动作

**Requirements**：REQ-05

**Dependencies**：U1（`createLearning` 命令存在）

**Files**：
- Modify: `src/components/layout/SidebarChat.tsx`（AI 消息增加收藏按钮）
- Modify: `src/components/layout/sidebar-chat.css`（收藏按钮样式）

**Approach**：
- 仅 `role === 'assistant'` 且 `content` 非空的消息显示「收藏」按钮
- 点击后：弹出 inline 表单（title 输入框 + content 预填，可编辑）
- 确认后调用 `createLearning(title, content, source_file='chat')`
- 成功提示「已收藏到记忆库」

**Patterns to follow**：`useConfirm` 的 inline 表单模式

**Test scenarios**：
- AI 消息显示收藏按钮，用户消息不显示
- 点击收藏 → 表单弹出 → 确认 → 成功提示
- 空标题确认 → 禁用或提示

**Verification**：`npx tsc --noEmit` 通过；手动验证收藏流程

---

### U7. 删除 Concierge 板块 + 类型清理

**Goal**：删除 Concierge 板块，清理相关代码和类型

**Requirements**：REQ-07

**Dependencies**：U4（KnowledgeView 已迁移）、U5（Projects AI 拆解已下沉）

**Files**：
- Delete: `src/modules/concierge/` 整个目录（`ConciergeModule.tsx`、`PlanCard.tsx`、`KnowledgeView.tsx` 已迁移、`concierge.css`）
- Modify: `src/App.tsx`（`MODULE_COMPONENTS` 移除 `concierge`，新增 `memory`；`ALL_MODULE_IDS` 更新）
- Modify: `src/types/index.ts`（`ModuleId` 移除 `'concierge'`，新增 `'memory'`）
- Modify: `src/services/tauri.ts`（移除 `detectCliTool` 调用——已无前端调用者；保留 `conciergePlan`、`createProjectFromPlan`——Projects 复用）
- Modify: `src/components/layout/Sidebar.tsx`（`iconMap` 移除 `concierge`）

**Approach**：
- 确认 `ConciergeModule.tsx` 的所有引用已迁移（KnowledgeView→U4，AI 拆解→U5）
- 删除 `src/modules/concierge/` 目录
- 更新 `ModuleId` 类型：`'concierge'` → `'memory'`
- `App.tsx` 的 `MODULE_COMPONENTS` 和 `ALL_MODULE_IDS` 同步更新
- 检查 `services/tauri.ts` 中 `detectCliTool` 是否有其他调用者——如无则移除

**Test scenarios**：
- `npx tsc --noEmit` 无 `concierge` 相关导入错误
- 应用启动无报错
- 侧边栏不显示 Concierge，显示记忆库
- 板块切换 Keep-Alive 正常（App.tsx 的 mountedRef 逻辑不受影响）

**Verification**：`npx tsc --noEmit` 通过；`npx vitest run` 通过；应用启动正常

---

## Verification Contract

**编译验证**：
- `npx tsc --noEmit` 退出码 0
- `cargo clippy --lib` 零警告
- `cargo test --lib` 全部通过

**运行时验证**：
- 应用启动无报错
- 侧边栏编号 2 显示「记忆库」
- 记忆库三 tab CRUD 流程正常
- 知识库检索返回记忆库三类命中
- Projects 新建项目表单「AI 拆解」按钮可用
- SidebarChat AI 消息「收藏」按钮可用
- 板块切换 Keep-Alive 正常（无回归）

**回归验证**：
- `npx vitest run` 66+ 测试全部通过
- 原有功能无回归（SidebarChat 斜杠命令、Skills 翻译、Bookmarks AI 标签、Sentinel 扫描）

---

## Definition of Done

- [ ] U1-U7 全部实现完成
- [ ] 编译验证全部通过（tsc + clippy + cargo test）
- [ ] 运行时验证全部通过
- [ ] 回归验证全部通过
- [ ] `npx tauri build --no-bundle` 生成可执行文件
- [ ] 应用启动冒烟测试通过

---

## Risks & Dependencies

**RISK-1：删除 Concierge 导致 `concierge_plan` 后端命令孤立**
- 风险：命令名仍为 `concierge_plan` 但前端入口已迁移到 Projects，命名语义不一致
- 缓解：KTD-2 决策保留命令名不改，避免破坏性重命名；后续可在独立 PR 中重命名

**RISK-2：记忆库板块 CRUD 与 CodeMirror 集成复杂度**
- 风险：详情编辑面板复用 `useCodeMirror` hook，但记忆库的 content 字段是纯文本而非文件路径，hook 需要适配
- 缓解：U3 中 `useCodeMirror` 的 `filePath` 参数改为支持「虚拟路径」（内存内容），或直接使用受控 textarea

**RISK-3：FTS5 索引体积增长**
- 风险：纳入记忆库三类后，FTS5 索引体积增加
- 缓解：记忆库数据量通常较小（用户手动收藏），影响可忽略

**DEPENDENCY-1：U4 依赖 U2（FTS5 类型扩展）和 U3（记忆库板块存在）**
**DEPENDENCY-2：U7 依赖 U4（KnowledgeView 迁移）和 U5（AI 拆解下沉）**

---

## Open Questions

**OQ-1：记忆库板块的 content 编辑用 CodeMirror 还是 textarea？**
- 倾向：CodeMirror（保持与写作/复盘一致体验），但需适配 `useCodeMirror` hook 支持非文件路径内容
- 决策时机：U3 实现时确认

**OQ-2：`detectCliTool` 后端命令是否删除？**
- 倾向：保留后端命令（未来可能用于检测其他工具），仅移除前端调用
- 决策时机：U7 实现时确认
