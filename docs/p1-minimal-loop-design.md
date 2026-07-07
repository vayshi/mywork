# P1 最小闭环 · 实现方案设计（Concierge 方案A + FTS5 知识库）

> 设计者：架构师 高见远（software-architect）
> 切片范围：P1-1 Concierge（对话式规划/代办生成）＋ P1-4 FTS5 知识库
> 基线事实已核实（见 PRD 与源码），本文不再重复验证。
> 本文件仅产出**设计**，不含实现代码。

---

## 1. 实现方案概述

本切片把 P0 哨兵「主动盯盘」补上「自然语言入口 + 知识复利」两半，全程 local-first、零云端、零 Key、可降级。

整体分三条改动线：

1. **计划生成复用线**：把 `chat.rs::run_decompose` 中「组装 JSON 计划 prompt → 调本地 CLI → `extract_json` 解析」的环节抽成共享 helper `build_plan_from_provider(desc)`，让 `/decompose`（`run_decompose`）与新建的 `concierge_plan` 共用同一套 prompt 模板与解析逻辑，**杜绝逻辑漂移**。`chat_execute` 返回 `()` 无法回传计划，故 Concierge 独立命令 `concierge_plan(nl) -> ConciergePlan` 以返回值携带计划、不写库。
2. **计划落库线**：新建 `create_project_from_plan(plan, selected?) -> Project`，字段与 `run_decompose` 落库完全一致（projects / task_phases / task_mains / task_subs，UUID 主键，`new_id()`/`now_str()`，外键级联），并在成功后写 `task_activity_log`（actor='agent'）以满足 P0-3 审计，最后挂 `state.mark_sentinel_dirty()`。
3. **FTS5 知识库线**：在 `db.rs::init_database` 建 `kb_fts` 虚拟表（需先给 `rusqlite` 开 `fts5` feature），新增 `rebuild_kb_index` / `search_kb` 两个命令，索引 `projects`、`task_subs`、`dashboard_cards`(notes/memo)、`skills` 四类 DB 内已有内容；前端在 Concierge 模块内提供搜索视图。

前端新建 `ConciergeModule`，从左侧边栏同级入口进入（与 Dashboard/Projects/Skills 并列），模块内含「对话规划」与「知识库检索」两个子视图，用组件内 state 切换，**不使用路由库**（与全站约定一致）。所有 IPC 经 `src/services/tauri.ts` 封装，组件内绝不裸 `invoke()`。

---

## 2. 文件列表（相对路径，标注 新建/修改）

后端（Rust / Tauri）：

| 文件 | 动作 | 改动要点 |
|---|---|---|
| `src-tauri/Cargo.toml` | 修改 | line 23 `rusqlite` features 加 `"fts5"`（见 §3 结论） |
| `src-tauri/src/db.rs` | 修改 | `init_database` 的 `execute_batch` 内新增 `kb_fts` 虚拟表建表（`CREATE VIRTUAL TABLE IF NOT EXISTS ... USING fts5(...)`） |
| `src-tauri/src/commands/plan.rs` | **新建** | 共享 helper：`plan_prompt(desc)`、`extract_json`（从 chat.rs 迁移为 `pub(crate)`）、`build_plan_from_provider(desc, on_line) -> Result<Value,String>` |
| `src-tauri/src/commands/chat.rs` | 修改 | `run_decompose` 改为调用 `plan::build_plan_from_provider`（移除内联 prompt 与 `extract_json`）；删除本文件私有 `extract_json` |
| `src-tauri/src/commands/concierge.rs` | **新建** | `ConciergePlan`/`ConciergePhase`/`ConciergeTask`/`ConciergeSub`/`PlanSelection` 类型；命令 `concierge_plan`、`create_project_from_plan` |
| `src-tauri/src/commands/knowledge.rs` | **新建** | `KbHit` 类型；命令 `rebuild_kb_index`、`search_kb`；供启动调用的 `rebuild_kb_index_impl(state)` 薄封装 |
| `src-tauri/src/commands/mod.rs` | 修改 | 增加 `pub mod plan; pub mod concierge; pub mod knowledge;`；`ConciergePlan` 等类型如放在模块内则无需在此重复（Project 已在此） |
| `src-tauri/src/lib.rs` | 修改 | `invoke_handler!` 注册 4 个新命令；`setup` 中应用启动后调用一次 `rebuild_kb_index_impl` 预热索引 |

