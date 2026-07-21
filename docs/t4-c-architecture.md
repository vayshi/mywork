# T4-C 增量架构设计：Markdown 知识库「破坏性 / 批量」agent 工具（delete / rename / rename_tag）

> 里程碑：T4（agent 合并）· 子档：T4-4（C 档，破坏性/批量工具）
> 角色：架构师 高见远　|　形态：增量设计 + 任务分解（**不含实现代码**）
> 前序：`t4-agent-merge-architecture.md`（A/B 档，已提交 `98c5357`）；本档为 C 档补做。
> 实读基准：`knowledge_core/mod.rs`(L380–547)、`agent/tools.rs`、`agent/loop_runner.rs`、`flowix-core/src/service.rs`、`flowix-core/src/memo_file/ops.rs`、`flowix-core/src/memo_file/derivation.rs`、`flowix-core/src/memo_file/types.rs`。

---

## 0. 增量调研结论（C 档相关的真实事实）

### 0.1 flowix-core 真实签名（已实读，非假设）

| flowix `MemoService` 方法 | 真实签名 | 返回 | 说明 |
|---|---|---|---|
| `delete_memo` | `delete_memo(&mut self, id_or_filename: &str) -> Result<DeletedMemo, FlowixError>` | `DeletedMemo{ id:String, path:PathBuf, file_removed:bool }` | 内部 `resolve_memo`（**id 或 filename 皆可**）。`file_removed` 物理文件不在也清 index 时为 `true`。 |
| `rename_memo` | `rename_memo(&mut self, id_or_filename: &str, new_title: &str) -> Result<EditedMemo, FlowixError>` | `EditedMemo{ id, memo:Option<Memo>, .. }` | 内部 `resolve_memo`；**改标题会改 `.md` 文件名**（走 `MemoFile::rename_memo` 物理 rename + index 同步）。`new_title` 空串 → **no-op 保留原文件名**。 |
| `move_memo_tag_locked` | `move_memo_tag_locked(&self, notebook_id: Option<&str>, old_path: &str, new_path: &str) -> std::io::Result<MoveTagReport>` | `io::Result<MoveTagReport>` | **注意是 `&self` 且返回 `io::Result`**（非 `&mut self`/`FlowixError`）。内部持 `current_index_io` 锁，原子写 `.md` + index 同步；中途崩溃靠下次 `reconcile_with_disk_bidirectional` 自愈。 |
| `list_all_memos` | `list_all_memos(&mut self, notebook_id: Option<&str>) -> Vec<Memo>` | `Vec<Memo>`（`Memo{ id, filename, tags:Vec<String>, .. }`） | 只读，用于 C 档 dry_run 预览扫描受影响 memo。 |
| `resolve_memo` | `resolve_memo(&mut self, id_or_filename: &str) -> Result<ResolvedMemo, FlowixError>` | 同上 | A/B 档 `read_kb_impl` 等已依赖其 id-or-filename 语义；C 档 `delete/rename` 直接透传给 flowix，无需在 impl 层再调。 |

### 0.2 flowix `MoveTagReport`（types.rs L246）真实字段

```rust
pub struct MoveTagReport {
    pub affected_memos: usize,             // 实际被改写 .md + 同步 index 的 memo 数
    pub renamed_tags: Vec<(String,String)>,// 去重的 (old,new) tag 对（含子树 old_path/x）
}
```

**关键缺口**：flowix 的报告**不含受影响 memo 的 id 列表**。agent 执行批量改名后看不到"哪些笔记被改了"，不利可读性与审计。故 knowledge_core 侧需定义**扩展 DTO**，在调用前用只读扫描补上 `affected_ids`。

### 0.3 锁模型确认（沿用 A/B 档，无新风险）

- `with_service` 持有 `state.knowledge` 写锁（`RwLock::write`），内部 `MemoService` 方法再持 `MemoFile::current_index_io`（`Mutex`）→ 顺序 = **knowledge 外层 / current_index_io 内层**，与 A/B 档 `create/edit/delete` 完全一致。
- `move_memo_tag_locked(&self, …)` 同样只在内层持 `current_index_io`，**不产生新的锁获取顺序**，无死锁环。
- **C 档三个 impl 均不触碰 `state.db`** → 无需遵循 `upsert_sentinel_note` 的 `db`/`knowledge` 跨锁顺序铁律（该铁律仅当涉及 `state.db` 时才适用；本档 rename_kb_tag 不写 settings）。

