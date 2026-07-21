# T4 增量架构设计：将 flowix Agent 能力合并入 Personal OS 统一的 `loop_runner`

> 里程碑：T4（agent 合并，全程最高风险）
> 角色：架构师 高见远　|　形态：增量设计 + 任务分解（**不含实现代码**）
> 调研基准：`e8edc65`(T0-T3) + `5e1bac0`(T5)，已实读 `src-tauri/src/agent/*` 与 `src-tauri/src/knowledge_core/mod.rs` 及 `flowix-core/src/{service,memo_file/ops,memo_file/derivation,memo_file/types,search}.rs`

---

## 0. 实地调研结论（能力矩阵 + 关键事实）

### 0.1 三层能力对照表

| 能力 | 当前 agent 工具 (`tools.rs`) | knowledge_core 命令 (已注册) | flowix-core `MemoService` | 结论 |
|---|---|---|---|---|
| 搜索（业务表 FTS5） | ✅ `search_kb`（`kb_fts`，覆盖项目/任务/技能/决策…） | — | — | 现有，保留 |
| 搜索（Markdown 知识库） | ❌ 无 | ✅ `search_knowledge`（`svc.search_memos`，CJK bigram） | ✅ `search_memos` | **缺口：agent 搜不到 Markdown 笔记** |
| 列举笔记 | ❌ 无 | ❌ 无（仅前端命令） | ✅ `list_memos` / `list_memos_filtered` | 缺口 |
| 读笔记 | ❌ 无 | ✅ `read_knowledge_note` | ✅ `get_memo` | 缺口 |
| 新建笔记 | ❌ 无 | ✅ `create_knowledge_note` | ✅ `create_memo_named` | 缺口 |
| **精确编辑**（串替换，类 Claude Code Edit） | ❌ 无 | ❌ 未封装（命令层只有整篇覆写 `update_knowledge_note`） | ✅ `edit_memo_exact(id,old,new,dry_run)` | **缺口 + 高价值** |
| 整篇覆写 | ❌ 无 | ✅ `update_knowledge_note` | ✅ `save_memo` | 风险高，agent 不优先用 |
| 删除 | ❌ 无 | ✅ `delete_knowledge_note` | ✅ `delete_memo` | 破坏性，延后 |
| 改名 | ❌ 无 | ❌ 无 | ✅ `rename_memo` | 延后 |
| 按 tag 列举 | ❌ 无 | ❌ 无 | ✅ `list_memos_filtered(tag_id)` | 缺口（flowix 独有） |
| **tag 子树批量改名** | ❌ 无 | ❌ 无 | ✅ `move_memo_tag_locked` | **延后（高价值但高风险）** |
| 重建索引 | ❌ 无 | ✅ `rebuild_knowledge_index` | ✅ `reconcile_with_disk_bidirectional` | 已命令化，agent 一般不调 |
| 版本管理 | ❌ 无 | ❌ 无 | ✅ `list/create/read_memo_version` | 延后（复杂度高价值低） |

### 0.2 五个关键事实

