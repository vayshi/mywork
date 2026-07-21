---
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
execution: code
product_contract_source: ce-plan-bootstrap
title: "test: Comprehensive project testing, bug fixing, and regression testing"
date: 2026-07-21
type: test
sequence: "002"
---

# Comprehensive Project Testing, Bug Fixing, and Regression Testing

## Summary

对 personal-os 项目（Tauri 2 桌面应用：Rust 后端 + React/TypeScript 前端）进行全面测试、bug 排查与修复、回归验证。本项目在同日已有 `CODE_REVIEW_2026-07-21.md` 与 `FIX_SUMMARY_2026-07-21.md` 完成静态分析层面的 clippy 修复、死代码清理、DRY 重构、定时器泄漏修复、双编辑器统一。本计划在此基础上做**增量排查**：聚焦评审未覆盖的运行时逻辑 bug、边界条件、错误处理路径，并运行全量回归测试确保基线稳固。

## Problem Frame

**当前基线（2026-07-21 修复后）**：
- Rust clippy：0 error 0 warning（已与 Linux CI `-D warnings` 对齐）
- Rust 测试：322 passed（U5 新增 11 测试后）
- 前端测试：82 passed
- TypeScript：0 类型错误
- 已修复：clippy PI 近似值、未使用 import、9 处 setTimeout 泄漏、KnowledgeView 竞态、emit_text/read_http_config DRY、双编辑器统一

**增量排查空间**（评审未覆盖）：
- **运行时逻辑 bug**：评审以静态分析为主，未覆盖运行时边界条件、错误传播、并发竞态
- **错误处理缺失**：`unwrap()`/`expect()` 在 IPC 命令中的 panic 风险（评审未逐项审查）
- **SQL 安全**：参数化查询合规性（评审未逐条验证）
- **前端状态管理**：useEffect 依赖完整性、Zustand 不可变更新、事件清理（评审聚焦定时器，未覆盖其他 React 模式）
- **无测试模块的验证路径**：chat/dashboard/reviews/search 等模块无测试，修复后需替代验证手段

**覆盖缺口来源**：`docs/test-coverage-inventory.md`（2026-07-17 生成，数字略滞后，以实测为准）

## Requirements

- **R1**: 运行全量测试套件（Rust `--lib --bins` + 前端 vitest），记录基线结果，与 CI 命令对齐
- **R2**: 运行所有 lint 检查（cargo clippy `-D warnings`、cargo fmt --check、tsc --noEmit），验证 0 警告基线并防止回归
- **R3**: 通过静态分析与代码审查，排查 Rust 后端的潜在 bug（panic 风险、SQL 注入、错误处理、锁死锁）—— 评审未覆盖项
- **R4**: 通过静态分析与代码审查，排查前端 TypeScript 的潜在 bug（useEffect 依赖、闭包陷阱、状态不可变、事件清理）—— 评审未覆盖项
- **R5**: 修复所有发现的 critical/high 级别 bug，每个修复需有对应测试覆盖或替代验证手段
- **R6**: 回归测试 - 修复后重新运行全量测试，确保无新增失败且原有测试全部通过

## Key Technical Decisions

- **KTD1: 增量排查策略** - 在 `CODE_REVIEW_2026-07-21.md` 基础上，只排查评审未覆盖的运行时逻辑、错误处理、边界条件，避免重复劳动
- **KTD2: 最小化修复原则** - 每个 bug 修复只改动必要代码，避免引入额外变更，降低回归风险
- **KTD3: 回归验证闭环** - 每个修复完成后立即运行相关测试，全部修复完成后再运行一次全量回归测试
- **KTD4: 与 CI 命令对齐** - 测试命令使用 `cargo test --lib --bins`（与 `.github/workflows/ci.yml` 一致），clippy 使用 `-D warnings`
- **KTD5: 无测试模块的替代验证** - 对 chat/dashboard/reviews/search 等无测试模块的 bug 修复，通过 `cargo check` + 手动 invoke 路径走查 + bug 清单记录走查步骤验证