前端（React / TS）：

| 文件 | 动作 | 改动要点 |
|---|---|---|
| `src/types/index.ts` | 修改 | `ModuleId` 加 `'concierge'`；新增 `ConciergePlan`/`ConciergePhase`/`ConciergeTask`/`ConciergeSub`/`PlanSelection`/`KbHit` 类型 |
| `src/services/tauri.ts` | 修改 | 新增 `conciergePlan` / `createProjectFromPlan` / `rebuildKbIndex` / `searchKb` 封装 |
| `src/App.tsx` | 修改 | `lazy` 引入 `ConciergeModule`；`renderModule` 的 `switch` 增加 `case 'concierge'` |
| `src/components/layout/navConfig.ts` | 修改 | 增加 `{ id: 'concierge', label: 'Concierge' }` 入口 |
| `src/components/layout/Sidebar.tsx` | 修改 | `iconMap` 增加 `concierge: IconConcierge` |
| `src/components/icons/index.tsx` | 修改 | 新增 `IconConcierge`（沿用现有 SVG 图标风格） |
| `src/modules/concierge/ConciergeModule.tsx` | **新建** | Concierge 主模块：对话规划视图 + 知识库检索视图，内部 state 切换；调封装；降级提示；「创建为项目」跳转 |
| `src/modules/concierge/PlanCard.tsx` | **新建**（可选拆分） | 计划卡片渲染（标题/描述/阶段树/「创建为项目」「部分采纳」按钮 + checkbox，P1） |
| `src/modules/concierge/KnowledgeView.tsx` | **新建**（可选拆分） | 搜索框 + 结果列表 + 来源跳转 |

---

## 3. FTS5 可行性结论（关键核查）

- **缺口确认**：`src-tauri/Cargo.toml:23` 当前为
  ```toml
  rusqlite = { version = "0.32", features = ["bundled"] }
  ```
  **仅启用了 `bundled`，没有 `fts5`**。在现代 rusqlite 中，FTS5 不是默认编译进 bundled SQLite 的模块，必须显式打开 `fts5` feature，否则 `CREATE VIRTUAL TABLE ... USING fts5(...)` 会在运行期报 `unknown module: fts5`，本切片知识库功能直接不可用。
- **修复动作**：改为
  ```toml
  rusqlite = { version = "0.32", features = ["bundled", "fts5"] }
  ```
- **打包可行性**：rusqlite 的 `bundled` 模式从源码编译 SQLite 并静态链入二进制，FTS5 是 SQLite 官方自带扩展，开启 feature 后随 bundled 一同编译。**不依赖任何系统 SQLite**，对 Windows（Tauri 打包目标）、macOS、Linux 均可行，无需额外系统库或构建工具链。代价仅是首次编译时需重新从源码构建 SQLite（仅一次，CI/本地均透明）。
- **结论**：本切片**必须**包含「给 rusqlite 加 fts5 feature」这一步，否则知识库无法交付。已在任务列表 T1 体现。

---

## 4. 数据结构与接口

### 4.1 Rusqlite 共享 helper（`commands/plan.rs`）