1. **`search_kb` 与 Markdown 知识库是两套系统**。`search_kb` → `commands::knowledge::search_kb_impl` → 业务库 `kb_fts`（FTS5 trigram）；flowix 的 Markdown 笔记由 `knowledge_core`（`AppState.knowledge: Arc<RwLock<MemoFile>>`）管理。agent 目前**完全接触不到 Markdown 笔记**——这是 T4 的核心缺口。
2. **`knowledge_core` 命令都是 Tauri command（签名带 `State<'_,AppState>`），agent 循环拿不到**；目前只有 `upsert_sentinel_note(state: &AppState, body: &str)` 是普通 `pub fn` 可供 agent 直接调用。→ 需抽离 `*_kb_impl(state, …)` 纯函数供 agent 复用（DRY，与 `upsert_sentinel_note` 同模式）。
3. **flowix-core 已具备 T4 所需的全部能力**（`edit_memo_exact` / `rename_memo` / `delete_memo` / `list_memos_filtered` / `move_memo_tag_locked` / `search_memos` 均已存在）。**flowix-core 零改动**——T4 只是把能力"暴露"给 agent，不需动 vendored 库。这是风险可控的根本依据。
4. **`Memo` 数据模型**：`id`(6位 key) / `filename`(含 `.md`) / `tags: Vec<String>`（路径式，如 `旅行/泰国/曼谷`）/ `todos` / `agents` / `preview` / `favorited` / `colors` / `properties`。
5. **"memo 派生/关联"的真实含义**：
   - **派生 (derivation)**：每次写盘自动 `apply_derived_memo_fields`（从 body 算 title/preview/tags/todos/agents）。**无需单独工具触发**，是自动副作用。
   - **关联 (association)**：基于**路径式 tag** 的分组（`#旅行/泰国/曼谷`），`move_memo_tag_locked` 支持整棵子树重命名。**flowix-core 中没有 memo↔memo 的硬链接字段**（`<note>` 只是 Tiptap 节点序列化，非结构化关系）。→ "关联"在 agent 层表现为**按 tag 检索 / tag 子树重命名**，而非图遍历。

---

## 1. T4 范围界定（"合并"具体指什么）

**定义**：把 flowix 的 memo / 知识操作**提升为 `loop_runner` 的一等 agent 工具**，操作对象 = 已集成的 `knowledge_core`（Markdown 真源）。沿用现有 `builtin_tools()` + `dispatch()` 的**注册式架构**（增量、additive，零改动工具发现 plumbing）。

**并入范围**（本设计建议的工具全集，分三档见 §10）：

- **A 档 · 读取/追加（低风险，必做）**：`search_kb_notes`、`read_kb_note`、`list_kb_notes`、`create_kb_note`
- **B 档 · 精确编辑（中风险，带护栏）**：`edit_kb_note`（基于 `edit_memo_exact`，比整篇覆写更安全）
- **C 档 · 破坏性/批量（高风险，延后）**：`delete_kb_note`、`rename_kb_note`、`list_kb_notes_by_tag`、`rename_kb_tag`、版本管理

**不做的**：新建笔记/笔记本体系、MCP 对外暴露（决策 5 已定）、flowix-core 改造、引入新框架/新依赖。

---

## 2. 实现方案 + 框架选型

| 项 | 决策 |
|---|---|
| 框架 | **沿用** Rust + Tauri2 + rusqlite + flowix-core(vendored) + rllm 1.1。**不引入新框架/新依赖**。 |
| flowix-core 改动 | **零**。所有能力 `MemoService` 已有。 |
| 工具发现架构 | 复用现有 `builtin_tools()` 追加 `ToolSpec` + `dispatch()` 增加 `match` 分支（与现有 5 工具完全同构）。**loop_runner 的调用 plumbing 不变**（已支持任意 builtin 工具）。 |
| 后端抽离 | `knowledge_core/mod.rs` 新增 `pub fn *_kb_impl(state: &AppState, …) -> Result<String,String>`，返回与 `dispatch_*` 一致的 `ToolResult` JSON；现有 Tauri 命令体**委托**给同一 impl（消除重复，DRY）。 |
| 编辑安全 | agent 的"修改"统一走 `edit_kb_note`（`edit_memo_exact`，精确串替换 + 冲突检测 + `dry_run` 预检），**不**走整篇覆写 `update_knowledge_note`。 |
| 锁顺序 | 严格遵循 `knowledge_core/mod.rs::upsert_sentinel_note` 的约定：`state.db` 与 `state.knowledge` **顺序持有、从不同时持有**，避免死锁。 |
| 命名 | 新工具统一 `kb_*` 前缀（如 `search_kb_notes` / `read_kb_note`），与 legacy `search_kb`（业务 FTS5）**显式区分**，避免 LLM 混淆两套搜索。 |

