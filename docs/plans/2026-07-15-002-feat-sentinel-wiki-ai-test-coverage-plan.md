---
title: Sentinel and Wiki AI Association Test Coverage
date: 2026-07-15
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
execution: code
product_contract_source: ce-plan-bootstrap
---

# Sentinel and Wiki AI Association Test Coverage

## Goal Capsule

用户已为项目配置 AI 信息（本地 AI CLI 可用）。本计划为「哨兵功能」和「知识库 Wiki 与 AI 关联功能」补充测试覆盖，验证两条 AI 集成链路的正确性：

1. **哨兵 AI 放大链路**：规则扫描 → 持久化 → 事件推送 → LLM 为 high 严重度发现生成建议 → 更新 DB → 推送 amplified 事件
2. **Wiki AI 编译链路**：读取原始资料 → 构建 Prompt → 调用 AI → 解析 JSON → 写入 Wiki 页面 → 更新 log.md

当前现状：`agent.rs` 仅有规则扫描的单测，`wiki/ingest.rs` 完全无测试。AI 调用链路中的纯函数（Prompt 构建、JSON 解析、路径安全、文件写入）和 AI 依赖函数（放大器、ingest 端到端）均需补测。

## Problem Frame

### 哨兵功能现状

- 后端 `src-tauri/src/agent.rs`：`scan_project_risks` + `amplify_findings_with_llm` + `run_scan_and_emit` + 开关命令
- 现有测试仅覆盖：`compute_health`、`scan_project_risks`、`persist_findings`
- **缺失**：LLM 放大器逻辑（high 严重度过滤、建议拼接、DB 更新）、开关持久化、`run_scan_and_emit` 关闭时零行为、`mark_sentinel_dirty` 关闭时跳过

### Wiki AI 关联现状

- 后端 `src-tauri/src/wiki/ingest.rs`：`ingest_source` 端到端 + 多个私有 helper
- 后端 `src-tauri/src/commands/knowledge.rs`：FTS5 检索（已有完整测试）
- **缺失**：`ingest.rs` 完全无测试，包括 `parse_ai_output`（JSON 解析容错）、`sanitize_filename`/`sanitize_subdir`（路径安全）、`build_ingest_prompt`、`count_wikilinks`、`write_generated_page`、`update_log_md`

### 测试策略约束

- AI CLI 是外部进程，`first_available_provider()` 返回 `Option<Box<dyn AiProvider>>`
- 纯函数（无 AI 依赖）可直接单测，使用 `#[cfg(test)] mod tests` 访问私有函数
- AI 依赖函数：提取可测纯逻辑 + 对端到端流程做条件测试（无 provider 时优雅跳过，有 provider 时真实调用）
- 前端组件测试：mock `@/services/tauri` 和 `@tauri-apps/api/event`，验证 UI 交互行为

## Requirements

- **R1**: 为 `wiki/ingest.rs` 的纯函数补充单测：`parse_ai_output`、`sanitize_filename`、`sanitize_subdir`、`count_wikilinks`、`build_ingest_prompt`、`write_generated_page`、`update_log_md`
- **R2**: 为 `agent.rs` 补充开关行为测试：`set_sentinel_enabled` 持久化、`mark_sentinel_dirty` 关闭时跳过、`run_scan_and_emit` 关闭时零行为
- **R3**: 为 `agent.rs` 补充 LLM 放大器可测逻辑：提取 `build_amplify_prompt` 为纯函数并测试，验证 high 严重度过滤逻辑
- **R4**: 为 `SentinelBar.tsx` 补充前端组件测试：开关切换、扫描结果展示、忽略操作、AI 放大事件合并
- **R5**: 为 `KnowledgeView.tsx` 补充前端组件测试：Wiki 目录树渲染、搜索结果、Ingest 输入表单、健康检查面板
- **R6**: 端到端 AI 集成测试（条件执行）：当本地有 AI CLI 时验证 `ingest_source` 真实调用链；无 CLI 时标记 `#[ignore]` 不阻塞 CI

## Key Technical Decisions

