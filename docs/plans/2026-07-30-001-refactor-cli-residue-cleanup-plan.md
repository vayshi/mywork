---
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
execution: code
product_contract_source: ce-plan-bootstrap
created: 2026-07-30
---

# refactor: 清理 CLI 残留代码与过时注释

## Summary

全面排查确认：项目 AI CLI 子系统（Claude/Codex/OpenCode/Gemini CLI Provider）已完全移除，所有 AI 调用统一走 HTTP Provider（rllm）。当前残留的是过时注释、未使用的 `detect_cli_tool` 命令、以及白名单中的 AI CLI 名称。本计划清理这些残留，确保代码库无误导性 CLI 引用。

## Problem Frame

用户要求「全面检查是否还存在调用本地 CLI 的设计，全面改为 API agent 模式」。经全面搜索确认：

- **AI CLI 调用**：已完全移除，`adapter/mod.rs` 已统一走 HTTP Provider，`agent/mod.rs` 的 `call_ai_text` 通过 `RllmProvider::chat` 走 HTTP。
- **过时注释**：3 处注释仍引用已删除的 CLI 回退机制，误导维护者。
- **未使用命令**：`detect_cli_tool` Tauri 命令已注册但前端未调用，白名单中保留 4 个 AI CLI 名称（`claude`/`codex`/`opencode`/`gemini`）已无实际用途。
- **功能性子进程**：Git 操作（`system.rs`/`chat.rs`）和 MCP Server 启动（`mcp.rs`）是有意保留的功能性调用，不在本次清理范围。

## Requirements

- R1: 清理所有引用已删除 CLI 回退机制的过时注释
- R2: 移除未使用的 `detect_cli_tool` Tauri 命令及其相关类型和函数
- R3: 从 `ALLOWED_CLI_TOOLS` 白名单中移除已无用途的 AI CLI 名称
- R4: 确保编译通过且所有现有测试不回归

## Scope Boundaries

### In Scope

- 清理 `agent/mod.rs`、`agent/sentinel.rs`、`commands/skills.rs` 中的过时 CLI 注释
- 移除 `commands/system.rs` 中的 `detect_cli_tool` 命令、`CliToolInfo` 结构体、`validate_cli_tool_name` 函数
- 从 `ALLOWED_CLI_TOOLS` 中移除 `claude`/`codex`/`opencode`/`gemini`
- 移除 `lib.rs` 中 `detect_cli_tool` 的命令注册
- 移除前端 `tauri.ts` 中未使用的 `CliToolInfo` 类型定义

### Out of Scope

- Git 操作子进程调用（`system.rs` 的 `git_status`/`git_commit_push`，`chat.rs` 的 `/git` slash 命令）— 功能性调用，保留
- MCP Server stdio 传输（`agent/mcp.rs`）— 用户自配置，保留
- 文档文件中的历史 CLI 引用（`docs/`、`.workbuddy/memory/` 等）— 历史记录，不修改
- 前端组件中可能引用 `CliToolInfo` 类型的位置（需验证，若存在则一并清理）

### Deferred to Follow-Up Work

- `chat.rs` 中 `/git` slash 命令未做路径校验（风险较低，独立处理）
- MCP Server command 路径安全加固（独立处理）

## Key Technical Decisions

### KTD1: 保留 `detect_cli_tool` 的工具检测能力用于非 AI 工具

**决策**：不删除整个 `detect_cli_tool` 函数，而是从白名单中移除 AI CLI 名称（`claude`/`codex`/`opencode`/`gemini`），保留对 `git`/`node`/`npm`/`rg`/`fd` 等开发工具的检测能力。

**理由**：前端设置页可能仍需要显示开发工具的安装状态。如果前端完全未使用该命令，则整体移除。

**更新**：经搜索确认前端 `tauri.ts` 未导出 `detectCliTool` 包装函数，也无组件调用。因此整体移除 `detect_cli_tool` 命令及相关代码。

## Implementation Units

### U1. 清理过时 CLI 注释

**Goal:** 移除 3 处引用已删除 CLI 回退机制的过时注释，替换为准确的 HTTP Provider 描述。

**Requirements:** R1

**Dependencies:** 无