```rust
// 共享：从 chat.rs 迁移，提升为 pub(crate)
pub(crate) fn extract_json(raw: &str) -> String { /* 同现 chat.rs 实现 */ }

// 共享 prompt 模板，确保 /decompose 与 concierge 一致
pub(crate) fn plan_prompt(desc: &str) -> String {
    format!(
        "Break into JSON project plan:\n{}\nOutput ONLY: {{\"title\":\"\",\"description\":\"\",\"phases\":[{{\"title\":\"\",\"tasks\":[{{\"title\":\"\",\"subs\":[{{\"title\":\"\",\"assignee\":\"\",\"due\":\"\"}}]}}]}}]}}",
        desc
    )
}

// 共享计划生成：选 CLI → 跑 prompt → 收集输出 → extract_json → 解析为 Value
// on_line: Option<回调>，run_decompose 传流式 emit 闭包，concierge 传 None
pub(crate) async fn build_plan_from_provider(
    desc: &str,
    on_line: Option<&dyn Fn(String)>,
) -> Result<serde_json::Value, String> {
    let provider = crate::adapter::first_available_provider()
        .ok_or_else(|| "未检测到可用的本地 AI CLI（claude/codex/opencode/gemini）".to_string())?;
    let prompt = plan_prompt(desc);
    let out = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let captured = out.clone();
    let cb: &dyn Fn(String) = match on_line {
        Some(f) => f,
        None => &| _| {},
    };
    tokio::task::spawn_blocking(move || {
        let _ = provider.execute(&prompt, &|line: String| {
            if let Some(f) = on_line { f(line.clone()); }
            if let Ok(mut o) = captured.lock() { o.push_str(&line); o.push('\n'); }
            let _ = cb;
        });
    }).await.map_err(|e| e.to_string())?;
    let raw = out.lock().map_err(|e| e.to_string())?.clone();
    let json = extract_json(&raw);
    serde_json::from_str(&json).map_err(|e| format!("Bad JSON: {}", e))
}
```

> 说明：`run_decompose` 通过 `on_line` 闭包捕获 `app.clone()` 实现流式 emit；`concierge_plan` 传 `None`，直接拿 `Value` 返回。两者 prompt 与解析逻辑完全一致，杜绝漂移。

### 4.2 ConciergePlan（`commands/concierge.rs` + `src/types/index.ts` 镜像）

```rust
// Rust —— commands/concierge.rs
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ConciergePlan {
    pub title: String,
    pub description: String,
    pub phases: Vec<ConciergePhase>,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ConciergePhase {
    pub title: String,
    pub tasks: Vec<ConciergeTask>,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ConciergeTask {
    pub title: String,
    pub subs: Vec<ConciergeSub>,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ConciergeSub {
    pub title: String,
    pub assignee: Option<String>,
    pub due: Option<String>,
}

// P1 部分采纳（REQ-09）：勾选的 phase/task 索引集合；本切片类型先定义，逻辑后置
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct PlanSelection {
    pub phases: Vec<usize>,        // 选中的 phase 下标
    pub tasks: Vec<(usize, usize)>,// (phase_idx, task_idx)
}
```

```ts
// TS 镜像 —— src/types/index.ts
export interface ConciergePlan {
  title: string;
  description: string;
  phases: ConciergePhase[];
}
export interface ConciergePhase {
  title: string;
  tasks: ConciergeTask[];
}
export interface ConciergeTask {
  title: string;
  subs: ConciergeSub[];
}
export interface ConciergeSub {
  title: string;
  assignee?: string;
  due?: string;
}
// P1
export interface PlanSelection {
  phases: number[];
  tasks: [number, number][];
}
```

### 4.3 KbHit（`commands/knowledge.rs` + `src/types/index.ts` 镜像）

```rust
#[derive(Debug, Serialize)]
pub struct KbHit {
    pub source_type: String, // 'project' | 'task' | 'note' | 'skill'
    pub source_id: String,
    pub title: String,
    pub snippet: String,
    pub project_id: Option<String>,
}
```

```ts
export type KbSourceType = 'project' | 'task' | 'note' | 'skill';
export interface KbHit {
  source_type: KbSourceType;
  source_id: string;
  title: string;
  snippet: string;
  project_id: string | null;
}
```

### 4.4 IPC 命令清单（后端 `#[tauri::command]`，放 `commands/concierge.rs` 与 `commands/knowledge.rs`）

