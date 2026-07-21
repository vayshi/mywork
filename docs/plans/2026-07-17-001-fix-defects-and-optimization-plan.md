---
title: Defect Review and Optimization Plan
date: 2026-07-17
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
execution: code
product_contract_source: ce-plan-bootstrap
origin: docs/plans/2026-07-12-001-feat-comprehensive-quality-review-and-zero-bug-plan.md
---

# Defect Review and Optimization Plan

## Goal Capsule

对 Personal OS 项目进行第三轮全面缺陷审查与优化，修复前两轮未覆盖的生产级缺陷（panic!、静默错误吞没、类型不匹配、空 catch 块），改善错误处理一致性，消除潜在的内存泄漏和性能问题，补充关键路径测试覆盖，最终通过全部门槛验证。

## Problem Frame

前两轮审查（2026-07-09 + 2026-07-12）已修复 25+ 个问题，当前 `cargo clippy`/`tsc`/`vitest` 全绿。但第三轮深度审查发现新的缺陷类别：

- **Critical（2 项）**：`lib.rs` 中 DB 打开/初始化失败使用 `panic!` 导致 Windows 上出现不友好的崩溃对话框
- **High（6 项）**：4 处 `let _ =` 静默吞没数据库操作结果（sentinel 事务提交、chat 删除/写入）、skills.rs `unwrap()` 在非测试代码中、SentinelBar 3 处空 `.catch(() => {})` 吞没事件监听错误
- **Medium（5 项）**：useDueNotify 使用 `console.warn` 而非项目 logger、TypeScript 类型 `Project.tags` 与 Rust 后端不匹配、2 处 `eslint-disable` 绕过 exhaustive-deps、useCodeMirror 文件读取错误静默、memory.rs 2 处锁失败未记录日志
- **Low（3 项）**：logger 使用 `any[]` 类型、App.tsx 未验证 `as ModuleId` 转换、search.rs 静默忽略 prepare/query 失败

## Scope Boundaries

### In Scope

- 修复 2 个 Critical 级 panic!（DB 打开/初始化改为优雅错误处理）
- 修复 6 个 High 级静默错误吞没（sentinel 事务、chat 操作、skills unwrap、SentinelBar catch）
- 修复影响一致性的 Medium 级问题（logger 替换、类型匹配、examine 空 catch、memory.rs 日志）
- 为关键修复路径补充单元测试
- 全套验证：`cargo test` + `cargo clippy` + `tsc` + `vitest` + `npm run build`

### Out of Scope

- 架构级重构（services/tauri.ts 拆分、数据库迁移版本化）
- 性能优化（useChat streaming 高频更新、search 短查询策略）
- 新功能开发
- UI/UX 改进

### Deferred to Follow-Up Work

- useChat streaming 性能优化（ref-based 方案）
- search.rs 全面错误日志
- logger `any[]` → `unknown[]` 类型迁移
- App.tsx ModuleId 验证逻辑

## Key Technical Decisions

### KTD-1: DB 打开失败优雅终止 — 替换 panic! 为 eprintln + process::exit

`lib.rs:54` 的 `panic!("无法打开数据库...")` 在 Windows 上产生不友好的崩溃对话框。改为 `eprintln!` 输出错误到 stderr + `std::process::exit(1)` 产生干净的退出码。Tauri setup 返回 `Err(String)` 会触发系统错误对话框，所以也可以选择返回 Err 让 Tauri 处理。优先方案：返回 `Err(e.to_string())` 让 Tauri 显示原生错误对话框。

### KTD-2: 数据库操作结果不吞没 — let _ = 替换为 log::warn! + 显式处理

4 处关键 `let _ =` 静默吞没数据库操作：
- `sentinel.rs:859` 事务提交失败 → `if let Err(e) = tx.commit() { log::error!("sentinel commit failed: {}", e); }`
- `chat.rs:50` DELETE 失败 → `if let Err(e) = conn.execute(...) { log::warn!("chat clear failed: {}", e); }`
- `chat.rs:126` INSERT 失败 → `if let Err(e) = conn.execute(...) { log::warn!("settings write failed: {}", e); }`
- `lib.rs:86` KB rebuild 失败 → `if let Err(e) = rebuild_kb_index_impl(...) { log::warn!("KB rebuild failed: {}", e); }`

### KTD-3: SentinelBar 空 catch 改为日志记录