### 0.4 A/B 档 `list_kb_impl` 现状（决策依据）

已实现的 `list_kb_impl(state, filter: Option<&str>)`（mod.rs L443）仅做**子串匹配**：
`filename 去.md` / `preview` / `任一 tag` 含 `needle` 即命中。其 `tag` 子串匹配对 path-style tag 已生效——例如 memo 带 `旅行/泰国/曼谷` 时，`filter="旅行/泰国"` 可命中。因此**无需为"按 tag 列笔记"新增独立工具**。

---

## 1. C 档范围界定与最终工具清单

### 1.1 最终工具（**3 个**，非 4 个）

| 工具名 | 风险 | 底层 flowix 能力 | 决策 |
|---|---|---|---|
| `delete_kb_note` | R1 不可逆 | `delete_memo` | **新增** |
| `rename_kb_note` | R1/R2 改文件名 | `rename_memo` | **新增** |
| `rename_kb_tag` | R2 批量改写子树 | `move_memo_tag_locked` | **新增** |
| ~~`list_kb_notes_by_tag`~~ | — | `list_memos_filtered` | **不新增**（复用 `list_kb_notes` 的 `filter` 子串匹配 path-style tag） |

### 1.2 关于 `list_kb_notes_by_tag` 的明确结论

**结论：C 档不新增 `list_kb_notes_by_tag` 工具。** 理由：
1. A/B 档 `list_kb_notes`（`list_kb_impl` 的 `filter`）已对 `Memo.tags` 做子串匹配，path-style tag（如 `旅行/泰国/曼谷`）可被 `filter="旅行/泰国"` 命中，覆盖"按 tag 列笔记"的 95% 场景。
2. 增设独立工具需修改已提交、QA 签署的 A/B 档 `list_kb_impl` 签名（加 `tag` 精确/prefix 参数），违反"改动保持 additive（不改 A/B 档既有 5 工具）"的约束。
3. 若未来确需"精确 prefix 匹配 vs 子串"的语义差异，再作为独立 additive 工具评估；本档仅在文档标注此复用约定。

---

## 2. 命名统一（最终决议）

现有桩（`mod.rs` L524–547）与 T4 文档 §4.2 规划名不一致，本档统一为与已注册 `search_kb_notes`/`read_kb_note` 一致的 `*_kb_note*` 风格。

### 2.1 改名清单（必须在 T4-4-1 执行）

| 旧桩名（mod.rs L527/532/541） | 新 impl 名 | 对应工具 | 备注 |
|---|---|---|---|
| `delete_kb_impl` | `delete_kb_note_impl` | `delete_kb_note` | 返回值由 `Result<bool>` 升级为 `Result<DeletedNoteResult>`（见 §4.1） |
| `rename_kb_impl` | `rename_kb_note_impl` | `rename_kb_note` | 语义不变，补齐真实实现 |
| `rename_tag_impl` | `rename_kb_tag_impl` | `rename_kb_tag` | 返回值由 `Result<()>` 升级为 `Result<MoveTagReport>`（见 §4.1） |
| （T4 §4.2 规划的 `list_kb_notes_by_tag_impl`） | — | — | **取消**，见 §1.2 |

> 三个旧桩当前**仅在本文件 C 档桩段被定义、无任何外部引用**（`tools.rs` 的 import 区 L15–18 只引入 A/B 档 5 个 impl）。故改名是纯本文件局部操作，不影响其他模块。

---

## 3. 实现方案 + 框架选型