### KTD-1: 纯函数测试优先，AI 依赖函数提取可测逻辑

对 `amplify_findings_with_llm` 内部的 prompt 构建逻辑提取为 `build_amplify_prompt(finding: &RiskFinding) -> String` 纯函数，使其可单测。原函数改为调用该纯函数，行为不变。这是最小改动，不引入 mock 框架，不改变 AI 调用契约。

### KTD-2: 路径安全测试覆盖目录遍历攻击面

`sanitize_filename` 和 `sanitize_subdir` 是安全关键函数（防止 `../` 路径遍历）。当前 `sanitize_subdir` 用 `replace("..", "")` 处理，需验证 `....//`、`..\\` 等变体是否被正确清洗。测试用例覆盖 Windows/Unix 路径分隔符混合场景。

### KTD-3: JSON 解析容错测试覆盖三种 AI 输出形态

`parse_ai_output` 依次尝试：直接解析 → ` ```json ` 块提取 → 首尾 `{}` 提取。测试覆盖：标准 JSON、markdown 包裹 JSON、含噪声前后文的 JSON、无效输入返回错误。这验证 AI 输出不确定性的容错能力。

### KTD-4: 前端测试复用现有 mock 模式

参照 `DashboardModule.test.tsx` 的 mock 模式：`vi.mock('@/services/tauri', ...)` + `vi.mock('@tauri-apps/api/event', ...)`。`SentinelBar` 和 `KnowledgeView` 测试独立编写，不依赖完整模块挂载。

### KTD-5: 端到端 AI 测试用 `#[ignore]` 标记

`ingest_source` 端到端测试需要真实 AI CLI + 临时 wiki 目录。用 `#[ignore]` 标记，本地 `cargo test -- --ignored` 手动运行，CI 默认跳过。避免 CI 因无 AI CLI 而失败，同时保留真实链路验证能力。

## Implementation Units

### U1. Wiki ingest 纯函数单测

**Goal**: 为 `src-tauri/src/wiki/ingest.rs` 的所有纯 helper 函数补充单测，覆盖 JSON 解析容错、路径安全、Prompt 构建、wikilink 计数、文件写入、log 更新。

**Requirements**: R1

**Dependencies**: 无

**Files**:
- `src-tauri/src/wiki/ingest.rs` (modify: 追加 `#[cfg(test)] mod tests` 模块)
- `src-tauri/src/wiki/ingest.rs` (test file: 同文件内 test 模块)

**Approach**:

在 `ingest.rs` 末尾追加 `#[cfg(test)] mod tests`，使用 `tempfile` crate 创建临时目录（已在 rusqlite 依赖链中可用，若无则用 `std::env::temp_dir` + UUID）。测试函数：

1. `test_parse_ai_output_direct_json` — 直接 JSON 字符串解析成功
2. `test_parse_ai_output_markdown_block` — ` ```json ... ``` ` 包裹的 JSON 解析成功
3. `test_parse_ai_output_with_noise` — 前后含噪声文本，首尾 `{}` 提取成功
4. `test_parse_ai_output_invalid_returns_error` — 无效 JSON 返回 Err
5. `test_sanitize_filename_replaces_unsafe_chars` — `/\:*?"<>|` 替换为 `_`
6. `test_sanitize_subdir_strips_path_traversal` — `../`、`..\`、`..` 被清洗
7. `test_count_wikilinks_counts_double_brackets` — `[[a]] [[b]]` 返回 2
8. `test_build_ingest_prompt_contains_source_and_existing_pages` — prompt 含源文件名、源内容、现有页面列表、AGENTS 规则
9. `test_write_generated_page_creates_file_and_dir` — 子目录不存在时自动创建，文件内容正确写入
10. `test_update_log_md_appends_entry` — 首次创建 log.md，二次调用追加新条目

**Patterns to follow**: 参照 `src-tauri/src/commands/knowledge.rs` 的 `#[cfg(test)] mod tests` 模式，使用 `std::fs` 直接断言文件内容。