`SentinelBar.tsx` 3 处 `.catch(() => {})` 改为 `.catch(e => console.warn('[SentinelBar]', e))`，保持静默但提供调试信息。

### KTD-4: skills.rs unwrap() 改为安全处理

`skills.rs:1019` 的 `chars.next().unwrap()` 在 `strip_markdown_links()` 中，改为 `if let Some(c) = chars.next() { text.push(c); }`。

### KTD-5: useDueNotify console.warn → logger.warn

`useDueNotify.ts:48` 的 `console.warn` 替换为项目统一的 `logger.warn`。

### KTD-6: memory.rs 锁失败添加日志

`memory.rs:57,257` 两处 `state.db.lock().map_err(...)` 前添加 `log::error!("memory lock poisoned")`。

## Implementation Units

### U1. 修复 Critical 级 panic! — DB 打开/初始化优雅错误处理

- **Goal**: 消除 2 个 panic!，改为 Tauri 原生错误对话框
- **Requirements**: 修复 Critical C1/C2
- **Dependencies**: 无
- **Files**:
  - `src-tauri/src/lib.rs` (修改 `setup`：`Connection::open` 和 `init_database` 失败返回 `Err(String)` 而非 panic)
- **Approach**:
  - `Connection::open(&db_path)` 失败：`return Err(format!("无法打开数据库 {}: {}", db_path.display(), e))`
  - `init_database(&conn)` 失败：`return Err(format!("数据库初始化失败: {}", e))`
  - Tauri setup 返回 Err 会自动弹出系统错误对话框，用户能看到明确的错误原因
- **Patterns to follow**: Tauri setup `Err` 返回模式
- **Test scenarios**:
  - Happy path: 数据库正常打开时行为不变
  - Error path: 数据库路径无权限时应用显示错误对话框（非 panic 崩溃）
  - Error path: 数据库文件损坏时应用显示错误对话框
- **Verification**: `cargo test --lib` 通过，`cargo clippy` 零警告

### U2. 修复 High 级静默错误吞没 — 数据库操作结果显式处理

- **Goal**: 4 处 `let _ =` 替换为日志记录
- **Requirements**: 修复 High H1/H2/H3/H4
- **Dependencies**: 无
- **Files**:
  - `src-tauri/src/agent/sentinel.rs` (修改：事务提交失败记录日志)
  - `src-tauri/src/commands/chat.rs` (修改：DELETE/INSERT 失败记录日志)
  - `src-tauri/src/lib.rs` (修改：KB rebuild 失败记录日志)
- **Approach**:
  - sentinel.rs:859：`if let Err(e) = tx.commit() { log::error!("[sentinel] commit failed: {}", e); }`
  - chat.rs:50：`if let Err(e) = conn.execute("DELETE FROM chat_messages", []) { log::warn!("[chat] clear failed: {}", e); }`
  - chat.rs:126：`if let Err(e) = conn.execute("INSERT INTO settings ...") { log::warn!("[chat] settings write failed: {}", e); }`
  - lib.rs:86：`if let Err(e) = rebuild_kb_index_impl(&st) { log::warn!("[boot] KB rebuild failed: {}", e); }`
- **Patterns to follow**: 项目现有 `log::error!`/`log::warn!` 模式
- **Test scenarios**:
  - Happy path: 正常操作行为不变
  - Integration: 日志输出包含错误上下文信息
- **Verification**: `cargo test --lib` 通过，`cargo clippy` 零警告

### U3. 修复 High 级 skills.rs unwrap + SentinelBar 空 catch

- **Goal**: 消除 production 代码中的 unwrap() 和空 catch 块
- **Requirements**: 修复 High H5/H6
- **Dependencies**: 无
- **Files**:
  - `src-tauri/src/commands/skills.rs` (修改 `strip_markdown_links`：unwrap 改为 if let)
  - `src/modules/dashboard/SentinelBar.tsx` (修改：空 catch 改为日志记录)
- **Approach**:
  - skills.rs:1019：`if let Some(c) = chars.next() { text.push(c); }` 替代 `text.push(chars.next().unwrap())`
  - SentinelBar.tsx: `.catch(e => console.warn('[SentinelBar]', e))` 替代 `.catch(() => {})`
- **Patterns to follow**: 项目现有的 if let 安全处理模式
- **Test scenarios**:
  - Happy path: markdown link strip 行为不变
  - Happy path: SentinelBar 事件监听失败时控制台有警告
- **Verification**: `cargo test --lib` 通过，`npx tsc --noEmit` 通过