| 项 | 决策 |
|---|---|
| 框架 | **沿用** Rust + Tauri2 + flowix-core(vendored)。**不引入新框架/新依赖**。 |
| flowix-core 改动 | **零**。所有能力 `delete_memo`/`rename_memo`/`move_memo_tag_locked`/`list_all_memos` 已存在。 |
| 后端抽离 | `knowledge_core/mod.rs` 用真实实现**替换** L524–547 的三个 `Err("...deferred")` 桩，新命名见 §2.1；新增 DTO `DeletedNoteResult` / `MoveTagReport`。 |
| 工具发现 | 复用 `builtin_tools()` 追加 3 个 `ToolSpec` + `dispatch()` 追加 3 个 `match` 分支 + 3 个 `dispatch_*_kb_*` 函数（与 A/B 档同构，additive）。 |
| 锁 | 全部经 `with_service`（持 `state.knowledge` 写锁）；C 档不碰 `state.db` → 无跨锁顺序问题。 |
| 改动性质 | **严格 additive**：新增 3 工具；不改 A/B 档 5 工具的 impl/dispatch 主体；仅改 `builtin_tools` 计数类测试断言（见 T4-4-2）。 |

---

## 4. 数据结构与接口（仅签名/契约/骨架）

### 4.1 新增 DTO（`knowledge_core/mod.rs`）

```rust
/// delete_kb_note 的结果（比 flowix DeletedMemo 多 filename 便于回显）。
#[derive(Debug, Clone, Serialize)]
pub struct DeletedNoteResult {
    pub id: String,          // 被删笔记 6 位 key
    pub filename: String,    // 被删物理文件名（含 .md）
    pub file_removed: bool,  // 物理文件是否真被移除（外部 rm 残留时为 true 仍清 index）
}

/// rename_kb_tag 的结果（扩展 flowix MoveTagReport：补 old/new/affected_ids/dry_run 供 agent 可读）。
#[derive(Debug, Clone, Serialize)]
pub struct MoveTagReport {
    pub old_tag: String,
    pub new_tag: String,
    pub affected_count: usize,          // = affected_ids.len()
    pub affected_ids: Vec<String>,      // 受影响 memo 的 id 列表（flowix 原报告没有，这里只读扫描补上）
    pub renamed_tags: Vec<(String,String)>, // 去重 (old,new) tag 对（含子树 old/x）
    pub dry_run: bool,                  // true=仅预览未落盘
}
```

### 4.2 三个 `*_kb_impl` 完整签名 + 错误语义

```rust
/// 删除单篇笔记（调用 flowix delete_memo，内部 resolve_memo 认 id 或 filename）。
/// 错误：id 不存在 → FlowixError::NotFound → Err(String)。
/// 成功：返回 DeletedNoteResult（file_removed 通常 true）。
pub fn delete_kb_note_impl(state: &AppState, id: &str) -> Result<DeletedNoteResult, String>;

/// 重命名单篇笔记（标题 → .md 文件名，调用 flowix rename_memo）。
/// 前置：new_title 非空，否则 Err("rename_kb_note: new_title must not be empty")。
/// 错误：id 不存在 → NotFound → Err。
/// 成功：返回改名后的 KnowledgeNote（filename 已变，派生字段已刷新）。
pub fn rename_kb_note_impl(state: &AppState, id: &str, new_title: &str) -> Result<KnowledgeNote, String>;

/// 按路径式 tag 批量重命名整棵子树（调用 flowix move_memo_tag_locked）。
/// dry_run=true：只读扫描受影响 memo，返回 MoveTagReport(dry_run=true)，**不落盘**。
/// dry_run=false：执行真实批量改写（原子写 + index 同步），返回 MoveTagReport(dry_run=false)。
/// 错误：old/new 非法（normalize 失败）→ InvalidInput Err；new 已存在 → AlreadyExists Err；
///       io 错误 → FlowixError::Io → Err。old==new → 返回空报告（no-op，非错误）。
pub fn rename_kb_tag_impl(
    state: &AppState,
    old_tag: &str,
    new_tag: &str,
    dry_run: bool,
) -> Result<MoveTagReport, String>;
```

### 4.3 agent 工具 spec（加入 `builtin_tools()`）

| Tool name | 参数 (JSON Schema) | required | 后端调用 |
|---|---|---|---|
| `delete_kb_note` | `id:string`, `confirm:boolean(default false)` | `id` | `delete_kb_note_impl` |
| `rename_kb_note` | `id:string`, `new_title:string` | `id`,`new_title` | `rename_kb_note_impl` |
| `rename_kb_tag` | `old_tag:string`, `new_tag:string`, `dry_run:boolean(default true)` | `old_tag`,`new_tag` | `rename_kb_tag_impl` |

