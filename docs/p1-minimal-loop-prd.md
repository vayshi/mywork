# P1 增量 PRD · AI 原生改造最小闭环

> 切片范围：P1-1 Concierge（方案 A · 对话式规划/代办生成）＋ P1-4 FTS5 知识库
> 性质：增量 PRD（仅描述本切片相对既有系统的变更部分；P0 哨兵后端化已落地，不重复）
> 硬约束继承：local-first、单用户；禁止 CSS 框架/UI 组件库/路由库/ORM；**前端绝不持有 API Key**；所有 LLM/CLI 调用经 Rust 端 `src-tauri/src/adapter/mod.rs` 本地 CLI 适配器；前端只经 `src/services/tauri.ts` 封装调用 IPC，绝不直接 `invoke()`。

---

## 1. 产品目标

本切片交付一个**零云端、零 Key、可降级**的「自然语言办事」最小闭环：用户在 Concierge 对话面用一句自然语言描述目标，后端复用既有本地 CLI 适配器（`first_available_provider` + `extract_json`，即 `run_decompose` 的 JSON 生成能力）产出结构化计划（阶段/主任务/子任务），确认后一键落库为真实项目/任务；同时提供基于 SQLite **FTS5** 的本地全文知识库检索，索引项目、子任务、笔记/备忘录与技能，让用户「写完即能搜、搜到即能跳」。本切片把 P0 哨兵「主动盯盘」补上「自然语言入口 + 知识复利」两半，全链路不引入任何新依赖、不触红线。

---

## 2. 用户故事

- **US-1（生成计划）**：作为用户，我在 Concierge 输入「筹备一次线下技术分享」，系统经本地 CLI 返回一份结构化计划（阶段 → 主任务 → 子任务），我无需手工拆分。
- **US-2（落库为项目/任务）**：作为用户，我在计划卡片点「创建为项目」，系统把整份计划写入 projects / task_phases / task_mains / task_subs，并能跳转到新建项目。
- **US-3（部分采纳）**：作为用户，我可对计划里的某些阶段/任务取消勾选，只把勾选部分落库，避免无用任务污染项目。
- **US-4（降级不崩）**：作为用户，当本机未安装任何本地 CLI（claude/codex/opencode/gemini）时，Concierge 明确提示「未检测到本地 AI CLI，请安装后重试」，而非白屏或崩溃。
- **US-5（知识检索）**：作为用户，我在知识库搜索框输入「复盘模板」，FTS5 返回按相关度排序的项目/笔记/技能命中，点结果直达来源。
- **US-6（索引刷新）**：作为用户，新增笔记或项目后，若搜索未命中，我可手动「重建索引」使其生效（增量索引为后续增强）。

---

## 3. 需求池（优先级 P0 / P1 / P2）

> 约定：新增 Rust 命令均放对应 `commands/*.rs`，以 `pub fn cmd_impl(...)` 薄封装、由 `#[tauri::command]` 调用（与现有风格一致）；前端经 `src/services/tauri.ts` 新增封装函数调用，绝不裸 `invoke`。主键用 `commands::new_id()`，时间用 `commands::now_str()`，复用 `adapter::first_available_provider()` 与 `chat::extract_json`（提取为共享 helper，避免与 `/decompose` 逻辑重复）。

### P0（本切片必须交付）

**REQ-01｜Concierge 计划生成 IPC（方案 A 核心）｜P0**
- 说明：新增命令 `concierge_plan(nl: String) -> Result<ConciergePlan, String>`。复用 `adapter` 的 `first_available_provider()` 选 CLI，组装与 `run_decompose` 同构的 JSON 计划 prompt，调 `provider.execute` 收集输出后 `extract_json` 解析为 `ConciergePlan` 结构体。**不写库**——仅返回结构化计划供前端渲染与确认。
- 关键差异（相对 `/decompose`）：`chat_execute` 返回 `()`，无法回传计划；故 Concierge 必须独立命令、以返回值携带计划。`run_decompose` 的 JSON 生成逻辑应抽为共享 `fn build_plan_from_provider(desc) -> Result<Value, String>`，`/decompose` 与 `concierge_plan` 共用，避免漂移。
- 验收标准：
  1. 给定自然语言，本地 CLI 可用时返回 `ConciergePlan`（含 ≥1 phase、≥1 task、≥1 sub）。
  2. 本地 CLI 全不可用时返回 `Err("未检测到可用的本地 AI CLI（claude/codex/opencode/gemini）")`，**不 panic、不崩**；前端据此显示降级提示（US-4）。
  3. 返回结构可被 `serde_json` 反序列化、字段与 `ConciergePlan` 类型一致。
  4. 命令全程不触 `projects/task_*` 写表。