---

## 3. 文件列表（新增 / 修改）

| 文件 | 动作 | 说明 |
|---|---|---|
| `src-tauri/src/knowledge_core/mod.rs` | **修改** | 抽离 `pub fn *_kb_impl`（search/read/list/create/edit/delete/rename/by_tag/rename_tag）；Tauri 命令体委托 impl；新增 KB DTO（如 `EditedNoteResult`）。**本里程碑核心后端文件**。 |
| `src-tauri/src/agent/tools.rs` | **修改** | `builtin_tools()` 追加 KB 工具 `ToolSpec`；`dispatch()` 增加 `match` 分支；新增 `dispatch_*_kb_*` 函数。 |
| `src-tauri/src/agent/loop_runner.rs` | **修改** | `build_system_prompt` 更新（说明 Markdown KB 工具 + 与 legacy `search_kb` 的分工 + 破坏性操作护栏提示）。 |
| `src-tauri/src/agent/types.rs` | **视情况** | 复用现有 `ToolCall`/`ToolSpec`/`ToolResult`；如需 KB 专属 DTO 可在此加（多数情况不需改）。 |
| `src-tauri/src/agent/mod.rs` | **视情况** | KB 工具相关常量（如工具前缀、默认 notebook id 透传）；目前 `DEFAULT_NOTEBOOK_ID` 已在 knowledge_core，通常无需改。 |
| `src-tauri/src/agent/dream.rs` | **视情况** | 若 dream 引擎复用 `list_tools_from_connections` 或自行构造工具集，需同步 KB 工具（通常无需改，因 builtin_tools 自动包含）。 |
| `src-tauri/flowix-core/src/*` | **无改动** | 所有所需能力已存在。 |
| `docs/t4-agent-merge-architecture.md` | 新增 | 本设计文档。 |
| `docs/t4-class-diagram.mermaid` / `docs/t4-sequence-diagram.mermaid` | 新增 | 抽取图。 |

---

## 4. 数据结构与接口（仅签名/契约，不写实现）

### 4.1 复用现有类型（无需扩展 `ToolCall` / `ToolSpec` / `ToolResult`）
- `ToolCall { id, name, arguments }`（`types.rs`）——不变。
- `ToolSpec { name, description, parameters: JSONSchema }`（`types.rs`）——不变，仅新增条目。
- `ToolResult<T> { success: bool, data: Option<T>, error: Option<String> }`（`tools.rs`）——不变，KB 工具统一返回此 JSON。

### 4.2 knowledge_core 新增 `*_kb_impl` 签名（纯函数，供 agent 调用）

```rust
// 全部位于 knowledge_core/mod.rs，签名对齐现有 dispatch_* 约定

/// 搜索 Markdown 知识库（flowix CJK bigram 倒排）。区别于 legacy search_kb（业务表 FTS5）。
pub fn search_kb_notes_impl(state: &AppState, query: &str, limit: Option<usize>)
    -> Result<KnowledgeSearchResult, String>;

/// 读取一篇笔记完整 Markdown（含 frontmatter key）。
pub fn read_kb_note_impl(state: &AppState, id: &str)
    -> Result<KnowledgeNoteContent, String>;

/// 列举笔记。notebook 缺省默认库；filter 为标题/正文模糊；tag 为路径式 tag 精确匹配。
pub fn list_kb_notes_impl(state: &AppState, notebook: Option<&str>, filter: Option<&str>, tag: Option<&str>)
    -> Result<Vec<KnowledgeNote>, String>;

/// 新建笔记（append-only，最低风险）。body 可含 frontmatter，自动注入 key。
pub fn create_kb_note_impl(state: &AppState, body: &str, notebook: Option<&str>)
    -> Result<KnowledgeNote, String>;

/// 精确串替换编辑（类 Claude Code Edit）。dry_run=true 仅返回是否会改/冲突，不落盘。
pub fn edit_kb_note_impl(state: &AppState, id: &str, old_text: &str, new_text: &str, dry_run: bool)
    -> Result<EditedNoteResult, String>;

// —— 以下为 C 档（延后）——
pub fn delete_kb_note_impl(state: &AppState, id: &str) -> Result<bool, String>;
pub fn rename_kb_note_impl(state: &AppState, id: &str, new_title: &str) -> Result<KnowledgeNote, String>;
pub fn list_kb_notes_by_tag_impl(state: &AppState, tag: &str) -> Result<Vec<KnowledgeNote>, String>;
pub fn rename_kb_tag_impl(state: &AppState, old_tag: &str, new_tag: &str) -> Result<MoveTagReport, String>;

/// 新增 DTO：edit 结果（含 dry_run 预览）。
pub struct EditedNoteResult {
    pub id: String,
    pub changed: bool,        // dry_run=true 时表示"若执行会改变"
    pub old_bytes: usize,
    pub new_bytes: usize,
    pub note: Option<KnowledgeNote>, // dry_run=false 时回填
}
```