> 护栏参数语义见 §10。

### 4.4 `dispatch_*` 函数骨架（调用对应 impl，返回 `ToolResult` JSON）

```rust
// tools.rs：import 区新增
use crate::knowledge_core::{
    create_kb_impl, delete_kb_note_impl, edit_kb_impl, list_kb_impl, read_kb_impl,
    rename_kb_note_impl, rename_kb_tag_impl, search_kb_impl as search_kb_notes_impl,
};

fn dispatch_delete_kb_note(state: &AppState, args: serde_json::Value) -> Result<String, String> {
    let id = args.get("id").and_then(|v| v.as_str()).ok_or("delete_kb_note: id required")?;
    let confirm = args.get("confirm").and_then(|v| v.as_bool()).unwrap_or(false);
    if !confirm {
        return Err("delete_kb_note: destructive — set confirm:true to actually delete".to_string());
    }
    let result = delete_kb_note_impl(state, id)?;
    serde_json::to_string(&ToolResult { success: true, data: Some(result), error: None })
        .map_err(|e| format!("serialize failed: {e}"))
}

fn dispatch_rename_kb_note(state: &AppState, args: serde_json::Value) -> Result<String, String> {
    let id = args.get("id").and_then(|v| v.as_str()).ok_or("rename_kb_note: id required")?;
    let new_title = args.get("new_title").and_then(|v| v.as_str())
        .ok_or("rename_kb_note: new_title required")?;
    let result = rename_kb_note_impl(state, id, new_title)?;
    serde_json::to_string(&ToolResult { success: true, data: Some(result), error: None })
        .map_err(|e| format!("serialize failed: {e}"))
}

fn dispatch_rename_kb_tag(state: &AppState, args: serde_json::Value) -> Result<String, String> {
    let old_tag = args.get("old_tag").and_then(|v| v.as_str()).ok_or("rename_kb_tag: old_tag required")?;
    let new_tag = args.get("new_tag").and_then(|v| v.as_str()).ok_or("rename_kb_tag: new_tag required")?;
    let dry_run = args.get("dry_run").and_then(|v| v.as_bool()).unwrap_or(true);
    let result = rename_kb_tag_impl(state, old_tag, new_tag, dry_run)?;
    serde_json::to_string(&ToolResult { success: true, data: Some(result), error: None })
        .map_err(|e| format!("serialize failed: {e}"))
}
```

`dispatch()` 的 `match` 分支追加：
```rust
"delete_kb_note" => dispatch_delete_kb_note(state, args),
"rename_kb_note" => dispatch_rename_kb_note(state, args),
"rename_kb_tag" => dispatch_rename_kb_tag(state, args),
```

### 4.5 类图（结构关系）

见 `docs/t4-c-class-diagram.mermaid`（亦内联如下）：

```mermaid
classDiagram
    class AppState {
        +db: Mutex~Connection~
        +knowledge: Arc~RwLock~MemoFile~~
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
        +search_kb_notes_impl(...)
        +read_kb_note_impl(...)
        +list_kb_impl(...)
        +create_kb_impl(...)
        +edit_kb_impl(...)
        +delete_kb_note_impl(state, id)
        +rename_kb_note_impl(state, id, new_title)
        +rename_kb_tag_impl(state, old, new, dry_run)
    }
    class DeletedNoteResult {
        +id: String
        +filename: String
        +file_removed: bool
    }
    class MoveTagReport {
        +old_tag: String
        +new_tag: String
        +affected_count: usize
        +affected_ids: Vec~String~
        +renamed_tags: Vec~(String,String)~
        +dry_run: bool
    }
    class MemoService {
        +delete_memo(id) DeletedMemo
        +rename_memo(id, title) EditedMemo
        +move_memo_tag_locked(nb, old, new) io::Result~MoveTagReport~
        +list_all_memos(nb) Vec~Memo~
    }
    class MemoFile {
        +index + .md files
    }
    AppState --> MemoFile : knowledge
    AgentToolRegistry ..> ToolCall : dispatch(call)
    AgentToolRegistry ..> KnowledgeCoreImpl : calls impl
    KnowledgeCoreImpl ..> MemoService : with_service(&mut)
    KnowledgeCoreImpl ..> DeletedNoteResult : returns
    KnowledgeCoreImpl ..> MoveTagReport : returns
    MemoService --> MemoFile : read/write .md
```