## Implementation Units

### U1. 运行全量测试基线并记录结果

**Goal:** 建立测试基线，确认当前所有测试通过的状态，作为回归对比基准

**Requirements:** R1, R2

**Dependencies:** 无

**Files:**
- 无文件修改（仅验证执行）

**Approach:**
- 前置：执行 `git status` 确认工作区干净，记录 HEAD commit hash 作为基线锚点
- 运行 `cd src-tauri && cargo test --lib --bins` 记录 Rust 测试结果（与 CI 对齐）
- 运行 `npx vitest run` 记录前端测试结果
- 运行 `npx tsc --noEmit` 记录类型检查结果
- 运行 `cd src-tauri && cargo fmt --check` 记录格式化状态
- 运行 `cd src-tauri && cargo clippy --all-targets -- -D warnings` 确认保持 0 警告基线
- 预期全部通过（基于 FIX_SUMMARY_2026-07-21.md）；如有失败，记录详情作为 U2/U3 输入

**Test scenarios:**
- 验证 Rust 测试全部通过（预期 322+ passed, 0 failed）
- 验证前端测试全部通过（预期 82+ passed, 0 failed）
- 验证 TypeScript 零类型错误
- 验证 cargo fmt 零格式问题
- 验证 clippy 保持 0 警告基线（防回归）

**Verification:** 所有基线测试命令执行完成，结果记录在案；HEAD commit hash 已记录作为回归对比锚点

---

### U2. Rust 后端增量 bug 排查（评审未覆盖项）

**Goal:** 排查 `CODE_REVIEW_2026-07-21.md` 未覆盖的 Rust 后端运行时 bug 与错误处理问题

**Requirements:** R2, R3

**Dependencies:** U1

**Files:**
- `src-tauri/src/**/*.rs`（审查范围，排除已评审的 fs.rs/rllm_provider.rs/agent/mod.rs/loop_runner.rs/dream.rs/mcp.rs/tools.rs/commands/chat.rs/adapter/feishu.rs/adapter/mod.rs）
- `src-tauri/flowix-core/src/**/*.rs`（审查范围）