**Test scenarios**:
- Happy path: 标准 JSON / 正常文件名 / 正常子目录
- Edge cases: 空字符串 / 含特殊字符的文件名 / 深层子目录
- Error paths: 无效 JSON / 文件写入权限失败（用只读目录模拟）
- Security: 路径遍历输入 `../../../etc/passwd`

**Verification**: `cargo test --lib wiki::ingest::tests` 全部通过，覆盖 10 个测试场景。

---

### U2. 哨兵开关行为与放大器纯函数测试

**Goal**: 为 `src-tauri/src/agent.rs` 补充开关持久化、脏标记行为、放大器 prompt 构建的单测。提取 `build_amplify_prompt` 为纯函数。

**Requirements**: R2, R3

**Dependencies**: 无

**Files**:
- `src-tauri/src/agent.rs` (modify: 提取 `build_amplify_prompt` 纯函数 + 追加 test 模块)
- `src-tauri/src/agent.rs` (test file: 同文件内 test 模块)

**Approach**:

1. 提取 `build_amplify_prompt(finding: &RiskFinding) -> String` 纯函数（从 `amplify_findings_with_llm` 内联的 `format!` 提取），原函数改为调用它。行为不变。
2. 在 `agent.rs` 的 `#[cfg(test)] mod tests` 追加测试：

- `test_set_sentinel_enabled_persists_to_settings` — 调用 `set_sentinel_enabled(true)` Tauri 命令（用 `test_state` + 直接调用 `state.set_sentinel_enabled` + 手动写 settings 表验证），断言 `is_sentinel_enabled()` 返回 true，settings 表有对应记录
- `test_mark_sentinel_dirty_skips_when_disabled` — `sentinel_enabled=false` 时调用 `mark_sentinel_dirty`，断言 `sentinel_dirty` 仍为 false、`sentinel_notify` 未唤醒
- `test_mark_sentinel_dirty_sets_when_enabled` — `sentinel_enabled=true` 时调用 `mark_sentinel_dirty`，断言 `sentinel_dirty` 为 true
- `test_build_amplify_prompt_contains_risk_info` — 构造 RiskFinding，调用 `build_amplify_prompt`，断言 prompt 含 risk_type、title、detail、project_title
- `test_build_amplify_prompt_format_constraint` — 断言 prompt 含「直接输出建议」「不超过50字」约束词
- `test_amplify_high_severity_filter_logic` — 构造混合 severity 的 findings 列表，复现 `amplify_findings_with_llm` 的过滤逻辑（提取为纯函数 `filter_high_severity(findings: Vec<RiskFinding>) -> Vec<RiskFinding>`），断言仅保留 high

**Patterns to follow**: 参照 `agent.rs` 现有 `tests` 模块的 `setup()` + `seed_project()` 模式。

**Test scenarios**:
- Happy path: 开关开启并持久化、high 严重度被过滤保留
- Edge cases: 开关已关闭时脏标记零行为、空 findings 列表过滤后为空
- State transitions: 关闭→开启→关闭的开关状态切换

**Verification**: `cargo test --lib agent::tests` 全部通过，新增 6 个测试场景。

---

### U3. SentinelBar 前端组件测试

**Goal**: 为 `src/modules/dashboard/SentinelBar.tsx` 补充组件测试，覆盖开关切换、扫描结果展示、忽略操作、AI 放大事件合并。

**Requirements**: R4

**Dependencies**: 无

**Files**:
- `src/modules/dashboard/SentinelBar.test.tsx` (create)

**Approach**:

Mock `@/services/tauri` 的 `getRiskFindings`、`dismissFinding`、`rescanSentinel`、`getSentinelEnabled`、`setSentinelEnabled`。Mock `@tauri-apps/api/event` 的 `listen` 返回 `Promise<() => void>`。Mock `@/hooks/useNotify`。

测试用例：