---

## 5. 程序调用流程

### 5.1 delete_kb_note（带 confirm 护栏）

```mermaid
sequenceDiagram
    autonumber
    actor User
    participant Loop as loop_runner
    participant LLM as RllmProvider
    participant Disp as tools::dispatch
    participant KB as knowledge_core delete_kb_note_impl
    participant Svc as MemoService
    participant MF as MemoFile

    User->>Loop: "删除笔记 X"（明确要求）
    Loop->>LLM: chat(system+tools)
    LLM-->>Loop: tool_call delete_kb_note{id, confirm:true}
    Loop->>Disp: dispatch(state, call)
    Disp->>Disp: confirm==true ?
    Disp->>KB: delete_kb_note_impl(state, id)
    KB->>Svc: delete_memo(id)
    Svc->>MF: resolve + remove .md + sync_index
    MF-->>Loop: DeletedNoteResult{file_removed:true}
    Loop->>LLM: tool_result(success)
    LLM-->>Loop: 最终确认文案
    Loop-->>User: streamed
```

### 5.2 rename_kb_tag（dry_run 预览 → 提交两段式）

```mermaid
sequenceDiagram
    autonumber
    actor User
    participant Loop as loop_runner
    participant LLM as RllmProvider
    participant Disp as tools::dispatch
    participant KB as knowledge_core rename_kb_tag_impl
    participant Svc as MemoService
    participant MF as MemoFile

    User->>Loop: "把标签 旅行/泰国 整棵改名到中国/泰国"
    Loop->>LLM: chat(system 含护栏)
    LLM-->>Loop: tool_call rename_kb_tag{old,new, dry_run:true}
    Loop->>Disp: dispatch
    Disp->>KB: rename_kb_tag_impl(old,new,true)
    KB->>Svc: list_all_memos + 只读扫描 tags
    KB-->>Loop: MoveTagReport{dry_run:true, affected_ids:[...], renamed_tags:[...]}
    Loop->>LLM: 预览受影响 N 篇
    LLM-->>Loop: tool_call rename_kb_tag{old,new, dry_run:false}
    Loop->>Disp: dispatch
    Disp->>KB: rename_kb_tag_impl(old,new,false)
    KB->>Svc: move_memo_tag_locked(old,new)
    Svc->>MF: 逐 memo 改写 #tag + 原子写 + index 同步
    MF-->>Loop: MoveTagReport{dry_run:false}
    Loop->>LLM: 提交结果
    LLM-->>Loop: 最终文案
```

---

## 6. 依赖包列表

**无新增依赖。**
- `flowix-core`（vendored）：`delete_memo`/`rename_memo`/`move_memo_tag_locked`/`list_all_memos` 全部就绪，**零改动**。
- 其余（rusqlite / serde / tauri / rllm / tokio）均为既有。

---

## 7. 任务列表（有序、含依赖）

> 共 **4** 个任务（满足任务分解硬上限 ≤5）。全部 additive，依赖 T4-1（已存在的 `*_kb_impl` 框架与 `with_service`）。

| ID | 任务 | 涉及文件 | 依赖 | 优先级 |
|---|---|---|---|---|
| **T4-4-1** | [后端] `knowledge_core/mod.rs`：改名 3 桩 → 真实 impl（`delete_kb_note_impl`/`rename_kb_note_impl`/`rename_kb_tag_impl`）+ 新增 DTO（`DeletedNoteResult`/`MoveTagReport`）+ C 档 impl 单元测 | `knowledge_core/mod.rs`（主） | T4-1 | P0 |
| **T4-4-2** | [工具层] `tools.rs`：import 区追加 3 impl；`builtin_tools()` 追加 3 `ToolSpec`；`dispatch()` 追加 3 分支 + 3 `dispatch_*_kb_*`；**更新 `builtin_tools` 计数断言 10→13 / feishu 13→16** | `agent/tools.rs`（主） | T4-4-1 | P0 |
| **T4-4-3** | [循环层] `loop_runner.rs`：更新 system prompt 破坏性操作护栏（含 `delete_kb_note` 需 `confirm:true`、`rename_kb_tag` 先 `dry_run:true` 预览）；补 prompt 测试断言；`dream.rs` 同步核查 | `agent/loop_runner.rs`（主）、`agent/dream.rs` | T4-4-2 | P1 |
| **T4-4-4** | [验证] C 档破坏性工具正确性 + legacy 回归（search_kb/feishu/mcp/既有 5 KB 工具不受影响） | `knowledge_core/mod.rs`(tests)、`agent/tools.rs`(tests)、`agent/loop_runner.rs`(tests) | T4-4-1..T4-4-3 | P0 |