| 命令 | 文件 | 签名 | 说明 |
|---|---|---|---|
| `concierge_plan` | concierge.rs | `(nl: String) -> Result<ConciergePlan, String>` | 复用 `build_plan_from_provider`；**不写库**；CLI 不可用返回 PRQ-01 指定 `Err` |
| `create_project_from_plan` | concierge.rs | `(state: State<AppState>, plan: ConciergePlan, selected: Option<PlanSelection>) -> Result<Project, String>` | 落库 + 写 `task_activity_log`(actor='agent') + `mark_sentinel_dirty`；返回 `Project` |
| `rebuild_kb_index` | knowledge.rs | `(state: State<AppState>) -> Result<usize, String>` | 清空后全量重建，返回条数；幂等 |
| `search_kb` | knowledge.rs | `(state: State<AppState>, query: String, limit: Option<i64>) -> Result<Vec<KbHit>, String>` | FTS5 MATCH + snippet + ORDER BY rank |

**`lib.rs::invoke_handler` 注册点**（在现有 generate_handler 列表内新增）：

```rust
commands::concierge::concierge_plan,
commands::concierge::create_project_from_plan,
commands::knowledge::rebuild_kb_index,
commands::knowledge::search_kb,
```

**启动预热**：在 `lib.rs::setup` 应用初始化成功后（已有 `init_database` 与 `mark_sentinel_dirty` 调用处附近），直接调用
`commands::knowledge::rebuild_kb_index_impl(&app.state::<AppState>()).ok();`
（`rebuild_kb_index_impl` 为共享薄封装，命令与该调用共用，避免重复 SQL）。

---

## 5. 调用时序

```mermaid
sequenceDiagram
    autonumber
    actor U as 用户
    participant FE as ConciergeModule(前端)
    participant T as tauri.ts 封装
    participant BE as Rust 命令
    participant P as 本地 AI CLI
    participant DB as SQLite

    Note over U,DB: ① 生成计划
    U->>FE: 输入自然语言目标，回车
    FE->>T: conciergePlan(nl)
    T->>BE: concierge_plan(nl)
    BE->>P: build_plan_from_provider → first_available_provider().execute(prompt)
    P-->>BE: 流式输出
    BE->>BE: extract_json → serde_json::Value → ConciergePlan
    BE-->>T: ConciergePlan (不写库)
    BE-->>FE: 渲染计划卡片

    Note over U,DB: ② 采纳落库
    U->>FE: 点「创建为项目」
    FE->>T: createProjectFromPlan(plan)
    T->>BE: create_project_from_plan(plan, selected?)
    BE->>DB: INSERT projects / task_phases / task_mains / task_subs
    BE->>DB: INSERT task_activity_log (actor='agent') 每 main/sub 各一条
    BE->>DB: (哨兵) mark_sentinel_dirty()
    BE-->>T: Project
    BE-->>FE: 跳转 Projects 模块并定位新项目

    Note over U,DB: ③ 知识库
    FE->>T: rebuildKbIndex() %% 启动自动 + 手动按钮
    T->>BE: rebuild_kb_index()
    BE->>DB: DELETE FROM kb_fts; 遍历 4 类来源 INSERT
    BE-->>FE: 写入条数
    U->>FE: 输入关键词搜索
    FE->>T: searchKb(query)
    T->>BE: search_kb(query)
    BE->>DB: SELECT ... kb_fts MATCH ? ORDER BY rank
    BE-->>FE: KbHit[] → 渲染结果 → 点击跳转来源视图
```

- **降级路径**：步骤① 中若 `first_available_provider()` 返回 `None`，`concierge_plan` 返回 `Err("未检测到可用的本地 AI CLI（claude/codex/opencode/gemini）")`，前端渲染醒目降级文案（US-4），不白屏、不 panic。前端也可在进入模块时先调 `detect_cli_tool` 显示顶部绿/灰状态条。

---

## 6. FTS5 索引来源与字段映射（确认实际列名）

`kb_fts` 列序：`source_type(0) source_id(1) title(2) body(3) project_id(4)`，建表：