1. `renders disabled state when sentinel off` — `getSentinelEnabled` 返回 false，显示「已关闭」，不调用 `getRiskFindings`
2. `renders enabled state with no findings` — `getSentinelEnabled` 返回 true，`getRiskFindings` 返回空数组，显示「全部清晰 ✓」
3. `renders findings list with severity counts` — `getRiskFindings` 返回 2 high + 1 medium，显示「发现 3 项风险」「高 2」「中 1」
4. `toggle enables sentinel and triggers scan` — 点击开关，`setSentinelEnabled(true)` 被调用，`getRiskFindings` 被调用
5. `toggle disables sentinel and clears findings` — 开启→关闭，`setSentinelEnabled(false)` 被调用，findings 清空
6. `dismiss finding removes from list` — 点击 ✕，`dismissFinding` 被调用，列表减少一项
7. `rescan button calls rescanSentinel` — 点击 ↻ 扫描，`rescanSentinel` 被调用
8. `merges amplified findings by id` — 模拟 `sentinel-findings-amplified` 事件推送，断言对应 finding 的 detail 被替换（含 💡 标记）

**Patterns to follow**: 参照 `DashboardModule.test.tsx` 的 `vi.mock` + `render` + `waitFor` + `fireEvent` 模式。

**Test scenarios**:
- Happy path: 开关开启、findings 展示、忽略、重扫
- Edge cases: 空列表、加载中状态
- Integration: 事件订阅合并放大结果

**Verification**: `npx vitest run src/modules/dashboard/SentinelBar.test.tsx` 全部通过。

---

### U4. KnowledgeView 前端组件测试

**Goal**: 为 `src/modules/memory/KnowledgeView.tsx` 补充组件测试，覆盖 Wiki 目录树、搜索、Ingest 表单、健康检查。

**Requirements**: R5

**Dependencies**: 无

**Files**:
- `src/modules/memory/KnowledgeView.test.tsx` (create)

**Approach**:

Mock `@/services/tauri` 的 `searchKb`、`rebuildKbIndex`、`wikiGetIndex`、`wikiIngestWithStream`、`wikiLint`、`readTextFile`、`writeTextFile`、`readDirectoryTree`、`createDirectory`。Mock `@/stores/appStore` 的 `setActiveModule`。Mock `@/hooks/useNotify`。

测试用例：

1. `renders wiki tree from index` — `wikiGetIndex` 返回含 2 个页面的树，渲染目录树节点
2. `renders empty state when wiki tree empty` — `wikiGetIndex` 返回空树，显示「Wiki 目录为空」
3. `renders error state when wiki load fails` — `wikiGetIndex` reject，显示「加载 Wiki 失败」
4. `search displays hits and navigates on click` — 输入关键词回车，`searchKb` 返回命中，点击命中调用 `setActiveModule`
5. `rebuild index button calls rebuildKbIndex` — 点击「重建索引」，`rebuildKbIndex` 被调用，显示写入条数
6. `ingest form opens and submits path` — 点击「➕ 导入到 Wiki」，输入路径，点击「编译」，`wikiIngestWithStream` 被调用
7. `lint panel opens and runs check` — 点击「🔍 健康检查」，点击「开始检查」，`wikiLint` 被调用，显示死链/孤儿/缺标签/空页面计数
8. `wiki index refresh button reloads index` — 点击「🔄 刷新 Wiki」，`wikiGetIndex` 再次被调用

**Patterns to follow**: 参照 `DashboardModule.test.tsx` 的 mock 模式。

**Test scenarios**:
- Happy path: 目录树渲染、搜索、重建索引、ingest、lint
- Edge cases: 空树、加载错误、搜索无结果
- Integration: ingest 完成后刷新索引

**Verification**: `npx vitest run src/modules/memory/KnowledgeView.test.tsx` 全部通过。

---

### U5. 端到端 AI 集成条件测试

**Goal**: 为 `ingest_source` 和 `amplify_findings_with_llm` 补充端到端 AI 集成测试，用 `#[ignore]` 标记，本地手动运行验证真实 AI 链路。

**Requirements**: R6

**Dependencies**: U1, U2

**Files**:
- `src-tauri/src/wiki/ingest.rs` (modify: 追加 `#[ignore]` 测试到 test 模块)
- `src-tauri/src/agent.rs` (modify: 追加 `#[ignore]` 测试到 test 模块)