> `edit_kb_note_impl` 内部调用 `MemoService::edit_memo_exact(id, old, new, dry_run)`：
> - `old_text` 在文档中**0 次匹配** → 返回 `Err("edit: old_string not found …")`
> - **>1 次匹配** → 返回 `Err("edit: old_string matched N times … provide more context")`（强制 LLM 提供更多上下文，避免误改）
> - `dry_run=true` → 返回 `changed=true/false`，**不写盘**

### 4.3 agent 工具 spec（加入 `builtin_tools()`）

| Tool name | 参数 (JSON Schema) | 后端调用 |
|---|---|---|
| `search_kb_notes` | `query:string(required)`, `limit:number(default 20)` | `search_kb_notes_impl` |
| `read_kb_note` | `id:string(required)` | `read_kb_note_impl` |
| `list_kb_notes` | `notebook?:string`, `filter?:string`, `tag?:string` | `list_kb_notes_impl` |
| `create_kb_note` | `body:string(required)`, `notebook?:string` | `create_kb_note_impl` |
| `edit_kb_note` | `id:string(required)`, `old_text:string(required)`, `new_text:string(required)`, `dry_run:boolean(default false)` | `edit_kb_note_impl` |
| *(C档)* `delete_kb_note` | `id:string` | `delete_kb_note_impl` |
| *(C档)* `rename_kb_note` | `id:string`, `new_title:string` | `rename_kb_note_impl` |
| *(C档)* `list_kb_notes_by_tag` | `tag:string` | `list_kb_notes_by_tag_impl` |
| *(C档)* `rename_kb_tag` | `old_tag:string`, `new_tag:string` | `rename_kb_tag_impl` |

### 4.4 类图（结构关系）

见 `docs/t4-class-diagram.mermaid`（亦内联如下）：

```mermaid
classDiagram
    class AppState {
        +db: Mutex~Connection~
        +knowledge: Arc~RwLock~MemoFile~~
        +mcp_manager: Arc~Mutex~McpServerManager~~
    }
    class ToolCall {
        +id: String
        +name: String
        +arguments: String
    }
    class ToolSpec {
        +name: String
        +description: String
        +parameters: Value
    }
    class AgentToolRegistry {
        +builtin_tools() Vec~ToolSpec~
        +dispatch(state, call) Result~String,String~
    }
    class KnowledgeCoreImpl {
        +search_kb_notes_impl(state, q, lim)
        +read_kb_note_impl(state, id)
        +list_kb_notes_impl(state, nb, f, t)
        +create_kb_note_impl(state, body, nb)
        +edit_kb_note_impl(state, id, old, new, dry)
    }
    class MemoService {
        +get_memo(id)
        +create_memo_named(nb, title, body)
        +edit_memo_exact(id, old, new, dry)
        +delete_memo(id)
        +list_memos_filtered(...)
        +search_memos(q, nb, lim)
    }
    class MemoFile {
        +index + .md files
    }
    AppState --> MemoFile : knowledge
    AgentToolRegistry ..> ToolCall : dispatch(call)
    AgentToolRegistry ..> KnowledgeCoreImpl : calls impl
    KnowledgeCoreImpl ..> MemoService : with_service(&mut)
    MemoService --> MemoFile : read/write .md
```