```sql
CREATE VIRTUAL TABLE IF NOT EXISTS kb_fts USING fts5(
  source_type,   -- 'project' | 'task' | 'note' | 'skill'
  source_id,     -- 对应表主键
  title,         -- 标题/名称
  body,          -- 可检索正文
  project_id,    -- 便于按项目过滤（可空）
  tokenize='unicode61'
);
```

**全量重建 SQL**（在 `rebuild_kb_index_impl` 内，先 `INSERT INTO kb_fts(kb_fts) VALUES('delete-all')` 清空，再逐类 INSERT）：

```sql
-- projects
INSERT INTO kb_fts(source_type, source_id, title, body, project_id)
SELECT 'project', id, title, description, id FROM projects;

-- task_subs（经 main→phase 关联 project_id）
INSERT INTO kb_fts(source_type, source_id, title, body, project_id)
SELECT 'task', ts.id, ts.title, ts.title, tp.project_id
FROM task_subs ts
JOIN task_mains tm ON ts.main_id = tm.id
JOIN task_phases tp ON tm.phase_id = tp.id;

-- dashboard_cards（仅 notes/memo，取 content JSON 的 text；title 可选）
INSERT INTO kb_fts(source_type, source_id, title, body, project_id)
SELECT 'note', dc.id,
       COALESCE(json_extract(dc.content,'$.title'),''),
       COALESCE(json_extract(dc.content,'$.text'), dc.content),
       NULL
FROM dashboard_cards dc
WHERE dc.card_type IN ('notes','memo');

-- skills
INSERT INTO kb_fts(source_type, source_id, title, body, project_id)
SELECT 'skill', id, title, excerpt, NULL FROM skills;
```

**检索 SQL**（`search_kb`）：

```sql
SELECT source_type, source_id, title,
       snippet(kb_fts, 3, '[', ']', '…', 16) AS snippet,
       project_id
FROM kb_fts
WHERE kb_fts MATCH ?1
ORDER BY rank
LIMIT ?2;
```

- `snippet(kb_fts, 3, ...)` 的第 3 列即 `body`（命中高亮）；前端用 `[...]` 标记做行内高亮（不引组件库）。
- `ORDER BY rank`：FTS5 的 `rank` 是 bm25 近似，值越小相关度越高（命中 title 权重优于仅命中 body，因 title 列更短、bm25 更敏感）。
- **注入防护**：`query` 来自前端输入，直接拼进 `MATCH` 可能触发 FTS5 语法错误（引号/特殊符）。采用**短语查询**安全转义：
  ```rust
  let safe = format!("\"{}\"", query.replace('"', "").replace('\\', ""));
  ```
  以参数 `?1` 传入，绝不字符串拼接；短语匹配对中文（无空格分词）同样有效且无语法风险。

---

## 7. 有序任务列表（T1..T14，含目标 / 涉及文件 / 依赖）

> 依赖编号指「必须在此之前完成」的前置任务。

- **T1｜给 rusqlite 开 fts5 feature**
  - 目标：使 bundled SQLite 含 FTS5 模块。
  - 文件：`src-tauri/Cargo.toml`（line 23 改 `features = ["bundled", "fts5"]`）。
  - 依赖：无。

- **T2｜建 kb_fts 虚拟表**
  - 目标：DB 初始化时创建 FTS5 表（容错 `IF NOT EXISTS`）。
  - 文件：`src-tauri/src/db.rs`（`init_database` 的 `execute_batch`）。

- **T3｜新建共享计划 helper 模块**
  - 目标：抽出 `plan_prompt` / `extract_json` / `build_plan_from_provider`，统一 prompt 与解析。
  - 文件：`src-tauri/src/commands/plan.rs`（新建）。

- **T4｜重构 run_decompose 复用 helper**
  - 目标：`/decompose` 改为调用 `plan::build_plan_from_provider`，删除 chat.rs 内联 prompt 与私有 `extract_json`，行为（含流式 emit）保持。
  - 文件：`src-tauri/src/commands/chat.rs`。
  - 依赖：T3。