**Approach:**
- 运行 `cargo clippy --all-targets -- -D warnings` 确认 0 警告基线（防回归，不预期新增警告）
- 全局搜索 `unwrap()` 调用：`grep -rn "\.unwrap()" src-tauri/src/ src-tauri/flowix-core/src/`
  - 审查每个 unwrap 是否在不可能失败的场景，或应替换为 `?` 或 `match`
  - 重点审查 IPC 命令处理函数（commands/*.rs）中的 unwrap，这些会直接 panic 导致前端收到错误
- 全局搜索 `expect(` 调用，审查错误处理是否充分
- 审查 SQL 查询参数化：`grep -rn "execute\|query\|prepare" src-tauri/src/` 确认全部使用 `params![]`
- 审查锁的使用：人工 trace 锁获取顺序（AppState 含 `Mutex<Connection>`、`Arc<Mutex<McpServerManager>>`、`Arc<tokio::sync::Mutex<FeishuClient>>`、`Arc<RwLock<MemoFile>>`）
  - 重点检查 commands/sentinel.rs 与 commands/knowledge.rs 是否在持有 db 锁时再获取 knowledge 写锁
  - 列出每个命令的锁获取顺序，检查是否存在 A->B 与 B->A 交叉
- 项目当前无 unsafe 代码块（已 grep 确认），此项跳过
- 审查 Tauri command 函数的错误处理模式是否一致（应返回 `Result<T, String>`）

**Test scenarios:**
- clippy 0 警告基线验证（防回归）
- unwrap() 审查：每个 unwrap 标注是否安全，不安全的列入 bug 清单
- SQL 参数化验证：所有数据库查询使用 `params![]`，发现的字符串拼接列入 bug 清单
- 锁顺序验证：列出锁获取顺序图，发现的交叉死锁风险列入 bug 清单
- 错误处理验证：IPC 命令返回 `Result<T, String>` 而非 panic

**Verification:** 生成 Rust 后端 bug 清单，存入 `docs/bug-list-2026-07-21.md`，每个 bug 标注：id / severity / file:line / description / fix_commit / status(open/fixed/deferred) / test_added(bool)

---

### U3. 前端 TypeScript 增量 bug 排查（评审未覆盖项）

**Goal:** 排查 `CODE_REVIEW_2026-07-21.md` 未覆盖的前端 React 模式与状态管理问题（评审聚焦定时器，未覆盖其他）

**Requirements:** R2, R4

**Dependencies:** U1

**Files:**
- `src/**/*.ts`（审查范围）
- `src/**/*.tsx`（审查范围，排除已评审的 SettingsModule.tsx/KnowledgeView.tsx/KnowledgeModule.tsx）

**Approach:**
- 运行 `npx tsc --noEmit` 确认零类型错误（防回归）
- 审查 `useEffect` 依赖数组：`grep -rn "useEffect" src/` 逐个检查依赖完整性，是否存在无限渲染风险
- 审查 `useState` 闭包陷阱：检查 useEffect/回调中引用的 state 是否存在 stale closure
- 审查异步操作 cleanup：`grep -rn "fetch\|async\|await" src/` 确认有 AbortController 或 cleanup
- 审查 safeInvoke 使用：执行 `grep -rn "from '@tauri-apps/api/core'" src/` 确认仅 tauri.ts 与测试文件命中；生产代码不得直接 import invoke
- 审查 Zustand store 不可变更新：`grep -rn "set(" src/stores/` 确认使用展开运算符
- 审查组件 loading/error 状态处理
- 审查事件监听器清理：`grep -rn "addEventListener" src/` 确认有对应 removeEventListener
- 审查 localStorage 访问是否有 try-catch 保护
- 审查类型断言 `as` 是否过度使用

**Test scenarios:**
- tsc 零错误验证（防回归）
- useEffect 依赖完整性：所有 effect 依赖数组包含所有引用的外部变量
- safeInvoke 使用验证：执行 `grep -rn "from '@tauri-apps/api/core'" src/` 确认仅 tauri.ts 与测试文件命中
- 状态不可变性：Zustand store 更新使用展开运算符
- 事件清理：所有 addEventListener 有对应的 removeEventListener

**Verification:** 生成前端 bug 清单，追加到 `docs/bug-list-2026-07-21.md`，字段格式同 U2

---

### U4. 修复发现的 bug

**Goal:** 修复 U2/U3 发现的所有 critical/high 级别 bug，每个修复最小化、有针对性

**Requirements:** R5

**Dependencies:** U2, U3

**Files:**
- 具体文件取决于 `docs/bug-list-2026-07-21.md` 中的 bug 清单

**Approach:**
- 按 bug 严重程度排序（critical > high > medium > low）
- 每个 bug 修复遵循最小化原则：只改动必要代码
- 修复 unwrap() 风险：替换为 `?` 操作符或 `match` 表达式
- 修复 SQL 拼接：改用 `params![]` 参数化
- 修复前端 useEffect 问题：补全依赖数组或重构 effect
- 修复前端状态管理问题：确保不可变更新
- **测试补充触发条件**：
  - 修复涉及 Rust 业务逻辑（非纯样式/命名）且模块已有 `#[cfg(test)]` 模块时，必须补回归测试
  - 修复涉及前端状态变更且组件已有 `.test.tsx` 时，必须补用例
  - 对无测试模块（chat/dashboard/reviews/search）的 bug 修复：通过 `cargo check` + 手动 invoke 路径走查，在 bug 清单记录走查步骤
  - 其余情况记录到 bug 清单的 `test_added: false` 字段并说明原因

**Test scenarios:**
- 每个 unwrap() 修复后，确认相关测试仍通过（如模块有测试）
- 每个 SQL 修复后，确认数据库操作测试通过
- 每个前端修复后，确认相关组件测试通过（如有）
- 无测试模块的修复：cargo check 通过 + 走查步骤记录