---

## 5. 程序调用流程

### 5.1 工具发现（无需改 plumbing）
`loop_runner::run_agent_loop` 已调用 `list_tools_from_connections(...)` → `builtin_tools()`。只要在 `builtin_tools()` 追加 KB 的 `ToolSpec`，LLM 即能看到并使用它们；**`dispatch()` 与 `RllmProvider` 调用流程零改动**（现有 5 工具已验证此路径）。

### 5.2 典型编辑工作流（read → edit，最安全路径）

```mermaid
sequenceDiagram
    autonumber
    actor User
    participant Loop as loop_runner
    participant LLM as RllmProvider
    participant Disp as tools::dispatch
    participant KB as knowledge_core *_kb_impl
    participant Svc as MemoService
    participant MF as MemoFile

    User->>Loop: user_msg
    Loop->>Loop: build_system_prompt(kb_hits)
    Loop->>LLM: chat(messages, system, tools_spec)
    LLM-->>Loop: tool_call read_kb_note{id}
    Loop->>Disp: dispatch(state, call)
    Disp->>KB: read_kb_note_impl(state, id)
    KB->>Svc: get_memo(id)
    Svc->>MF: read .md
    MF-->>Loop: content (via tool_result)
    Loop->>LLM: push tool_result
    LLM-->>Loop: tool_call edit_kb_note{id, old_text, new_text}
    Loop->>Disp: dispatch(state, call)
    Disp->>KB: edit_kb_note_impl(state, id, old, new, false)
    KB->>Svc: edit_memo_exact(id, old, new, false)
    Svc->>MF: write_lock + replace + sync_index
    MF-->>Loop: EditedNoteResult
    Loop->>LLM: push tool_result
    LLM-->>Loop: final answer
    Loop-->>User: streamed
```

### 5.3 system prompt 更新（`build_system_prompt`）
- 保留现有角色定位 + 业务库检索（`search_kb`）。
- **新增**一段说明：
  - "你还能操作**本地 Markdown 知识库笔记**：用 `search_kb_notes` 搜笔记、`read_kb_note` 读原文、`list_kb_notes` 列举、`create_kb_note` 新建、**修改前先 `read_kb_note` 再用 `edit_kb_note` 做精确串替换**（不要凭空重写整篇）"。
  - "不要猜笔记 `id`；先用 list/search 拿到真实 id 再操作。"
  - "删除/改名/重命名 tag 等破坏性操作**仅当用户明确要求时**才调用，且先 `read` 确认。"
- 工具 schema 已在 `builtin_tools()` 中自带 `description`，LLM 据此区分 `search_kb`（业务）与 `search_kb_notes`（笔记）。

---

## 6. 依赖包列表

**无新增依赖。**
- `flowix-core`（已 vendored，v1.1.3）：`MemoService` / `MemoFile` 全部能力已就绪，**零改动**。
- `rllm`（已集成，T2）：`RllmProvider` 已接 `loop_runner` / `dream`。
- Rusqlite / serde / tokio / tauri：现有。

---

## 7. 任务列表（有序、含依赖，按实现排列）

> 共 5 个任务（满足任务分解硬上限）。`[P]` 为优先级。**Partial 推荐子集 = T4-1 + T4-2(A/B档) + T4-3 + T4-5；C 档工具（删除/改名/tag 子树）归入 T4-4 延后。**