**REQ-02｜ConciergePlan 数据结构｜P0**
- 说明：定义返回/入参类型（Rust `Serialize/Deserialize` + 前端 `src/types/index.ts` 镜像）：
  `{ title: string; description: string; phases: Array<{ title: string; tasks: Array<{ title: string; subs: Array<{ title: string; assignee?: string; due?: string }> }> }> }`。
- 验收：类型在 Rust 与 TS 双向对齐；`extract_json` 容错（支持 ```json 围栏与裸 `{...}`）。

**REQ-03｜计划落库命令（显式采纳，非自动）｜P0**
- 说明：新增命令 `create_project_from_plan(plan: ConciergePlan, selected?: PlanSelection) -> Result<Project, String>`。
  - 默认：整份计划落库（projects + task_phases + task_mains + task_subs），与既有 `run_decompose` 落库字段一致（`owner` 默认 `''`、`due_date` 取 sub.`due`、`assignee` 取 sub.`assignee`、`sort_order` 顺序）。
  - `selected`（P1 实现，见 REQ-09）可选：仅落库勾选的阶段/任务。
  - 写入走与现有命令相同的 `rusqlite` SQL；项目/阶段/主/子均用 `new_id()` 生成 UUID 主键，保持外键级联（已建表约束）。
- 验收：
  1. 传入示例计划，库内新增 1 project + N phase + M main + K sub，外键完整。
  2. 返回新建 `Project` 供前端跳转。
  3. 落库失败（如 SQL 约束）返回 `Err` 而非静默。

**REQ-04｜Concierge 对话 UI 表面｜P0**
- 说明：新建 Concierge 模块（建议 `src/modules/concierge/ConciergeModule.tsx`），含：① 自然语言输入框 + 发送；② 消息流（用户消息 / 助手消息 / 计划卡片）；③ 计划卡片（见 §4）含「创建为项目」按钮，点击调 `create_project_from_plan` 并提示成功/跳项目。
- 约束：所有 IPC 调用经 `src/services/tauri.ts` 新增封装（`conciergePlan`、`createProjectFromPlan`），**绝不**在组件内 `invoke()`；未检测到 CLI 时按 REQ-01 的 `Err` 渲染降级提示（US-4）。
- 验收：
  1. 输入目标 → 渲染计划卡片；点「创建为项目」→ 跳转到新项目且数据完整。
  2. CLI 不可用时显示明确降级文案，UI 不崩。
  3. 不引入任何 UI 组件库/CSS 框架（沿用现有 `dashboard.css` 风格或行内样式）。

**REQ-05｜FTS5 虚拟表建表｜P0**
- 说明：在 `db.rs::init_database` 的 `execute_batch` 中新增（容错 `CREATE VIRTUAL TABLE IF NOT EXISTS`）：
  ```sql
  CREATE VIRTUAL TABLE IF NOT EXISTS kb_fts USING fts5(
    source_type,          -- 'project' | 'task' | 'note' | 'skill'
    source_id,            -- 对应表主键
    title,                -- 标题/名称
    body,                 -- 可检索正文（description / 子任务标题 / 卡片 content / excerpt）
    project_id,           -- 便于按项目过滤（可空）
    tokenize='unicode61'
  );
  ```
- 索引来源（本切片 DB 内已有表，见 §5 待确认 #3）：`projects(title,description)`、`task_subs(title)`、`dashboard_cards`（`card_type IN ('notes','memo')` 时取 `content`）、`skills(title,excerpt)`。
- 验收：全新/旧库启动后 `kb_fts` 表存在；`SELECT` 可得表结构。

**REQ-06｜知识库索引重建命令｜P0**
- 说明：新增命令 `rebuild_kb_index() -> Result<usize, String>`：清空 `kb_fts`（`DELETE FROM kb_fts` 或 `INSERT INTO kb_fts(kb_fts) VALUES('delete-all')`）后，遍历 REQ-05 的来源表，逐行 `INSERT` 进 `kb_fts`。返回写入条数。幂等。
- 验收：
  1. 空库调用返回 0；含 3 项目 + 5 笔记时返回 ≥8 且 `kb_fts` 行数一致。
  2. 重复调用结果稳定（先清后写）。

**REQ-07｜FTS5 检索 IPC｜P0**
- 说明：新增命令 `search_kb(query: String, limit?: i64) -> Result<KbHit[], String>`，用 `kb_fts MATCH ? ORDER BY rank` 检索，`snippet(kb_fts, ...)` 生成高亮摘要；返回 `KbHit { source_type, source_id, title, snippet, project_id }`。
- 验收：
  1. 重建索引后，搜「复盘」能命中标题/正文含该词的来源。
  2. `rank` 排序合理（命中标题优先于仅正文）。
  3. 注入型 query（含引号/特殊符）不报错（参数化 + `MATCH` 转义）。

**REQ-08｜知识库搜索 UI 入口与结果呈现｜P0**
- 说明：在 Concierge 模块或独立「知识」入口（见 §5 #1）提供搜索框 + 结果列表（每条显示来源类型徽标、标题、摘要、点击跳转来源表对应视图）。
- 验收：
  1. 输入关键词 → 列表渲染命中；点击 → 跳转/聚焦来源（项目跳 Projects、笔记跳 Dashboard 卡片、技能跳 Skills）。
  2. 空结果有友好文案；不崩。

### P1（增强，本切片内可排期）

**REQ-09｜计划部分采纳（勾选落库）｜P1**
- 说明：`create_project_from_plan` 支持 `PlanSelection`（勾选的 phase/task 索引集合），仅落库选中项，其余丢弃。UI 计划卡片每项前置 checkbox。
- 验收：仅勾选 1/3 阶段时，库内只建该阶段及其任务。

**REQ-10｜FTS 增量更新（写即索引）｜P1**
- 说明：在 `create/update_project`、`create/update_task_sub`、`create/update_dashboard_card`(notes/memo)、`create/update_skill` 成功后，增量 `INSERT/UPDATE` 对应 `kb_fts` 行（或标记脏、惰性重建）。降低对 `rebuild_kb_index` 的依赖（US-6）。
- 验收：新增一条笔记后，无需手动重建即可搜到。

**REQ-11｜Concierge 入口与既有 chat 的关系收敛｜P1**
- 说明：明确 Concierge 与 `SidebarChat`（`/decompose` 等斜杠命令）的分工（见 §5 #5），必要时在 UI 上引导用户「规划用 Concierge、闲聊用聊天」。

### P2（后续，不在本切片）

**REQ-12｜FTS 范围扩展至 writing / online-docs（文件系统内容）｜P2**
- 说明：`writing`/`online-docs` 为**文件系统**存储（非 DB 表），需读文件内容入 `kb_fts`；涉及文件遍历与增量同步，留待本切片之外。

**REQ-13｜计划采纳前编辑｜P2**：计划卡片内可改标题/截止日期后再落库。

**REQ-14｜检索体验增强｜P2**：相关度调参、中文分词优化、结果分组（按来源类型）。

---

## 4. UI 设计稿（文字/ASCII）

### 4.1 Concierge 对话入口与消息流
```
┌─────────────────────────────────────────────┐
│ 🧭 Concierge            [未检测到本地 CLI? ⚠] │  ← 顶部状态（绿=可用 / 灰=降级）
├─────────────────────────────────────────────┤
│  You: 筹备一次线下技术分享，两周后办            │
│                                               │
│  🤖 已生成计划（3 阶段 / 8 任务）：            │
│  ┌──────────── 计划卡片 ────────────┐        │
│  │ 标题：线下技术分享筹备              │        │
│  │ 描述：……                          │        │
│  │ ▸ 阶段1 立项 (2 任务)              │        │
│  │    • 确定主题与嘉宾                │        │
│  │    • 预订场地                      │        │
│  │ ▸ 阶段2 内容 (4 任务)              │        │
│  │ ▸ 阶段3 宣发 (2 任务)              │        │
│  │ [✓ 创建为项目]  [部分采纳 ▾]       │        │  ← REQ-03 / REQ-09
│  └──────────────────────────────────┘        │
│  （CLI 不可用示例）                            │
│  🤖 ⚠ 未检测到本地 AI CLI，请安装             │        │  ← REQ-01 降级（US-4）
│     claude/codex/opencode/gemini 后重试        │
├─────────────────────────────────────────────┤
│  [ 输入目标，回车生成计划……        ] [发送]  │
└─────────────────────────────────────────────┘
```

### 4.2 知识库搜索入口与结果
```
┌─────────────────────────────────────────────┐
│ 🔎 知识库    [ 搜「复盘模板」        ] [搜索] │
├─────────────────────────────────────────────┤
│ 📁 项目  季度复盘机制      …描述含「复盘模板」… │
│ 📝 笔记  Weekly Review     …content 命中……    │
│ 🛠 技能  pm-sop            …excerpt 命中……     │
│            （点击任一条 → 跳转来源视图）        │
└─────────────────────────────────────────────┘
```
- 来源徽标颜色区分；`snippet` 中以标记包裹命中词（行内高亮，不引组件库）。
- 空结果：「未找到相关内容，可尝试更换关键词或 [重建索引]」。

---

## 5. 本切片专属待确认问题（仅限本切片，含推荐默认值）

1. **Concierge 入口放哪？** 推荐：新建独立 `ConciergeModule`，从左侧边栏（与 Dashboard/Projects/Skills 同级）进入；保留现有 `SidebarChat` 作自由闲聊。理由：`chat_execute` 仅流式返回、无法回传计划结构，且 Concierge 需要「计划卡片 + 采纳按钮」专用 UI，与纯聊天流不同。备选：嵌入 Dashboard 顶部。
2. **计划落库是整项目还是单任务？** 推荐：默认「整项目」（与既有 `run_decompose` 行为一致、最小实现），P1 再补「部分采纳 / 仅建任务」勾选（REQ-09）。备选：强制只建当前项目的任务。
3. **FTS 索引范围（本切片）？** 推荐：仅 DB 内已有内容——`projects`、`task_subs`、`dashboard_cards`(notes/memo)、`skills`。**不含** `writing`/`online-docs`，因其为文件系统存储、无 DB 表，纳入即超出最小闭环（见 REQ-12）。备选：本切片也扫文件系统（成本明显更高）。
4. **FTS 更新时机？** 推荐：本切片用「启动自动 `rebuild_kb_index` + 手动重建按钮」（REQ-06/07/08 即可交付可用搜索）；增量写即索引（REQ-10）列为 P1，避免本切片改动过多写命令路径。备选：本切片即做全量增量（改动面大）。
5. **Concierge 与 `/decompose` 是否二选一？** 推荐：两者并存——`/decompose`（自动落库）作 power-user 斜杠快捷；Concierge 作「先预览、确认后再写」的规范表面。后续可在 REQ-11 收敛引导。备选：废弃 `/decompose`、统一到 Concierge。

---

## 6. 技术约束提醒（一句话）

前端不持有任何 API Key、所有 LLM/CLI 调用经 Rust `adapter` 本地适配器收口、前端只通过 `src/services/tauri.ts` 封装调用 IPC（绝不裸 `invoke()`），新增写操作沿用既有 `rusqlite` 与 `new_id()/now_str()` 约定、并遵循 P0 已落地的权限矩阵与 `actor` 审计列。
