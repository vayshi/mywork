---
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
execution: code
title: "feat: 借鉴 DeepTutor Phase 1 — Capabilities 工具分组 + SKILL.md 规范对齐 + 工具调用成本追踪"
type: feat
origin: "DeepTutor 借鉴融合开发预期评估（Phase 1：P0 核心借鉴）"
product_contract_source: ce-plan-bootstrap
date: 2026-07-21
sequence: 001
---

# feat: 借鉴 DeepTutor Phase 1 — Capabilities 工具分组 + SKILL.md 规范对齐 + 工具调用成本追踪

## Goal Capsule

借鉴 DeepTutor v1.4.0 的三项 P0 设计理念（Capabilities 插件分组 / SKILL.md frontmatter 规范 / per-call cost tracking），在 personal-os 的 Rust + Tauri 技术栈内原生实现，**不引入任何新 crate 依赖**，全部为现有模块的 additive 扩展。

**核心价值**：
- Agent 工具按 capability 分组，loop_runner 可按对话场景过滤工具子集，减少 LLM 误调用（当前 13 个工具全量暴露）
- SKILL.md frontmatter 与 DeepTutor/nanobot 生态规范对齐，新增 `soul` / `capabilities` / `allowed_tools` 字段，为未来 skill 切换 agent 人格做铺垫
- 每次工具调用与 LLM 调用的 token 成本可观测，写入 SQLite，前端 Settings 可查看累计花费

**技术栈约束**：Rust + Tauri 2.x + SQLite + React/SemiDesign/TypeScript，零新增依赖

## Problem Frame

当前 Personal OS Agent Loop 已有 13 个内置工具（5 业务 + 5 KB + 3 飞书）+ MCP 动态工具，但存在三个借鉴空间：