| ID | 任务 | 涉及文件 | 依赖 | 优先级 | Partial |
|---|---|---|---|---|---|
| **T4-1** | [后端] `knowledge_core` 暴露 agent 可用的 `*_kb_impl` 纯函数（抽离 search/read/list/create/edit + C档桩） | `knowledge_core/mod.rs`（主）、`db.rs`（核对 `AppState.knowledge` 类型 + `mock_knowledge` 测试桩）、`agent/mod.rs`（如需常量） | 无 | P0 | ✅ 必做 |
| **T4-2** | [工具层] `tools.rs` 注册 KB 工具 spec + `dispatch` 分支 + `dispatch_*_kb_*` 实现 | `agent/tools.rs`（主）、`agent/types.rs`（复用 ToolResult）、`knowledge_core/mod.rs`（调用 T4-1 impl） | T4-1 | P0 | ✅ A/B 档必做；C 档仅加 spec 占位 |
| **T4-3** | [循环层] `loop_runner` 接入（system prompt 更新 + 破坏性操作护栏提示）；`dream.rs` 同步核查 | `agent/loop_runner.rs`、`agent/dream.rs`、`agent/mod.rs` | T4-2 | P0 | ✅ 必做 |
| **T4-4** | [高风险工具] 删除 / 改名 / tag 子树重命名（C 档，建议后续里程碑） | `agent/tools.rs`、`knowledge_core/mod.rs`、`agent/loop_runner.rs` | T4-2 | P2 | ⏸ 延后 |
| **T4-5** | [验证] 单元测试 + 集成测试（agent 调用 edit 工作流） | `knowledge_core/mod.rs`(tests)、`agent/tools.rs`(tests)、`agent/loop_runner.rs`(tests+集成) | T4-1..T4-4 | P0 | ✅ 必做 |

### 7.1 依赖图

```mermaid
graph TD
    T41[T4-1 后端 *_kb_impl] --> T42[T4-2 工具注册+分发]
    T42 --> T43[T4-3 loop接入+prompt+护栏]
    T42 --> T44[T4-4 高风险工具 延后]
    T41 --> T45[T4-5 测试验证]
    T42 --> T45
    T43 --> T45
    T44 --> T45
```

---

## 8. 共享知识（跨文件约定）

1. **工具命名规范**：KB 工具统一 `kb_*` 前缀（`search_kb_notes` / `read_kb_note` / `list_kb_notes` / `create_kb_note` / `edit_kb_note`）。legacy `search_kb` 保留为业务表搜索，两者并存不冲突。
2. **错误传递约定**：`dispatch_*` 返回 `Result<String, String>`；成功 = `ToolResult{success:true,data}` JSON，失败 = `Err(String)`。loop_runner 已对 `Err` 包成 `{"error": e}` 回灌 LLM（见 `loop_runner.rs` 第 191 行）。KB impl 内部 `FlowixError` 经 `e.to_string()` 转 `String`。
3. **id 约定**：memo 主键 = flowix 6 位 `key`（与 frontmatter `key:` 一致）。工具参数一律用 `id`；`read_kb_note` / `edit_kb_note` / `delete_kb_note` 接受 `id` 或 `filename`（`MemoService::resolve_memo` 两者皆认）。
4. **dry_run 预检约定**：`edit_kb_note` 的 `dry_run=true` 仅探测（返回 `changed` 与冲突信息，不写盘），供 loop_runner/测试先验证再执行；生产走 `false`。
5. **锁顺序铁律**：任何同时碰 `state.db` 与 `state.knowledge` 的函数，**严格顺序持有、从不同时持有**（沿用 `upsert_sentinel_note`）。KB 工具多数只碰 `state.knowledge`，但 `rename_kb_tag` / 涉及 settings 记录时须遵守。
6. **默认 notebook**：运行时 `lib.rs::setup` 已 `ensure_default_notebook`，故 impl 默认落 `DEFAULT_NOTEBOOK_ID`。**测试**用 `mock_knowledge()` 时该 notebook 未注册，测试须自行 `ensure_default_notebook`（参照 `knowledge_core/mod.rs::temp_knowledge_dir`）。
7. **派生字段自动**：所有写操作（create/edit/save/rename）后 `apply_derived_memo_fields` 自动重算 preview/tags/todos，agent 无需手动触发"派生"。