**Files:**
- `src-tauri/src/agent/mod.rs` — 第 47 行注释「调用方据此回退到 CLI Provider」
- `src-tauri/src/agent/sentinel.rs` — 第 1599 行注释「需真实 AI CLI」
- `src-tauri/src/commands/skills.rs` — 第 707 行注释「避免逐文件同步调用 AI CLI」

**Approach:** 逐个定位过时注释，替换为准确描述当前 HTTP Provider 行为的注释。不修改任何功能代码。

**Test scenarios:**
- Test expectation: none — 纯注释修改，无行为变更

**Verification:** `cargo check` 编译通过。

---

### U2. 移除未使用的 detect_cli_tool 命令

**Goal:** 移除前端未使用的 `detect_cli_tool` Tauri 命令及其相关类型、函数和白名单条目。

**Requirements:** R2, R3

**Dependencies:** U1

**Files:**
- `src-tauri/src/commands/system.rs` — 移除 `ALLOWED_CLI_TOOLS` 常量、`validate_cli_tool_name` 函数、`CliToolInfo` 结构体、`detect_cli_tool` 命令
- `src-tauri/src/lib.rs` — 移除 `detect_cli_tool` 的 `invoke_handler` 注册
- `src/services/tauri.ts` — 移除 `CliToolInfo` 接口定义（第 278-283 行）
- `src-tauri/src/commands/system.rs` — 测试文件中引用 `detect_cli_tool` 的测试用例（若存在）

**Approach:**
1. 在 `system.rs` 中移除 `ALLOWED_CLI_TOOLS`、`validate_cli_tool_name`、`CliToolInfo`、`detect_cli_tool`
2. 在 `lib.rs` 的 `invoke_handler` 中移除 `detect_cli_tool` 注册行
3. 在 `tauri.ts` 中移除 `CliToolInfo` 接口
4. 搜索并移除任何引用 `detect_cli_tool` 或 `CliToolInfo` 的测试

**Patterns to follow:** 项目已有的命令移除模式（如之前移除 CLI Provider 时的模式）。

**Test scenarios:**
- Happy path: `cargo check` 编译通过，无未使用代码警告
- Happy path: `cargo test --lib` 全部测试通过
- Edge case: 确认无其他文件引用 `detect_cli_tool` 或 `CliToolInfo`
- Integration: 前端 `npm run build` 构建通过（无 TypeScript 类型错误）

**Verification:** `cargo check` + `cargo test --lib` + `npm run build` 全部通过。

---

### U3. 验证无残留 CLI 调用路径

**Goal:** 最终验证代码库中不存在任何 AI CLI 子进程调用路径。

**Requirements:** R4

**Dependencies:** U2

**Files:**
- `src-tauri/src/` — 全目录扫描
- `src/` — 前端全目录扫描

**Approach:**
1. 搜索 `Command::new` 确认仅剩 Git 和 MCP 相关调用
2. 搜索 `claude`/`codex`/`opencode`/`gemini` 确认仅作为模型名出现在 adapter 预设中
3. 搜索 `detect_cli_tool` 确认已完全移除
4. 运行完整测试套件确认无回归

**Test scenarios:**
- Happy path: `grep -r "Command::new" src-tauri/src/` 结果仅包含 `git`、`where`/`which`、MCP `command`
- Happy path: `grep -r "detect_cli_tool" src-tauri/src/ src/` 无结果
- Happy path: `cargo test --lib` 323+ 测试全部通过
- Happy path: `npm run build` 前端构建通过

**Verification:** 搜索结果确认 + 完整测试套件通过。

## Verification Contract

1. `cargo check` — 编译无错误无警告
2. `cargo test --lib` — 全部测试通过（基线 323 个）
3. `npm run build` — 前端 TypeScript 编译 + Vite 构建通过
4. 代码搜索确认无 AI CLI 子进程调用残留

## Definition of Done

- 所有过时 CLI 注释已清理或更新
- `detect_cli_tool` 命令及相关代码已完全移除
- `ALLOWED_CLI_TOOLS` 中无 AI CLI 名称
- 编译通过，测试全绿，前端构建通过
- 代码库中不存在任何 AI CLI 子进程调用路径