### 7.1 依赖图

```mermaid
graph TD
    T41[T4-1 后端 *_kb_impl 框架] --> T441[T4-4-1 C档 impl+DTO]
    T441 --> T442[T4-4-2 工具注册+分发]
    T442 --> T443[T4-4-3 loop护栏+prompt]
    T441 --> T444[T4-4-4 验证]
    T442 --> T444
    T443 --> T444
```

### 7.2 `builtin_tools` 计数断言需同步更新的位置（T4-4-2 必做，否则 CI 红）

| 测试 | 文件/位置 | 旧值 → 新值 |
|---|---|---|
| `test_builtin_tools_count` | tools.rs ~L908 | `10` → `13` |
| `test_list_tools_empty_mcp_returns_only_builtin` | tools.rs ~L1065 | `10` → `13` |
| `test_list_tools_with_registered_but_not_started_server` | tools.rs ~L1096 | `10` → `13` |
| `test_list_tools_with_feishu_enabled` | tools.rs ~L1258 | `13` → `16` |
| `test_list_tools_with_feishu_disabled` | tools.rs ~L1270 | `10` → `13` |
| `test_list_tools_from_connections_feishu_toggle` | tools.rs ~L1283/1285 | enabled `13`→`16`；disabled `10`→`13` |

> 同时 `loop_runner::tests::test_build_system_prompt_mentions_kb_tools`（L362）需追加对 `delete_kb_note`/`rename_kb_note`/`rename_kb_tag` 的 `prompt.contains(...)` 断言（属 T4-4-3）。

---

## 8. 共享知识（跨文件约定，继承 T4 文档 §8）

1. **工具命名**：C 档统一 `kb_*` 前缀；`delete_kb_note`/`rename_kb_note`/`rename_kb_tag` 与 A/B 档 `search_kb_notes`/`read_kb_note` 同风格。`list_kb_notes_by_tag` 已取消（见 §1.2）。
2. **错误传递**：`dispatch_*` 返回 `Result<String,String>`；成功 = `ToolResult{success:true,data}` JSON，失败 = `Err(String)`。loop_runner 已把 `Err` 包成 `{"error":e}` 回灌 LLM。flowix `FlowixError` 经 `e.to_string()`，io 错误经 `FlowixError::Io` 转。
3. **id 约定**：`delete_kb_note`/`rename_kb_note` 的 `id` 参数经 flowix `resolve_memo` 同时认 **id 或 filename**（与 A/B 档一致）。`rename_kb_tag` 的 `old_tag`/`new_tag` 为路径式 tag 字符串（如 `旅行/泰国`）。
4. **dry_run 预检约定（扩展 T4 §8.4）**：`rename_kb_tag` 的 `dry_run:true` 仅只读扫描返回受影响清单，**不写盘**；`false` 才提交。供 loop_runner/测试先验证再执行。
5. **confirm 护栏约定（新增）**：`delete_kb_note` 必须 `confirm:true` 才真正删除；否则 `dispatch` 直接 `Err`（不调用 impl），物理文件与 index 均不动。
6. **锁顺序铁律**：C 档 impl 全部经 `with_service`（仅持 `state.knowledge` 写锁，内层 `current_index_io`），**不碰 `state.db`**。故 `upsert_sentinel_note` 的 `db`/`knowledge` 跨锁顺序铁律在 C 档**不适用**（无 `db` 访问）。若未来 rename_kb_tag 需写 settings 记录，须遵循该铁律。
7. **默认 notebook**：C 档 impl 固定 `DEFAULT_NOTEBOOK_ID`（单库）。`rename_kb_tag_impl` 向 `move_memo_tag_locked` 传 `Some(DEFAULT_NOTEBOOK_ID)`。
8. **派生字段自动**：`rename_memo`/`move_memo_tag_locked` 内部均 `apply_derived_memo_fields` + index 同步，agent 无需手动触发。
9. **tag 子树语义**：`move_memo_tag_locked` 把 `old_tag` 整棵子树（含 `old_tag` 自身与 `old_tag/*`）前缀替换为 `new_tag/*`；仅 `#tag` 字面量被改写，字面的 `泰国/曼谷`（无 `#`）不动。