---

## 9. 待明确事项 + 风险清单（最高风险逐项标注）

### 9.1 待明确
- **U1**：T4 是否需要在 agent 对话里**展示笔记编辑结果**给前端（Tiptap 实时刷新）？还是仅落盘、由前端下次打开时读取？→ 建议 T4 仅落盘，前端按现有文件监听/重读机制自愈（与 T3 Tiptap 视图一致）。
- **U2**：`edit_kb_note` 的 `old_text` 是否需要支持多段/正则？→ 建议**仅精确子串**（与 `edit_memo_exact` 一致），靠冲突错误引导 LLM 补上下文，避免过度设计。
- **U3**：是否要暴露 `rebuild_knowledge_index` 给 agent？→ 不建议（重建是运维动作，且可能触发大量 index 写；已有命令供手动/启动用）。
- **U4**：loop_runner 与 dream 是否共用同一份工具集？→ 当前 dream 走独立路径；T4 只需保证 `builtin_tools()` 包含新工具，dream 若复用 `list_tools_*` 即自动获得，否则不改。

### 9.2 风险清单（R1=严重 R2=高 R3=中）

| # | 风险 | 等级 | 缓解 |
|---|---|---|---|
| R1 | **写操作破坏 Markdown 真源 / index.db**（agent 误改/误删用户笔记） | R1 | 读取/追加优先；编辑走 `edit_memo_exact` 精确替换（非整篇覆写）；破坏性工具（delete/rename/tag 子树）**默认不注册或仅 C 档延后**；system prompt 明确"破坏性操作仅当用户明确要求" |
| R2 | `edit_memo_exact` **串不唯一（>1 匹配）或 0 匹配**导致改错/改不动 | R1 | `edit_memo_exact` 已内置冲突检测返回 `Conflict`；agent 收到错误后补上下文重试；`dry_run` 可先探测 |
| R3 | **死锁**：`state.db`(Mutex) 与 `state.knowledge`(RwLock) 同时持有 | R2 | 严格顺序持有（约定 §8.5）；KB 工具多数只碰 knowledge |
| R4 | 工具 schema 与 LLM 不匹配 → 误调用（如把 `search_kb` 当笔记搜索） | R2 | `ToolSpec.description` 显式区分"业务表"vs"Markdown 笔记"；前缀 `kb_*`；prompt 指引 |
| R5 | agent 在 loop 内对**不存在/非法 id** 反复重试，耗尽 `MAX_ITERATIONS` | R3 | `dispatch` 返回明确 `Err`，loop_runner 已 break；必要时常量限制 KB 工具连续调用次数 |
| R6 | `create_kb_note` 空 body / 非法 frontmatter | R3 | 复用 flowix `create_memo_named` 的空 body 校验 + frontmatter `key` 注入；`derive_title` 兜底标题 |
| R7 | `rename_kb_tag` 批量改写多文件，中途崩溃留半成品 | R2 | flowix `move_memo_tag_locked` 原子写 + index 同步；下次 `reconcile_with_disk_bidirectional` 自愈。**故该工具归 C 档延后**。 |
| R8 | 引入回归到 chat/dream/sentinel（loop_runner 是共享循环） | R2 | T4 改动 additive（新增工具，不改既有 5 工具与 dispatch 主流程）；T4-5 全量回归测试覆盖 `search_kb`/feishu/mcp 既有路径 |

---

## 10. Partial 推荐范围（最高风险里程碑的克制方案）

**建议只并入「最低风险、最高价值」的子集，分两批：**