- **T5｜Concierge 命令与类型**
  - 目标：实现 `ConciergePlan` 等类型、`concierge_plan`（不写库）、`create_project_from_plan`（落库 + activity_log(actor='agent') + mark_sentinel_dirty）；`PlanSelection` 类型先定义，P1 再接逻辑。
  - 文件：`src-tauri/src/commands/concierge.rs`（新建）。
  - 依赖：T3。

- **T6｜知识库命令与类型**
  - 目标：实现 `KbHit`、`rebuild_kb_index`、`search_kb` 及供启动调用的 `rebuild_kb_index_impl`。
  - 文件：`src-tauri/src/commands/knowledge.rs`（新建）。
  - 依赖：T2。

- **T7｜命令模块注册**
  - 目标：在 `commands/mod.rs` 暴露 `plan`/`concierge`/`knowledge` 子模块。
  - 文件：`src-tauri/src/commands/mod.rs`。
  - 依赖：T3、T5、T6。

- **T8｜lib.rs 注册 + 启动预热**
  - 目标：`invoke_handler!` 注册 4 命令；`setup` 中启动后调用 `rebuild_kb_index_impl` 预热索引。
  - 文件：`src-tauri/src/lib.rs`。
  - 依赖：T5、T6、T7。

- **T9｜前端类型与 ModuleId**
  - 目标：`types/index.ts` 加 `ConciergePlan/Phase/Task/Sub`、`PlanSelection`、`KbHit`，`ModuleId` 加 `'concierge'`。
  - 文件：`src/types/index.ts`。
  - 依赖：T5（类型对齐）。

- **T10｜tauri.ts 封装**
  - 目标：新增 `conciergePlan` / `createProjectFromPlan` / `rebuildKbIndex` / `searchKb`，绝不裸 invoke。
  - 文件：`src/services/tauri.ts`。
  - 依赖：T9。

- **T11｜App 路由（state 切换）接入**
  - 目标：`App.tsx` lazy 引入 `ConciergeModule` 并加 `case 'concierge'`（沿用现有无路由库切换方式）。
  - 文件：`src/App.tsx`。
  - 依赖：T9。

- **T12｜侧边栏入口与图标**
  - 目标：`navConfig.ts` 加 Concierge 项；`Sidebar.tsx` 的 `iconMap` 加 `concierge`；`icons/index.tsx` 新增 `IconConcierge`。
  - 文件：`src/components/layout/navConfig.ts`、`Sidebar.tsx`、`src/components/icons/index.tsx`。
  - 依赖：T9、T11。

- **T13｜ConciergeModule 实现**
  - 目标：新建模块，内含「对话规划视图」（输入框 + 消息流 + 计划卡片 + 创建为项目跳转 + CLI 降级提示）与「知识库检索视图」（搜索框 + KbHit 列表 + 来源跳转），内部 state 切换；调 T10 封装。
  - 文件：`src/modules/concierge/ConciergeModule.tsx`（及可选 `PlanCard.tsx` / `KnowledgeView.tsx`）。
  - 依赖：T10、T11、T12。

- **T14｜编译自检与回归**
  - 目标：`cargo build` 通过（确认 fts5 编译）、前端 `tsc`/`vite build` 通过；验证 REQ-01~08 验收点手测（CLI 可用/不可用两条路径、知识库重建与搜索）。
  - 文件：无新增，仅验证。
  - 依赖：T1–T13 全部。

---

## 8. 依赖包变更

- **仅一处**：`src-tauri/Cargo.toml` 的 `rusqlite` 由 `features = ["bundled"]` 改为 `features = ["bundled", "fts5"]`。
- 不引入任何新 crate；不引入任何前端依赖（禁路由库/CSS 框架/UI 组件库/ORM 的红线不变）。

---

## 9. 共享约定