---

## 9. 待明确事项 + 风险清单

### 9.1 待明确

- **U-C1**：`delete_kb_note` 是否要 cascade 清理"其它笔记里指向该笔记的 `<note>` 引用节点"？→ 建议 **不 cascade**（引用节点是 Tiptap 序列化文本，flowix 无结构化 memo↔memo 硬链接；删除后残留 `<note>` 仅展示为空引用，由前端容错）。C 档保持最小面。
- **U-C2**：`rename_kb_note` 改名后，其它笔记里 `<note id="旧id">` 引用是否仍有效？→ flowix `rename_memo` 仅改 title→filename，**不改 id**，故 id 引用不受影响（前端按 id patch）。无需额外处理。
- **U-C3**：`rename_kb_tag` 的 `MoveTagReport.affected_ids` 是否要在真实执行后再查一次？→ 不需要：memo id 在 tag 改名前后不变，执行前只读扫描得到的 id 列表 == 执行后受影响 id 列表，复用即可（见 §4.2 实现骨架）。

### 9.2 风险清单

| # | 风险 | 等级 | 缓解 |
|---|---|---|---|
| R-C1 | 误删用户笔记（不可逆） | R1 | `delete_kb_note` 强制 `confirm:true` + system prompt 护栏（仅用户明确要求才调用）；`dispatch` 层拦截未确认调用，impl 根本不被触发 |
| R-C2 | 改名误改 .md 文件名 / 破坏链接 | R1 | `rename_memo` 走 flowix 成熟路径（物理 rename + index 同步 + frontmatter key 保留）；系统提示要求先 `read` 确认目标 |
| R-C3 | `rename_kb_tag` 批量改写多文件中途崩溃留半成品 | R2 | flowix `move_memo_tag_locked` 原子写 + index 同步；下次 `reconcile_with_disk_bidirectional` 自愈（同 T4 R7 论证） |
| R-C4 | `new_tag` 已存在导致冲突 / `old==new` 空转 | R2 | flowix 内部 `normalize_tag_path` + "new 已存在 → AlreadyExists Err"；`old==new` 返回空报告（no-op，非错误）；agent 收到明确错误可重试 |
| R-C5 | 引入回归到 chat/dream/sentinel（loop_runner 是共享循环） | R2 | 改动 additive（新增工具，不改 dispatch 主流程与 A/B 档 5 工具）；T4-4-4 全量回归覆盖 search_kb/feishu/mcp/既有 5 KB 工具 |
| R-C6 | `builtin_tools` 计数断言未同步 → CI 红 | R3 | T4-4-2 必改 §7.2 列出的 6 处断言 |
| R-C7 | `dry_run` 默认 `true` 导致 agent 误以为已提交 | R2 | `MoveTagReport.dry_run` 字段显式回传；system prompt 明确"预览后需 `dry_run:false` 才真正改写"；dispatch 不静默转换 |

---

## 10. 护栏决策（明确结论）

1. **`delete_kb_note` → `confirm: bool`（默认 `false`）**
   - impl/dispatch 层：`confirm != true` 时 `dispatch_delete_kb_note` 直接 `Err("...set confirm:true to actually delete")`，**不调用 `delete_kb_note_impl`**，物理文件与 index 均不动。
   - 理由：删除不可逆，是最高风险操作，须 LLM 显式二次确认（不能是默认行为）。