### 第一批（本次 T4 必做，风险可控）
- `search_kb_notes` — 让 agent 首次能搜 Markdown 笔记（**填补最大缺口**，只读，R3）
- `read_kb_note` — 读原文供后续编辑（只读，R3）
- `list_kb_notes` — 列举/导航笔记（只读，R3）
- `create_kb_note` — 新建笔记（append-only，R3）
- `edit_kb_note` — 精确串编辑（**高价值**，走 `edit_memo_exact` + `dry_run` 预检 + 冲突错误护栏，R1 但已缓解）
- 对应任务：**T4-1 + T4-2(A/B) + T4-3 + T4-5**

### 第二批（建议后续里程碑，不在本次做）
- `delete_kb_note` / `rename_kb_note` — 破坏性 + 文件改名副作用（R1/R2）
- `list_kb_notes_by_tag` / `rename_kb_tag` — tag 子树批量改写，中途崩溃风险（R2，见 R7）
- memo 版本管理 — 复杂度高、即时价值低

> **理由**：第一批全部是"读 + 追加 + 受控精确改"，且 flowix-core 已提供底层能力、工具发现 plumbing 完全复用既有模式、改动 additive——可在不触碰"对外暴露/MCP/新框架"的前提下，把 flowix 知识操作真正变成 agent 一等公民。第二批的破坏性/批量操作是 T4"最高风险"的实质来源，延后可在验证第一批稳定性后再审慎推进。

---

## 11. 验证方式（cargo test 要点）

> 沙箱 `aws-lc-sys` 有缓存可跑；**本机仍建议实跑** `cargo test` 与 `cargo build` 确认无回归。

### 11.1 单元测试（knowledge_core）
- `create_kb_note_impl` → `read_kb_note_impl` 往返：新建含 frontmatter `key` 的笔记，读回应含 `key: <id>`。
- `edit_kb_note_impl`：
  - 正常：old 出现 1 次 → `changed=true`，重读正文含 `new_text`。
  - 0 匹配 → `Err("edit: old_string not found")`。
  - >1 匹配 → `Err("matched N times")`。
  - `dry_run=true` → `changed` 正确且**磁盘未变**。
- `search_kb_notes_impl`：写入中文内容后能命中。
- `list_kb_notes_impl`：按 `filter` / `tag` 过滤正确。
- C 档（若实现）：`delete_kb_note_impl` 文件移除；`rename_kb_tag_impl` 子树改写 + index 同步。

### 11.2 单元测试（agent / tools）
- `builtin_tools()` 计数 = 现有 5 + 新增 A/B 档（如 10）；每个含非空 name/description/parameters。
- `dispatch` 路由：对每个新工具构造 `ToolCall`，断言返回 `ToolResult.success=true` 且 `data` 结构正确。
- `dispatch` 未知工具仍返回 `Err("unknown tool")` —— 保证既有路径不被破坏（沿用现有 `test_dispatch_unknown_tool`）。
- `read_kb_note` / `edit_kb_note` 传入非法 id → `Err`。

### 11.3 集成测试（agent-in-the-loop）
- 构造 `AppState`（用 `mock_knowledge()` + `ensure_default_notebook`），预置一篇笔记。
- 走 `loop_runner::run`（或 `tools::dispatch` 直接驱动）模拟 LLM 返回 `read_kb_note` → `edit_kb_note` 序列，断言：
  - 笔记内容被精确修改；
  - 派生字段（preview/tags）自动更新；
  - loop 在 `MAX_ITERATIONS` 内收敛并产出最终文本。
- 回归：`search_kb`（业务 FTS5）、feishu、mcp 工具既有 `dispatch` 测试全绿（防 additive 改动引入回归，见 R8）。

### 11.4 命令
```bash
cd src-tauri
cargo test -p personal-os knowledge_core          # 后端 impl
cargo test -p personal-os agent::tools            # 工具分发
cargo test -p personal-os agent::loop_runner      # 循环/集成
cargo build                                       # 全量编译确认无破坏
```