### U4. 修复 Medium 级一致性问题

- **Goal**: 统一日志工具、修复类型不匹配、添加缺失日志
- **Requirements**: 修复 Medium M1/M2/M3
- **Dependencies**: 无
- **Files**:
  - `src/hooks/useDueNotify.ts` (修改：`console.warn` → `logger.warn`)
  - `src-tauri/src/commands/memory.rs` (修改：2 处锁失败添加 `log::error!`)
  - `src/types/index.ts` (修改：`Project.tags` 类型标注与 Rust 后端一致)
- **Approach**:
  - useDueNotify.ts：`import { logger } from '../utils/logger'; ... logger.warn('[useDueNotify] skipped:', e);`
  - memory.rs:57：`let db = state.db.lock().map_err(|e| { log::error!("[memory] lock poisoned: {}", e); e.to_string() })?;`
  - memory.rs:257：同上
  - types/index.ts：确认 `tags` 字段是否应保留（前端显示需要）或移除（与后端不一致）
- **Patterns to follow**: 项目现有的 logger 模式、memory.rs 其他命令的锁处理模式
- **Test scenarios**:
  - Happy path: useDueNotify 行为不变
  - Happy path: memory 命令正常执行
- **Verification**: `npx tsc --noEmit` 通过，`cargo clippy` 零警告

### U5. 补充关键路径测试

- **Goal**: 为 U1-U4 修复的关键模块补充测试
- **Requirements**: 测试覆盖扩展
- **Dependencies**: U1, U2, U3, U4
- **Files**:
  - `src-tauri/src/commands/bookmarks.rs` (新增 URL 协议校验测试)
  - `src-tauri/src/commands/skills.rs` (新增 strip_markdown_links 边界测试)
  - `src-tauri/src/lib.rs` (新增 DB 打开失败测试)
- **Approach**:
  - bookmarks.rs：测试 `open_external_url` 拒绝 `javascript:`/`file:` 协议
  - skills.rs：测试 `strip_markdown_links` 处理空字符串、无链接、嵌套链接
  - lib.rs：测试 DB 路径不存在时返回错误而非 panic
- **Patterns to follow**: 现有 `test_validate_path_*` 测试风格
- **Test scenarios**:
  - Happy path: 各新增测试通过
  - Edge case: strip_markdown_links 处理边界输入
- **Verification**: `cargo test --lib` 新增测试通过

### U6. 最终验证 — 全套门槛

- **Goal**: 确保所有修复通过完整验证链
- **Requirements**: 0 bug 验收
- **Dependencies**: U1, U2, U3, U4, U5
- **Files**: 无修改
- **Approach**: 依次运行全套验证命令
- **Test scenarios**:
  - `cargo clippy --lib --all-targets -- -D warnings` 零警告
  - `cargo test --lib` 所有测试通过
  - `cargo fmt --check` 格式化通过
  - `npx tsc --noEmit` 零错误
  - `npx vitest run` 所有测试通过
  - `npm run build` 构建成功
- **Verification**: 所有命令退出码 0

## Verification Contract

- `cd src-tauri && cargo clippy --lib --all-targets -- -D warnings` — 零警告
- `cd src-tauri && cargo test --lib` — 所有 Rust 测试通过
- `cd src-tauri && cargo fmt --check` — 格式化通过
- `npx tsc --noEmit` — TypeScript 零错误
- `npx vitest run` — 所有前端测试通过
- `npm run build` — 前端构建成功

## Definition of Done

- 所有 6 个 Implementation Unit 完成
- 2 个 Critical 级 panic! 修复
- 6 个 High 级静默错误吞没修复
- Medium 级一致性问题修复
- 新增测试覆盖关键修复
- Verification Contract 全部门槛通过

## Risks

- U1 修改 lib.rs setup 返回 Err 可能影响 Tauri 启动流程，需验证错误对话框正常显示
- U2 sentinel 事务提交失败后记录日志但不回滚，需确认当前行为是否需要回滚
- U4 `Project.tags` 类型调整可能影响前端显示逻辑，需确认 Rust 后端是否有对应字段

## System-Wide Impact

- **稳定性**: panic! → 优雅错误处理，Windows 用户不再看到崩溃对话框
- **可观测性**: 静默错误 → 日志记录，问题排查更方便
- **一致性**: 统一使用项目 logger、消除 eslint-disable
- **安全性**: unwrap() → if let 安全处理，避免潜在 panic