**Approach**:

1. `ingest_source` 端到端测试：
   - 用 `tempfile::tempdir()` 创建临时 workspace，内含 `wiki/` 目录和 `raw/test.md` 源文件
   - 调用 `first_available_provider()`，若返回 None 则 `return`（不用 `#[ignore]`，而是运行时检测跳过并打印原因）
   - 调用 `ingest_source("raw/test.md", workspace_root, None)`
   - 断言返回的 `IngestResult.created_pages` 非空、`extracted_entities` 非空
   - 断言 wiki 目录下有新创建的 .md 文件
   - 断言 `log.md` 含新条目

2. `amplify_findings_with_llm` 逻辑测试（不调用真实 AI，仅验证前置条件）：
   - 构造 `AppState` + `AppHandle`（用 test_state，AppHandle 部分用 mock 或跳过）
   - 调用 `first_available_provider()`，若 None 则跳过
   - 构造全 medium severity 的 findings，断言 `amplify_findings_with_llm` 不调用 AI（无 high 项）
   - 注：因 `amplify_findings_with_llm` 需 `AppHandle` 且为私有，此测试用 `#[ignore]` 标记，手动验证

**Patterns to follow**: 参照 Rust 条件测试常见模式，运行时检测 provider 可用性。

**Test scenarios**:
- Happy path: 有 AI CLI 时 ingest 端到端成功
- Conditional skip: 无 AI CLI 时测试打印跳过原因并 return
- Edge cases: 无 high 严重度时放大器零调用

**Verification**: `cargo test --lib -- --ignored` 本地手动运行，有 AI CLI 时通过；`cargo test --lib` 常规运行时跳过不阻塞。

## Scope Boundaries

### In scope

- `wiki/ingest.rs` 纯函数单测（U1）
- `agent.rs` 开关行为 + 放大器纯函数测试（U2）
- `SentinelBar.tsx` 组件测试（U3）
- `KnowledgeView.tsx` 组件测试（U4）
- 端到端 AI 集成条件测试（U5）

### Out of scope

- 修改 AI adapter 层（`adapter/mod.rs`）的 provider 实现
- 重构 `ingest_source` 或 `amplify_findings_with_llm` 的签名（仅提取纯函数，不改契约）
- 新增 mock 框架依赖（如 `mockall`）— 用现有 `vi.mock` / `#[cfg(test)]` 模式
- 测试 `chat_execute` 命令（属 chat 模块，非本计划范围）
- 测试 `wiki_lint` 命令（已有 `run_lint` 实现，lint 本身无 AI 依赖，按需在 U4 间接覆盖）

### Deferred to Follow-Up Work

- 若需引入 HTTP API 模式的 AI provider（替代 CLI 模式），需单独计划 mock HTTP 层
- 若 `tempfile` crate 未在依赖中，需在 U1/U5 添加 `tempfile = "2"` 到 `[dev-dependencies]`（当前 rusqlite bundled 可能已传递依赖，需验证）

## Open Questions

无。所有测试策略已确定，AI CLI 可用性通过运行时检测处理，不阻塞 CI。

## Definition of Done

- `cargo test --lib` 全部通过（含 U1、U2 新增单测，U5 的 `#[ignore]` 测试默认跳过）
- `npx vitest run` 全部通过（含 U3、U4 新增组件测试）
- 新增测试覆盖 R1-R6 全部需求
- 不改变现有功能行为（仅提取 `build_amplify_prompt` 和 `filter_high_severity` 纯函数，行为等价）
- 不引入新的生产依赖（dev-dependencies 仅在必要时添加 `tempfile`）

## Verification Contract

- **Unit tests (Rust)**: `cargo test --lib` 退出码 0，新增测试函数全部 pass
- **Component tests (TSX)**: `npx vitest run` 退出码 0，新增测试用例全部 pass
- **AI integration tests**: `cargo test --lib -- --ignored` 在有 AI CLI 的本地环境退出码 0
- **Regression**: 现有测试全部保持 pass，无行为回归