2. **`rename_kb_note` → 无额外 confirm 参数**
   - 单篇、范围可控（仅影响自身 .md + id 不变 → 引用不破），依赖 system prompt "先 `read` 确认目标" 护栏即可。不引入 `confirm` 以免工具面过度膨胀。

3. **`rename_kb_tag` → `dry_run: bool`（默认 `true`）**
   - `dry_run:true`（默认）：只读扫描返回 `MoveTagReport{dry_run:true, affected_ids, renamed_tags}`，**完全不落盘**。
   - `dry_run:false`：执行真实批量改写。
   - 理由：批量操作风险高且影响面不可见；safe-by-default 让 agent 必须"先预览 → 再提交"，与用户需求"rename_kb_tag 先返回 affected 清单不落盘"一致。

4. **system prompt 措辞（写进 `loop_runner::build_system_prompt` 的「本地 Markdown 知识库笔记」段）**
   - 替换现有 L298「破坏性操作默认不提供…」为：
     > 破坏性操作 `delete_kb_note` / `rename_kb_note` / `rename_kb_tag` **现已提供但不可逆**。仅当用户在对话中明确要求时才调用，且必须先 `read`/`list`/`search` 确认目标与受影响范围：
     > - `delete_kb_note` 必须带 `confirm: true` 才会真正删除；
     > - `rename_kb_tag` 务必先以 `dry_run: true` 预览将被改写的笔记清单与 tag 映射，确认无误后再以 `dry_run: false` 提交。
   - 并在工具列举中补三行：`delete_kb_note`（删除，需 confirm）、`rename_kb_note`（重命名，标题→文件名）、`rename_kb_tag`（按路径式 tag 整棵子树改名，先 dry_run 预览）。

---

## 11. QA 验证要点

### 11.1 C 档破坏性工具正确性

- `delete_kb_note_impl`：
  - `confirm:false`（或缺）经 `dispatch` → 返回 `Err`，磁盘 `.md` 仍在、`read_kb_impl` 仍可读。
  - `confirm:true` → `.md` 物理文件消失（`!path.exists()`）；`read_kb_impl(id)` 返回 `Err(NotFound)`；`DeletedNoteResult.file_removed == true`。
- `rename_kb_note_impl`：
  - 旧 filename `A.md` → 调用后 `read_kb_impl(id).filename == "新标题.md"`（或带冲突后缀）；旧路径不存在；`Memo.tags`/preview 派生刷新。
  - `new_title` 空 → `Err`。
- `rename_kb_tag_impl`：
  - `dry_run:true` → 返回 `dry_run:true` 且**磁盘 `.md` 的 `#old/path` 未被改写**（重读 body 断言未变）；`affected_ids` 非空且正确。
  - `dry_run:false` → 子树所有 memo 的 `tags` 中 `#old/path` 与 `#old/path/x` 全部变为 `#new/path`/`#new/path/x`；`list_kb_impl` 用 `filter=new/path` 可命中；index 同步（再 `read_kb_impl` 看到新 tag）；无半截写（原子）。
  - `old==new` → 返回空报告（no-op，成功非错误）。
  - `new_tag` 已存在 → `Err`（AlreadyExists）。

### 11.2 回归（legacy 路径不受影响，R-C5）

- `search_kb`（业务表 FTS5）、feishu 三工具、`mcp__` 路由：`dispatch` 既有测试全绿；`test_dispatch_legacy_search_kb_isolated_from_markdown_notes` 仍通过（C 档不动两套系统）。
- 既有 5 个 KB 工具（search/read/list/create/edit）行为不变；`builtin_tools()` 计数 = 13（无 feishu）/ 16（feishu 开）；`dispatch` 未知工具仍 `Err("unknown tool")`。
- `cargo test -p personal-os knowledge_core` / `agent::tools` / `agent::loop_runner` 全绿；`cargo build` 无破坏。

### 11.3 命令

```bash
cd src-tauri
cargo test -p personal-os knowledge_core          # 后端 impl（含 C 档）
cargo test -p personal-os agent::tools            # 工具分发（计数断言已更新）
cargo test -p personal-os agent::loop_runner      # 循环/集成（prompt 护栏断言）
cargo build                                       # 全量编译确认无破坏
```