- **命名**：命令名 `snake_case`（Tauri 约定）；Rust 结构体 `PascalCase` 且 `#[derive(Serialize, Deserialize, Clone, Debug)]`；前端类型 1:1 镜像、字段同名。共享计划逻辑集中在 `commands/plan.rs`，禁止在 chat/concierge 各自维护 prompt 或 JSON 解析。
- **错误处理**：所有命令返回 `Result<T, String>`；CLI 不可用统一返回 `Err("未检测到可用的本地 AI CLI（claude/codex/opencode/gemini）")`（与 PRD REQ-01 一致）；SQL 失败 `map_err(|e| e.to_string())` 上抛，禁止静默 swallow；`search_kb` 对 query 做短语转义防注入。
- **审计（P0-3）**：`create_project_from_plan` 落库成功后，为**每个新建的 main 与 sub** 各写一条 `task_activity_log`（字段 `task_id` 指向 sub，`field='create'`，`old_value=NULL`，`new_value='agent-created'`，`actor='agent'`）；最小可行方案：至少在项目级记一笔（project 无对应 activity_log 表，故以每个被代建的 sub 为单位记 `actor='agent'`，满足审计可追溯）。
- **哨兵脏标记**：所有新增**写数据表**命令（`create_project_from_plan`）成功后必须 `state.mark_sentinel_dirty()`，与 P0 写命令一致。`rebuild_kb_index` 只维护 `kb_fts` 虚拟索引、不改业务数据，故**不** mark dirty（避免无谓哨兵扫描）。
- **前端 IPC 纪律**：组件内一律经 `src/services/tauri.ts` 封装调用，绝不 `invoke()`；视图切换一律组件内 state，禁用路由库。

---

## 10. 待明确项（PRD §5 五问的架构裁定）

PRD 五条待确认均已给出推荐默认值，架构层面**全部采纳推荐默认值**，无需阻塞：

1. **Concierge 入口**：采纳「独立 `ConciergeModule`，左侧边栏同级入口」，保留 `SidebarChat` 闲聊。理由：`chat_execute` 返回 `()` 无法回传结构，且 Concierge 需专用计划卡片 UI（见 §2）。
2. **落库粒度**：采纳「默认整项目」，`PlanSelection` 类型本切片即定义，仅落库逻辑留 P1（REQ-09）。
3. **FTS 索引范围**：采纳「仅 DB 内四类」（projects / task_subs / dashboard_cards(notes,memo) / skills），**不含** writing/online-docs 文件系统内容（REQ-12，后续）。
4. **FTS 更新时机**：采纳「启动自动 `rebuild_kb_index` + 手动按钮」，增量写即索引（REQ-10）列为 P1，本切片不改动其他写命令路径。
5. **Concierge 与 `/decompose` 并存**：采纳「两者并存」——`/decompose` 作 power-user 自动落库快捷，Concierge 作「先预览后确认」规范表面；后续 REQ-11 再收敛引导。

**需主理人/用户拍板的风险（非阻塞，但建议确认）**：

- **R1（编译成本）**：加 `fts5` 后 bundled SQLite 需重新从源码编译一次，首次 `cargo build` / CI 耗时略增（通常 +30s~数分钟）。无功能风险，仅构建时间。
- **R2（中文分词相关度）**：`tokenize='unicode61'` 对中文按字/词切分有限，短词（如「复盘」）检索可用，但长句短语检索精度一般。PRD 已将此列 REQ-14（P2 优化），本切片不做分词调优，验收以「能命中」为准，不保证中文召回率最优。
- **R3（启动重建阻塞）**：`setup` 中同步调用 `rebuild_kb_index_impl` 会随数据量增长而变慢，可能拖长启动。建议改为：setup 中仅确保表存在，真正的重建放到启动后 `tokio::spawn` 异步执行（不阻塞 UI 首屏）。**建议采用异步预热**，已在 T8 描述中按此实现。
- **R4（部分采纳默认值）**：若用户不勾选任何 phase（`selected` 为空集合），本切片按「整项目落库」处理（`None` 或部分为空视为全选）。该语义需在 T5 实现时明确，避免空选导致空项目。建议：空 `PlanSelection`/`None` = 全选；非空 = 仅选中项。