**Verification:** `docs/bug-list-2026-07-21.md` 中所有 critical/high 级别 bug 的 status 更新为 fixed，每个修复有对应 commit hash 或走查记录

---

### U5. 回归测试 - 验证修复未引入新问题

**Goal:** 修复完成后重新运行全量测试，确保无回归

**Requirements:** R6

**Dependencies:** U4

**Files:**
- 无文件修改（仅验证执行）

**Approach:**
- 运行 `cd src-tauri && cargo test --lib --bins` 确认 Rust 测试全部通过
- 运行 `npx vitest run` 确认前端测试全部通过
- 运行 `npx tsc --noEmit` 确认零类型错误
- 运行 `cd src-tauri && cargo fmt --check` 确认格式正确
- 运行 `cd src-tauri && cargo clippy --all-targets -- -D warnings` 确认保持 0 警告基线
- 对比 U1 基线（以 HEAD commit hash 为锚点），确认测试数量未减少
- 如有新增测试，确认覆盖了 U4 的修复场景

**Test scenarios:**
- Rust 测试回归：所有原有测试通过，无新增失败
- 前端测试回归：所有原有测试通过，无新增失败
- 类型检查回归：零类型错误
- 格式化回归：零格式问题
- Lint 回归：保持 0 clippy 警告基线

**Verification:** 全量回归测试通过，结果与 U1 基线对比无退化

## Scope Boundaries

### In Scope
- 运行现有测试套件并记录结果
- 运行 clippy/tsc/fmt 等静态检查（防回归）
- 增量代码审查：排查 `CODE_REVIEW_2026-07-21.md` 未覆盖的运行时 bug
- 修复发现的 critical/high 级别 bug
- 回归测试验证

### Out of Scope
- 新增大量测试用例（仅在修复 bug 时补充必要回归测试）
- 引入 ESLint/Prettier 配置
- 引入测试覆盖率工具
- 重构现有代码（仅修复 bug，不重构）
- 新功能开发
- 重复 `CODE_REVIEW_2026-07-21.md` 已完成的工作（clippy 风格、死代码、DRY、定时器、双编辑器）

### Deferred to Follow-Up Work
- 前端无测试模块（settings/writing/online-docs/review）的测试补充
- Rust commands 模块（chat/dashboard/reviews/search）的测试补充
- ESLint/Prettier 配置引入
- 测试覆盖率工具配置
- CI 跨平台 clippy 一致性改进
- 巨型文件拆分（`commands/projects.rs`、`KnowledgeView.tsx` 等，见 CODE_REVIEW_2026-07-21.md 第四节）

## Verification Contract

### 完成条件
1. U1 基线测试结果已记录，HEAD commit hash 已锚定
2. U2 Rust 后端增量 bug 清单已生成（存入 `docs/bug-list-2026-07-21.md`），所有 critical/high 级别 bug 已修复
3. U3 前端增量 bug 清单已生成（追加到 `docs/bug-list-2026-07-21.md`），所有 critical/high 级别 bug 已修复
4. U4 所有修复完成，每个修复有验证手段（测试或走查记录）
5. U5 全量回归测试通过，无新增失败

### 验证命令
```bash
# Rust 测试（与 CI 对齐）
cd src-tauri && cargo test --lib --bins

# 前端测试
npx vitest run

# 类型检查
npx tsc --noEmit

# 格式化检查
cd src-tauri && cargo fmt --check

# Lint 检查（与 CI 对齐）
cd src-tauri && cargo clippy --all-targets -- -D warnings
```

## Definition of Done

- 所有基线测试命令执行成功（cargo test --lib --bins、vitest、tsc、fmt、clippy）
- `docs/bug-list-2026-07-21.md` 中所有 critical/high 级别 bug 已修复（status: fixed）
- 全量回归测试通过，无新增失败
- 修复涉及的代码遵循项目规范（函数级注释、DRY、参数化 SQL）
- 保持 clippy 0 警告基线，无新引入的 TypeScript 错误