1. **工具无差别暴露**：[agent/tools.rs](file:///f:/mywork/personal-os/src-tauri/src/agent/tools.rs) `builtin_tools()` 返回的 13 个 ToolSpec 全量塞给 LLM，破坏性工具（`delete_kb_note` / `rename_kb_tag`）与只读工具（`search_kb` / `list_projects`）混在一起，LLM 可能在不该调用破坏性工具的场景下尝试调用
2. **SKILL.md frontmatter 字段单薄**：[fs.rs](file:///f:/mywork/personal-os/src-tauri/src/fs.rs) `parse_frontmatter_internal` 仅解析通用字段（title/tags/excerpt），缺少 DeepTutor 规范的 `soul`（人格描述）/ `capabilities`（capability 白名单）/ `allowed_tools`（工具白名单）字段，无法支撑"切换 skill 即切换 agent 行为"的范式
3. **成本不可观测**：[adapter/rllm_provider.rs](file:///f:/mywork/personal-os/src-tauri/src/adapter/rllm_provider.rs) `chat()` 返回 `(String, Vec<ToolCall>)`，丢弃了 rllm 流式 chunk 中可能携带的 usage 信息；[agent/tools.rs](file:///f:/mywork/personal-os/src-tauri/src/agent/tools.rs) `dispatch()` 返回 `Result<String, String>`，无工具执行耗时/成功率的统计入口

DeepTutor 在这三个方面有成熟设计（Capabilities 插件模型 / SKILL.md 完整规范 / 统一设置面板的 per-call cost tracking），但技术栈不兼容（Python vs Rust）。本计划借鉴设计理念，在 Rust 端原生实现等价能力。

## Requirements

- **R1** ToolSpec 增加 `capability` 字段：声明每个工具所属的能力分组（`chat` / `research` / `destructive` / `communication` / `mcp`）
- **R2** Agent Loop 按场景过滤工具子集：根据 user_msg 语义或显式 capability 参数，仅向 LLM 暴露相关工具子集
- **R3** SKILL.md frontmatter 解析扩展：新增 `soul` / `capabilities` / `allowed_tools` 三个可选字段，向后兼容
- **R4** Skill 模型扩展：`Skill` 结构与 skills 表新增字段持久化，前端可编辑
- **R5** RllmProvider 返回 usage：`chat()` 返回值新增 `Option<Usage>`（`tokens_in` / `tokens_out` / `model`）
- **R6** 工具调用耗时与成功状态追踪：`dispatch()` 返回 `ToolResult` 包含 `duration_ms` / `success`，与 LLM usage 一并写入 `tool_calls_log` 新表
- **R7** 成本累计查询：新增 Tauri 命令 `get_cost_summary`，返回今日/本周/本月的 token 数与估算 USD
- **R8** 前端 Settings 新增"成本与调用"面板：展示累计 token / 估算花费 / 工具调用 Top N

## Key Technical Decisions

### KTD1: capability 字段加在 ToolSpec 而非 dispatch 层

**决策**：在 [agent/types.rs](file:///f:/mywork/personal-os/src-tauri/src/agent/types.rs) `ToolSpec` 结构新增 `capability: String` 字段，而非在 `dispatch()` 路由层做判断。

**理由**：
- ToolSpec 是 LLM 工具声明的单一来源，capability 跟随工具定义走（DRY）
- loop_runner 在调用 `provider.chat()` 前按 capability 过滤 tools 切片，dispatch 层无需感知
- MCP 工具统一归为 `mcp` capability，无需在 MCP 注册时额外配置

**风险**：现有 `builtin_tools()` 的 13 个 ToolSpec 字面量需全部补齐 capability 字段，机械改动量大但风险低。

### KTD2: capability 过滤采用"显式 + 启发式"双轨

**决策**：
- **显式**：user_msg 以 `/research ` / `/chat ` / `/destructive ` 等前缀开头时，强制切到对应 capability 子集
- **启发式**：无前缀时，默认暴露 `chat` + `research`（只读工具），破坏性工具仅在用户消息含"删除/重命名/改名"等关键词时动态加入

**理由**：
- 显式前缀给用户精确控制权（对齐 DeepTutor 的 `/solve` `/quiz` 命令式入口理念）
- 启发式保证默认场景下破坏性工具不可见，降低 LLM 误调用风险
- 实现简单：在 loop_runner 构造 tools_spec 前做一次 filter，不引入新模块

**风险**：启发式关键词匹配可能漏判（如"帮我清理一下旧笔记"未命中"删除"）。缓解：system prompt 明确告知 LLM "如需破坏性操作请明确说明"，让 LLM 主动追问而非静默失败。

### KTD3: SKILL.md 新字段全部可选，向后兼容

**决策**：[fs.rs](file:///f:/mywork/personal-os/src-tauri/src/fs.rs) `parse_frontmatter_internal` 不改原有解析逻辑，仅在 [commands/skills.rs](file:///f:/mywork/personal-os/src-tauri/src/commands/skills.rs) `Skill` 结构新增三个 `Option<String>` / `Vec<String>` 字段，serde 默认值兜底。

**理由**：
- 现有 SKILL.md 文件无需改动（符合你的"只修改必要的文件"约束）
- skills 表新增字段用 `ALTER TABLE ADD COLUMN ... DEFAULT NULL`，非空表迁移安全（符合你的 SQLite 迁移铁律）
- 前端 SkillsModule 渲染时 `soul?.trim()` 等可选链处理，空值不显示

**风险**：旧 skill 不带新字段时，"切换 skill 切换 agent 人格"的完整体验无法生效。可接受——Phase 1 只做字段持久化，人格切换逻辑延后到 Phase 2。

### KTD4: 不引入新 crate，usage 从 rllm StreamChunk 提取

**决策**：不引入 `tiktoken-rs` 或类似 token 计数库，usage 信息直接从 rllm 流式响应的最后一个 chunk 提取（OpenAI/Anthropic 流式协议均会在 final chunk 携带 `usage` 字段）。

**理由**：
- 你已记录"不引入额外依赖"的硬约束
- rllm 的 `StreamChunk` 枚举已暴露 text/tool_call_delta，只需扩展一个 `Usage` 变体或从 text chunk 解析
- 即使部分 Provider 不返回 usage，降级为 `None` 即可，不阻塞主流程

**风险**：rllm 当前 `StreamChunk` 可能未暴露 usage 字段。缓解：先 grep rllm 源码确认，若未暴露则在 [adapter/rllm_provider.rs](file:///f:/mywork/personal-os/src-tauri/src/adapter/rllm_provider.rs) 的 `chat()` 末尾用本地估算（字符数 / 4 粗估）作为 fallback，标注 `estimated: true`。

### KTD5: 新建 tool_calls_log 表而非复用 learnings

**决策**：成本与调用日志写入新建的 `tool_calls_log` 表，不复用 learnings 表。

**理由**：
- learnings 表语义是"用户学到的知识"，写入工具调用日志会污染 Memory 模块展示
- `tool_calls_log` 结构简单（id/timestamp/tool_name/capability/success/duration_ms/tokens_in/tokens_out/model/error_msg），独立查询不影响现有 FTS5 索引
- Dream 引擎未来可读取 `tool_calls_log` 做行为模式分析，与 learnings 形成"行为日志 + 知识沉淀"双层结构

**风险**：新建表增加 schema 复杂度。缓解：表结构极简（9 字段），无 FTS5 索引，迁移脚本 5 行 SQL。

### KTD6: 成本估算 USD 使用配置化单价表

**决策**：在 settings 表新增 `model_pricing_config` key，存储 `{"gpt-4o": {"in": 2.5, "out": 10}, "claude-3-5-sonnet": {"in": 3, "out": 15}}` 形式的单价表（USD per 1M tokens），`get_cost_summary` 命令读取该表估算 USD。

**理由**：
- 单价随厂商调整，硬编码会很快过时
- 用户可自定义单价（如使用代理折扣价）
- 默认空表时仅展示 token 数，不展示 USD（降级优雅）

**风险**：用户需手动维护单价表。缓解：前端 Settings 提供"重置为默认单价"按钮（硬编码一份 2026-07 主流模型默认值作为 fallback）。

## Implementation Units

### U1. ToolSpec 增加 capability 字段 + builtin_tools 补齐

**Goal**: 为 13 个内置 ToolSpec 补齐 capability 字段，建立 5 类 capability 分类。

**Requirements**: R1

**Dependencies**: 无

**Files**:
- Modify: `src-tauri/src/agent/types.rs` — `ToolSpec` 新增 `capability: String` 字段
- Modify: `src-tauri/src/agent/tools.rs` — 13 个内置 ToolSpec 补齐 capability；MCP 工具统一标 `mcp`
- Test: `src-tauri/src/agent/tools.rs` — 断言每个 builtin tool 的 capability 非空且属于合法枚举

**Approach**:
1. 在 [agent/types.rs](file:///f:/mywork/personal-os/src-tauri/src/agent/types.rs) `ToolSpec` 新增 `pub capability: String` 字段
2. 定义 capability 常量（避免魔法字符串）：
   ```rust
   pub mod capability {
       pub const CHAT: &str = "chat";           // 只读业务查询（search_kb/list_projects/list_skills/list_tasks/list_recent_decisions）
       pub const RESEARCH: &str = "research";   // 只读 KB 笔记（search_kb_notes/read_kb_note/list_kb_notes）
       pub const DESTRUCTIVE: &str = "destructive"; // 破坏性 KB 操作（create/edit/delete/rename_kb_*）
       pub const COMMUNICATION: &str = "communication"; // 飞书工具（feishu_*）
       pub const MCP: &str = "mcp";             // MCP 动态工具
   }
   ```
3. 在 [agent/tools.rs](file:///f:/mywork/personal-os/src-tauri/src/agent/tools.rs) `builtin_tools()` 的 13 个 ToolSpec 字面量逐一补齐 `capability` 字段
4. MCP 工具注册处（`list_tools_from_connections`）统一标 `capability = "mcp"`
5. 现有测试 `test_builtin_tools_count` 等需更新（ToolSpec 新增字段后字面量构造断言不变，但若用 `..Default::default()` 模式需调整）

**capability 分配清单**：

| 工具名 | capability | 理由 |
|---|---|---|
| `search_kb` | chat | 业务表只读 |
| `list_projects` | chat | 业务表只读 |
| `list_skills` | chat | 业务表只读 |
| `list_tasks` | chat | 业务表只读 |
| `list_recent_decisions` | chat | 业务表只读 |
| `search_kb_notes` | research | Markdown 笔记只读 |
| `read_kb_note` | research | Markdown 笔记只读 |
| `list_kb_notes` | research | Markdown 笔记只读 |
| `create_kb_note` | destructive | 写入 |
| `edit_kb_note` | destructive | 修改 |
| `delete_kb_note` | destructive | 不可逆删除 |
| `rename_kb_note` | destructive | 改文件名 |
| `rename_kb_tag` | destructive | 批量改写 |
| `feishu_send_message` | communication | 外发消息 |
| `feishu_list_approvals` | communication | 只读但属外发场景 |
| `feishu_read_doc` | communication | 只读但属外发场景 |
| `mcp__*` | mcp | 动态注册 |

**Patterns to follow**:
- [agent/types.rs](file:///f:/mywork/personal-os/src-tauri/src/agent/types.rs) 现有 `ToolSpec` 字段添加模式（`tool_name` 字段历史新增先例）
- [agent/tools.rs](file:///f:/mywork/personal-os/src-tauri/src/agent/tools.rs) `FEISHU_CONFIG_KEY` 常量定义模式

**Test scenarios**:
- Happy path: `builtin_tools()` 返回 13 个 ToolSpec，每个 `capability` 字段非空且属于 5 类合法值
- Happy path: `list_tools_from_connections` 返回的 MCP 工具 `capability == "mcp"`
- Regression: `test_builtin_tools_count` 仍为 13（字段新增不改变工具数量）
- Regression: `dispatch()` 未知工具仍返回 `Err("unknown tool")`

**Verification**: `cargo test -p personal-os agent::tools` 全绿，`cargo build` 0 error 0 warning。

---

### U2. Agent Loop 按 capability 过滤工具子集

**Goal**: loop_runner 在构造 tools_spec 前按 user_msg 语义过滤工具，破坏性工具默认不暴露。

**Requirements**: R2

**Dependencies**: U1

**Files**:
- Modify: `src-tauri/src/agent/loop_runner.rs` — 新增 `filter_tools_by_capability` 函数；`run_agent_loop` 调用处接入
- Modify: `src-tauri/src/agent/tools.rs` — `list_tools_from_connections` 签名不变，过滤在 loop_runner 侧做（DRY：不在 tools.rs 重复过滤逻辑）
- Test: `src-tauri/src/agent/loop_runner.rs` — `filter_tools_by_capability` 单元测试

**Approach**:
1. 在 [agent/loop_runner.rs](file:///f:/mywork/personal-os/src-tauri/src/agent/loop_runner.rs) 新增函数：
   ```rust
   /// 按 capability 过滤工具子集。
   ///
   /// 规则：
   /// - `/research` 前缀 → 仅 research + chat
   /// - `/destructive` 前缀 → 全部（含 destructive）
   /// - `/communication` 前缀 → chat + communication
   /// - 无前缀（默认）→ chat + research + communication（剔除 destructive）
   /// - 启发式：user_msg 含"删除/重命名/改名/清理"等关键词 → 追加 destructive
   fn filter_tools_by_capability(tools: &[ToolSpec], user_msg: &str) -> Vec<ToolSpec>
   ```
2. 在 `run_agent_loop` 构造 `tools_spec` 后、传入 `provider.chat()` 前调用过滤
3. system prompt 增加一段说明："破坏性工具（delete/rename_kb_*）默认不暴露，如需调用请在消息中明确说明删除/重命名意图，或使用 `/destructive` 前缀"
4. 在 `build_system_prompt` 末尾追加 capability 说明段（不动现有 KB 工具说明段，additive）

**启发式关键词清单**（保守、可配置）：
```rust
const DESTRUCTIVE_KEYWORDS: &[&str] = &[
    "删除", "移除", "清空", "清理", "重命名", "改名", "修改笔记", "批量改",
    "delete", "remove", "rename", "clear",
];
```

**Patterns to follow**:
- [agent/loop_runner.rs](file:///f:/mywork/personal-os/src-tauri/src/agent/loop_runner.rs) `build_system_prompt` 现有段式拼装模式
- [agent/tools.rs](file:///f:/mywork/personal-os/src-tauri/src/agent/tools.rs) `feishu_tools()` 按需注册模式

**Test scenarios**:
- Happy path: `filter_tools_by_capability(&tools, "列出所有项目")` 返回 chat + research + communication，不含 destructive
- Happy path: `filter_tools_by_capability(&tools, "/destructive 删除笔记 X")` 返回全部工具
- Happy path: `filter_tools_by_capability(&tools, "帮我删除旧笔记")` 启发式命中"删除"，返回含 destructive
- Edge case: `filter_tools_by_capability(&tools, "hello")` 无前缀无关键词，返回 chat + research + communication
- Edge case: 空工具列表输入 → 空输出
- Regression: `test_build_system_prompt_*` 现有断言仍通过（新增段不影响现有断言）

**Verification**: `cargo test -p personal-os agent::loop_runner` 全绿；手动测试对话"列出项目"不暴露 delete_kb_note。

---

### U3. SKILL.md frontmatter 字段扩展 + skills 表迁移

**Goal**: 解析并持久化 DeepTutor 规范的 `soul` / `capabilities` / `allowed_tools` 三个 frontmatter 字段。

**Requirements**: R3, R4

**Dependencies**: 无

**Files**:
- Modify: `src-tauri/src/db.rs` — `ensure_skills_schema` 新增 3 列 ALTER TABLE（DEFAULT NULL）
- Modify: `src-tauri/src/commands/skills.rs` — `Skill` 结构新增 3 字段；`get_skills` / `upsert_skill` SQL 同步；新增 `parse_skill_extended_fields` 辅助函数
- Modify: `src-tauri/src/fs.rs` — `parse_frontmatter_internal` 不改（已返回 JSON，调用方按需取字段）
- Modify: `src/types/index.ts` — `Skill` 类型新增 3 可选字段
- Modify: `src/modules/skills/SkillsModule.tsx` — 详情面板展示新字段（可选，空值不显示）
- Test: `src-tauri/src/commands/skills.rs` — frontmatter 解析单元测试

**Approach**:
1. **DB 迁移**（[db.rs](file:///f:/mywork/personal-os/src-tauri/src/db.rs) `ensure_skills_schema`）：
   ```sql
   ALTER TABLE skills ADD COLUMN soul TEXT DEFAULT NULL;
   ALTER TABLE skills ADD COLUMN capabilities TEXT DEFAULT NULL;   -- JSON 数组字符串，如 ["chat","research"]
   ALTER TABLE skills ADD COLUMN allowed_tools TEXT DEFAULT NULL;  -- JSON 数组字符串，如 ["search_kb_notes"]
   ```
   迁移用 `try_execute_ignore_duplicate_column` 模式（你已有先例），符合非空表 DEFAULT 铁律。
2. **Skill 结构扩展**（[commands/skills.rs](file:///f:/mywork/personal-os/src-tauri/src/commands/skills.rs)）：
   ```rust
   #[derive(Debug, Clone, Serialize, Deserialize)]
   pub struct Skill {
       // ... 现有字段 ...
       #[serde(default)]
       pub soul: Option<String>,
       #[serde(default)]
       pub capabilities: Option<Vec<String>>,    // 反序列化时解析 JSON 字符串
       #[serde(default)]
       pub allowed_tools: Option<Vec<String>>,
   }
   ```
3. **SQL 读写同步**：`get_skills` SELECT 新增 3 列；`upsert_skill` INSERT/UPDATE 新增 3 列（前端传入 JSON 字符串，后端原样存储；读取时反序列化为 `Vec<String>`）
4. **frontmatter 解析**：在 `upsert_skill` 调用前，若 `file_path` 非空，读取文件并调用 `parse_frontmatter_internal` 提取 `soul`/`capabilities`/`allowed_tools` 字段自动填充（若用户未显式传入）。新增辅助函数 `parse_skill_extended_fields(file_path: &str) -> (Option<String>, Option<Vec<String>>, Option<Vec<String>>)`
5. **前端类型与展示**：[src/types/index.ts](file:///f:/mywork/personal-os/src/types/index.ts) `Skill` 接口新增 3 可选字段；[SkillsModule.tsx](file:///f:/mywork/personal-os/src/modules/skills/SkillsModule.tsx) 详情面板用 `skill.soul?.trim()` 可选链渲染，空值不显示该段

**字段语义**（对齐 DeepTutor 规范）：
- `soul`：人格描述字符串（如"你是严谨的技术顾问，回答以代码和数据为主"）
- `capabilities`：capability 白名单数组（如 `["chat", "research"]`，切换该 skill 时仅暴露这些 capability 的工具）
- `allowed_tools`：工具名白名单数组（如 `["search_kb_notes", "read_kb_note"]`，精确到工具名）

**Patterns to follow**:
- [db.rs](file:///f:/mywork/personal-os/src-tauri/src/db.rs) `ensure_skills_schema` 现有 ALTER TABLE 迁移模式
- [commands/skills.rs](file:///f:/mywork/personal-os/src-tauri/src/commands/skills.rs) `upsert_skill` 现有字段读写模式
- [fs.rs](file:///f:/mywork/personal-os/src-tauri/src/fs.rs) `parse_frontmatter_internal` 返回 JSON 字符串模式

**Test scenarios**:
- Happy path: SKILL.md 含 `soul: "技术顾问"` / `capabilities: [chat, research]` / `allowed_tools: [search_kb_notes]`，upsert_skill 后数据库 3 字段非空
- Happy path: 旧 SKILL.md 不含新字段，upsert_skill 后 3 字段为 NULL，前端不显示
- Edge case: capabilities 字段格式非法（非 JSON 数组），解析失败时 fallback 为 NULL + 记录 warning 日志
- Edge case: allowed_tools 含不存在的工具名（如 `foo_bar`），仍原样存储（不校验合法性，运行时由 dispatch 报错）
- Regression: 现有 `test_get_skills_*` / `test_upsert_skill_*` 断言仍通过（新字段 NULL 不影响旧字段读取）

**Verification**: `cargo test -p personal-os commands::skills` 全绿；前端旧 skill 列表渲染无变化。

---

### U4. RllmProvider 返回 usage + tool_calls_log 表

**Goal**: 提取 LLM 调用的 token usage，与工具调用耗时一并写入 `tool_calls_log` 表。

**Requirements**: R5, R6

**Dependencies**: U1（capability 字段用于日志记录）

**Files**:
- Modify: `src-tauri/src/agent/types.rs` — 新增 `Usage` 结构
- Modify: `src-tauri/src/adapter/rllm_provider.rs` — `chat()` 返回值改为 `(String, Vec<ToolCall>, Option<Usage>)`
- Modify: `src-tauri/src/db.rs` — 新建 `tool_calls_log` 表（init_database 追加 CREATE TABLE）
- Modify: `src-tauri/src/agent/loop_runner.rs` — 每轮 LLM 调用后 + 每次工具 dispatch 后写入 `tool_calls_log`
- Modify: `src-tauri/src/agent/tools.rs` — `dispatch()` 返回值改为 `Result<ToolResult, String>`（含 duration_ms）
- Test: `src-tauri/src/agent/loop_runner.rs` — usage 提取与日志写入测试

**Approach**:
1. **Usage 结构**（[agent/types.rs](file:///f:/mywork/personal-os/src-tauri/src/agent/types.rs)）：
   ```rust
   #[derive(Debug, Clone, Serialize, Deserialize, Default)]
   pub struct Usage {
       pub tokens_in: u64,
       pub tokens_out: u64,
       pub model: String,
       pub estimated: bool,  // true 表示本地估算 fallback
   }
   ```
2. **RllmProvider.chat() 改造**（[adapter/rllm_provider.rs](file:///f:/mywork/personal-os/src-tauri/src/adapter/rllm_provider.rs)）：
   - 先 grep rllm 源码确认 `StreamChunk` 是否暴露 usage；若暴露，在流式循环末尾提取
   - 若 rllm 未暴露，fallback 用 `final_text.chars() / 4` 估算 `tokens_out`，`messages total chars / 4` 估算 `tokens_in`，`estimated = true`
   - 返回值签名改为 `Result<(String, Vec<ToolCall>, Option<Usage>), String>`
3. **tool_calls_log 表**（[db.rs](file:///f:/mywork/personal-os/src-tauri/src/db.rs) `init_database`）：
   ```sql
   CREATE TABLE IF NOT EXISTS tool_calls_log (
       id INTEGER PRIMARY KEY AUTOINCREMENT,
       timestamp TEXT NOT NULL,            -- ISO 8601
       kind TEXT NOT NULL,                 -- 'llm' | 'tool'
       tool_name TEXT,                     -- kind='tool' 时填工具名；kind='llm' 时 NULL
       capability TEXT,                    -- 工具 capability；llm 调用时 NULL
       success INTEGER NOT NULL,           -- 0/1
       duration_ms INTEGER NOT NULL,
       tokens_in INTEGER,                  -- 仅 kind='llm' 有值
       tokens_out INTEGER,                 -- 仅 kind='llm' 有值
       model TEXT,                         -- 仅 kind='llm' 有值
       estimated INTEGER,                  -- 0/1，是否估算
       error_msg TEXT,
       session_id TEXT                     -- 对话 session id（可选，从 chat_messages 关联）
   );
   CREATE INDEX IF NOT EXISTS idx_tool_calls_log_timestamp ON tool_calls_log(timestamp);
   CREATE INDEX IF NOT EXISTS idx_tool_calls_log_tool_name ON tool_calls_log(tool_name);
   ```
4. **loop_runner 写入逻辑**：
   - LLM 调用后：`insert_tool_call_log(kind='llm', tokens_in=usage.tokens_in, ...)`
   - 工具 dispatch 后：`insert_tool_call_log(kind='tool', tool_name=call.name, capability=..., success=..., duration_ms=...)`
   - 用 `std::time::Instant::now()` 在 dispatch 前后取差值得 duration_ms
5. **dispatch 返回值改造**（[agent/tools.rs](file:///f:/mywork/personal-os/src-tauri/src/agent/tools.rs)）：
   - 定义 `pub struct ToolResult { pub content: String, pub duration_ms: u64, pub success: bool }`
   - `dispatch()` 返回 `Result<ToolResult, String>`；loop_runner 用 `result.content` 塞回 messages，`result.duration_ms` + `result.success` 写日志
   - 现有 `dispatch_*` 函数内部需在入口取 `Instant::now()`，出口算 elapsed，包成 `ToolResult` 返回

**Patterns to follow**:
- [db.rs](file:///f:/mywork/personal-os/src-tauri/src/db.rs) `init_database` 现有 CREATE TABLE + CREATE INDEX 模式
- [agent/loop_runner.rs](file:///f:/mywork/personal-os/src-tauri/src/agent/loop_runner.rs) `emit_text` 的 `Instant` 计时模式（若已有）
- [commands/chat.rs](file:///f:/mywork/personal-os/src-tauri/src/commands/chat.rs) `save_messages` 的批量写入模式

**Test scenarios**:
- Happy path: LLM 调用成功，`tool_calls_log` 新增一条 `kind='llm'` 记录，tokens_in/out > 0
- Happy path: 工具调用成功，`tool_calls_log` 新增一条 `kind='tool'` 记录，duration_ms > 0，success=1
- Happy path: 工具调用失败（dispatch 返回 Err），`tool_calls_log` 新增一条 `kind='tool'` 记录，success=0，error_msg 非空
- Edge case: rllm 未返回 usage，fallback 估算 `estimated=1`，tokens_in/out 仍 > 0
- Regression: `test_dispatch_*` 现有测试需更新断言（返回值从 `String` 改为 `ToolResult`）
- Regression: `cargo test -p personal-os agent::loop_runner` 现有测试全绿

**Verification**: `cargo test -p personal-os agent` 全绿；手动对话后查询 `SELECT * FROM tool_calls_log ORDER BY id DESC LIMIT 10` 有记录。

---

### U5. 成本累计查询命令 + 前端面板

**Goal**: 暴露 Tauri 命令查询累计成本，前端 Settings 新增"成本与调用"面板。

**Requirements**: R7, R8

**Dependencies**: U4（tool_calls_log 表已建）

**Files**:
- Modify: `src-tauri/src/commands/system.rs` — 新增 `get_cost_summary` / `get_tool_call_stats` / `get_model_pricing_config` / `set_model_pricing_config` 命令
- Modify: `src-tauri/src/lib.rs` — 注册 4 个新命令
- Modify: `src/services/tauri.ts` — 新增 4 个命令调用函数
- Modify: `src/types/index.ts` — 新增 `CostSummary` / `ToolCallStat` / `ModelPricing` 类型
- Modify: `src/modules/settings/SettingsModule.tsx` — 新增"成本与调用"面板
- Test: `src-tauri/src/commands/system.rs` — `get_cost_summary` 单元测试

**Approach**:
1. **后端命令**（[commands/system.rs](file:///f:/mywork/personal-os/src-tauri/src/commands/system.rs)）：
   - `get_cost_summary(period: String)` → `CostSummary { tokens_in, tokens_out, estimated_cost_usd, call_count, by_model: Vec<ModelBreakdown> }`
     - period: `"today"` / `"week"` / `"month"` / `"all"`
     - SQL: `SELECT model, SUM(tokens_in), SUM(tokens_out), COUNT(*) FROM tool_calls_log WHERE kind='llm' AND timestamp >= ? GROUP BY model`
     - USD 估算: 读取 `model_pricing_config` settings，按 model 查单价表计算
   - `get_tool_call_stats(period: String)` → `Vec<ToolCallStat { tool_name, capability, success_count, failure_count, avg_duration_ms }>`
     - SQL: `SELECT tool_name, capability, SUM(success), COUNT(*) - SUM(success), AVG(duration_ms) FROM tool_calls_log WHERE kind='tool' AND timestamp >= ? GROUP BY tool_name`
   - `get_model_pricing_config()` → `HashMap<String, ModelPricing>`（读 settings 表 `model_pricing_config` key）
   - `set_model_pricing_config(config: String)` → `()`（写 settings 表）
2. **默认单价表**（首次调用 `get_model_pricing_config` 时若 settings 为空，返回硬编码默认值并写入）：
   ```rust
   fn default_pricing() -> HashMap<String, ModelPricing> {
       let mut m = HashMap::new();
       m.insert("gpt-4o".into(), ModelPricing { in_per_m: 2.5, out_per_m: 10.0 });
       m.insert("gpt-4o-mini".into(), ModelPricing { in_per_m: 0.15, out_per_m: 0.6 });
       m.insert("claude-3-5-sonnet".into(), ModelPricing { in_per_m: 3.0, out_per_m: 15.0 });
       m.insert("claude-3-5-haiku".into(), ModelPricing { in_per_m: 0.8, out_per_m: 4.0 });
       m.insert("gemini-2.0-flash".into(), ModelPricing { in_per_m: 0.1, out_per_m: 0.4 });
       m
   }
   ```
3. **前端类型**（[src/types/index.ts](file:///f:/mywork/personal-os/src/types/index.ts)）：
   ```typescript
   export interface CostSummary {
     tokens_in: number;
     tokens_out: number;
     estimated_cost_usd: number;
     call_count: number;
     by_model: ModelBreakdown[];
   }
   export interface ModelBreakdown {
     model: string;
     tokens_in: number;
     tokens_out: number;
     call_count: number;
     cost_usd: number;
   }
   export interface ToolCallStat {
     tool_name: string;
     capability: string;
     success_count: number;
     failure_count: number;
     avg_duration_ms: number;
   }
   export interface ModelPricing {
     in_per_m: number;
     out_per_m: number;
   }
   ```
4. **前端面板**（[SettingsModule.tsx](file:///f:/mywork/personal-os/src/modules/settings/SettingsModule.tsx)）：
   - 新增 Tab "成本与调用"
   - 顶部：period 切换（今日/本周/本月/全部）+ 总 token 数 + 估算 USD 大数字展示
   - 中部：by_model 表格（模型 / tokens_in / tokens_out / 调用次数 / 估算 USD）
   - 底部：tool_call_stats 表格（工具名 / capability / 成功/失败次数 / 平均耗时）
   - 右上角："编辑单价表"按钮 → 弹出 Modal 编辑 ModelPricing JSON
5. **Tauri 命令注册**（[lib.rs](file:///f:/mywork/personal-os/src-tauri/src/lib.rs) `generate_handler!`）追加 4 个命令

**Patterns to follow**:
- [commands/system.rs](file:///f:/mywork/personal-os/src-tauri/src/commands/system.rs) `get_provider_config` / `set_provider_config` 现有 settings 读写模式
- [modules/settings/](file:///f:/mywork/personal-os/src/modules/settings/) 现有 Tab 面板模式
- [services/tauri.ts](file:///f:/mywork/personal-os/src/services/tauri.ts) `safeInvoke` 模式

**Test scenarios**:
- Happy path: `tool_calls_log` 有 10 条 LLM 记录（gpt-4o 5 条 + claude-3-5-sonnet 5 条），`get_cost_summary("all")` 返回 by_model.len()==2，估算 USD > 0
- Happy path: `get_tool_call_stats("all")` 返回按 tool_name 分组的统计，含 success_count / failure_count / avg_duration_ms
- Edge case: `tool_calls_log` 为空，`get_cost_summary("all")` 返回全 0，by_model 为空数组
- Edge case: `model_pricing_config` settings 为空，`get_model_pricing_config` 返回默认单价表并写入 settings
- Happy path: `set_model_pricing_config` 写入自定义单价，`get_cost_summary` 立即按新单价估算
- Frontend: 面板渲染今日成本为 0 时显示"暂无调用"，不报错

**Verification**: `cargo test -p personal-os commands::system` 全绿；前端 Settings 面板可切换 period 并看到数据。

---

## Verification Contract

| 需求 | 验证方式 | 通过标准 |
|------|----------|----------|
| R1 ToolSpec capability | U1 单元测试 | 13 个 builtin tool + MCP 工具均有合法 capability |
| R2 工具子集过滤 | U2 单元测试 + 手动对话 | 默认场景不暴露 destructive；`/destructive` 前缀全暴露 |
| R3 SKILL.md 字段扩展 | U3 单元测试 | 含新字段的 SKILL.md 解析成功；旧 SKILL.md 不报错 |
| R4 Skill 模型持久化 | U3 单元测试 + 前端渲染 | skills 表新字段读写正常；前端空值不显示 |
| R5 RllmProvider usage | U4 单元测试 | chat() 返回 Option<Usage>；rllm 未返回时 fallback 估算 |
| R6 工具调用日志 | U4 单元测试 + SQL 查询 | LLM 与 tool 调用均写入 tool_calls_log |
| R7 成本查询命令 | U5 单元测试 | get_cost_summary 返回正确聚合数据 |
| R8 前端成本面板 | U5 前端测试 | 面板可切换 period，展示 token 与 USD |

## Definition of Done

- [ ] U1-U5 全部实现，单元测试通过
- [ ] `cargo test --lib` 全部通过（新增测试 + 现有测试不回归）
- [ ] `cargo build --release` 0 error 0 warning
- [ ] `npx vitest run` 全部通过
- [ ] `npx tauri build --no-bundle` 成功生成可执行文件（不破坏单文件分发）
- [ ] 手动验证：默认对话不暴露 delete_kb_note；`/destructive 删除笔记 X` 可触发
- [ ] 手动验证：含 `soul: "技术顾问"` 的 SKILL.md 解析后 skills 表 soul 字段非空
- [ ] 手动验证：对话后 `SELECT * FROM tool_calls_log ORDER BY id DESC LIMIT 10` 有记录
- [ ] 手动验证：前端 Settings "成本与调用"面板可展示今日 token 数与估算 USD

## Scope Boundaries

### In Scope
- ToolSpec capability 字段 + 5 类分类
- Agent Loop capability 过滤（显式前缀 + 启发式关键词）
- SKILL.md frontmatter 三个新字段解析与持久化
- RllmProvider usage 提取（含 fallback 估算）
- tool_calls_log 新表与写入
- 成本累计查询 4 个 Tauri 命令
- 前端 Settings "成本与调用"面板

### Deferred for Later
- **Phase 2**：skill 切换 agent 人格（读取 soul/capabilities/allowed_tools 实际生效到 loop_runner）
- **Phase 2**：三层记忆 L1/L2/L3（依赖 nanobot 融合 U5-U6 Dream 完成）
- **Phase 2**：Memory Workbench 可视化（依赖 L1/L2/L3）
- **Phase 3**：Co-Writer 选区改写
- **Phase 3**：composable tools 移植（github_query / web_search）
- OpenAI 兼容 API 对外暴露
- 子代理（subagents）
- 图像生成工具
- RAG / Book Engine（走 HTTP 桥接，不在本计划范围）

### Outside This Product's Identity
- 不引入 Python 子进程（保持纯 Rust + Tauri）
- 不引入新 crate 依赖（零新增 dependency）
- 不直接融合 DeepTutor 代码（仅借鉴设计理念）
- 不做路由库 / CSS 框架 / UI 组件库引入（遵守现有硬约束）
- 不重构现有 `dispatch()` 路由逻辑（additive 改动，仅扩展返回值类型）

## Risks & Dependencies

| 风险 | 等级 | 影响 | 缓解 |
|---|---|---|---|
| RllmProvider usage 提取依赖 rllm 暴露 StreamChunk::Usage | R2 | U4 可能需 fallback 估算 | 先 grep rllm 源码确认；未暴露时用字符数/4 估算并标 `estimated=true` |
| ToolSpec 新增字段导致现有 `ToolSpec { name, description, parameters }` 字面量构造全部报错 | R3 | U1 改动量大但机械 | 用 `..Default::default()` 或逐一补字段；types.rs 加 `impl Default for ToolSpec` |
| capability 启发式关键词漏判导致破坏性工具不暴露 | R2 | 用户需重试 | system prompt 明确"如需删除/重命名请明确说明"；支持 `/destructive` 显式前缀 |
| skills 表 ALTER TABLE 在旧库失败 | R3 | 迁移阻塞启动 | 用 `try_execute_ignore_duplicate_column` 模式（你已有先例），重复迁移 no-op |
| tool_calls_log 表膨胀（每次对话 5-10 条记录） | R2 | 半年后表 size 可观 | 新增 `cleanup_old_logs` 命令（Phase 2）；本期文档建议用户定期 `DELETE WHERE timestamp < date('now', '-90 days')` |
| 前端成本面板 USD 估算不准（单价表过时） | R3 | 用户困惑 | 面板标注"估算"字样；提供"重置为默认单价"按钮 |
| dispatch 返回值从 `String` 改为 `ToolResult` 破坏现有测试 | R2 | U4 测试改动量大 | 逐一更新 `test_dispatch_*` 断言（用 `result.content` 替代 `result`）；改动机械 |
| capability 字段语义与未来 Phase 2 skill 人格切换冲突 | R3 | Phase 2 可能需重构 | Phase 1 仅做字段持久化，不做行为生效；Phase 2 设计时再评估是否需调整 capability 枚举 |

## Dependencies

- **零新增 crate 依赖**
- `rusqlite`（已有，tool_calls_log 表创建复用）
- `serde` / `serde_json`（已有，Usage / ToolResult 序列化复用）
- `tokio`（已有，loop_runner 异步复用）
- `rllm`（已有，usage 提取依赖其 StreamChunk 暴露情况，未暴露时 fallback）

## Sources & Research

- DeepTutor v1.4.0 README：https://github.com/HKUDS/DeepTutor
- DeepTutor SKILL.md 规范：https://github.com/HKUDS/DeepTutor/blob/main/SKILL.md
- DeepTutor 统一设置面板与 per-call cost tracking 设计：https://github.com/HKUDS/DeepTutor/releases/tag/v1.4.0
- nanobot 融合计划（策略 C 范式参考）：[docs/plans/2026-07-16-003-feat-nanobot-feature-fusion-plan.md](file:///f:/mywork/personal-os/docs/plans/2026-07-16-003-feat-nanobot-feature-fusion-plan.md)
- T4-C 增量架构设计（additive 改动范式参考）：[docs/t4-c-architecture.md](file:///f:/mywork/personal-os/docs/t4-c-architecture.md)
- rllm StreamChunk 源码：`src-tauri/target/...` 或 crates.io rllm 文档

## Implementation Order

```
U1 ToolSpec capability 字段 ──┐
                              ├──> U2 capability 过滤 ──┐
U3 SKILL.md 字段扩展 ─────────┘                         │
                                                        ├──> U5 成本查询 + 前端面板
U4 RllmProvider usage + tool_calls_log ─────────────────┘
```

- **U1 + U3 可并行**（无依赖）
- **U2 依赖 U1**（capability 字段必须先就位）
- **U4 依赖 U1**（capability 字段写入日志）
- **U5 依赖 U4**（tool_calls_log 表必须先建）

**推荐执行顺序**：U1 → (U2 ∥ U3 ∥ U4) → U5
