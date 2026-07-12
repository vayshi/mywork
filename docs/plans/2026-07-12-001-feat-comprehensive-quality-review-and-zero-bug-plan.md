---
title: Comprehensive Quality Review and Zero-Bug Verification
date: 2026-07-12
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
execution: code
product_contract_source: ce-plan-bootstrap
origin: docs/plans/2026-07-09-001-refactor-comprehensive-code-quality-plan.md
---

# Comprehensive Quality Review and Zero-Bug Verification

## Goal Capsule

对 Personal OS 项目（Tauri 2 + React 19 + Rust）进行第二轮全面代码质量审查，修复上一轮未覆盖的设计缺陷与潜在 bug，扩展关键模块测试覆盖，最终通过前端 + 后端全部门槛（cargo test、cargo clippy、tsc、vitest）实现 0 bug 验收。本计划在上一轮 [2026-07-09-001](2026-07-09-001-refactor-comprehensive-code-quality-plan.md) 基础上推进，覆盖新发现的 Rust 后端 10 项 + 前端 14 项问题。

## Problem Frame

上一轮（2026-07-09）已修复 15 个 issues（git commit `d025cb3` + `be5a53b`），并独立完成 wiki 模块审查修复 9 个 bug。当前 `cargo clippy`/`cargo test`/`tsc`/`vitest` 全绿（44 + 58 测试通过），但深度二次审查发现 25 个新问题：

- **Rust High（3 项）**：子进程 stdout/stderr 管道死锁、数据库打开失败静默降级到内存库、`open_external_url` 未校验 URL 协议
- **Rust Medium（7 项）**：4 处多表写入未用事务（agent/knowledge/concierge/chat）、N+1 查询（agent.scan_project_risks + projects.get_gantt_data）、AI CLI 无超时、`delete_file` 可删根目录、`get_project_progress` 读命令执行写、wiki ingest 重复实现 provider 调用且 unwrap 锁
- **Rust Low（4 项）**：`extract_json` 字符串内花括号、skills 扫描逐文件加锁、search 短查询策略不一致、`init_database` 每次启动回填
- **前端 High（6 项）**：App.tsx 渲染体内修改 ref、useCodeMirror 卸载未销毁实例、TimeViews 四层 N+1、GlobalSearch 无防抖 + 竞态、useChat 模块级计数器、useNotify 模块级计数器 + setTimeout 未清理
- **前端 Medium（5 项）**：EditorPane 重复实现 useCodeMirror 逻辑、Pomodoro 卸载丢失会话、SentinelBar notify 依赖脆弱、KnowledgeView findPageByPath 重建 + 串行扫描、useAsyncData execute 依赖外部 deps
- **前端 Low（3 项）**：SidebarChat 函数重建、MemoryModule 无意义包装、ConfirmDialog 重复 DOM 查询

## Scope Boundaries

### In Scope

- 修复全部 11 个 High 级问题（Rust 3 + 前端 6，含合并修复）
- 修复影响数据完整性和性能的 Medium 级问题（Rust 事务缺失、N+1、AI 超时、delete_file 保护、wiki DRY；前端 CodeMirror 内存泄漏+DRY、TimeViews N+1、GlobalSearch 防抖、useChat/useNotify 模块级状态）
- 为修复的关键模块补充单元测试（agent 事务、projects.get_gantt_data、TimeViews、useNotify、useCodeMirror）
- 全套验证：`cargo test` + `cargo clippy` + `tsc` + `vitest` + `npm run build`

### Out of Scope

- `extract_json` 字符串内花括号处理（L1，当前 serde_json 失败会安全降级，影响有限）
- `init_database` 每次启动回填优化（L4，性能影响可忽略，0 行 UPDATE 成本极低）
- ConfirmDialog DOM 查询缓存（L3，弹窗内元素极少，无性能问题）
- SidebarChat 函数外提（L1，纯风格优化）
- MemoryModule getItemTitle 包装删除（L2，无功能影响）
- SentinelBar notify 依赖调整（M3，当前稳定，未来再处理）
- KnowledgeView scanAllPages 串行改并行（M4，文件数通常 < 50，影响小）
- useAsyncData execute deps 陷阱（M5，当前调用方都传稳定引用）
- Pomodoro 卸载持久化（M2，Keep-Alive 下不卸载，应用退出时丢失 1 个会话可接受）

### Deferred to Follow-Up Work

- `task_subs.completed`/`status` 双字段长期迁移
- `services/tauri.ts` 按业务域拆分
- 手写 markdown 解析器替换为 crate
- `init_database` 迁移版本化
- `scan_skills_directory` 循环外加锁
- `search_kb`/`search_bookmarks` 短查询策略统一

## Key Technical Decisions

### KTD-1: 子进程管道死锁修复 — stderr 独立线程消费

`adapter::spawn_and_stream` 先消费 stdout 再读 stderr，Linux 管道缓冲 64KB 满后子进程阻塞写 stderr，本进程阻塞读 stdout，形成死锁。修复：将 stderr 读取移到独立 `std::thread::spawn`，与 stdout 并发消费；`child.wait()` 后 `join()` stderr 线程并合并错误输出。

### KTD-2: 数据库打开失败策略 — 终止启动而非静默降级

当前 `Connection::open` 失败后 fallback 到 `open_in_memory()`，用户数据无声丢失。改为 `unwrap_or_else(panic)` 直接终止启动，错误消息包含 db_path + 原始错误，让用户明确知道是权限/磁盘问题。`init_database` 失败同理。Tauri setup 返回 Err 会触发系统错误对话框。

### KTD-3: 多表写入事务化 — 4 处统一用 `unchecked_transaction`

`agent::persist_findings`、`knowledge::rebuild_kb_index_impl`、`concierge::create_project_from_plan_impl`、`chat::run_decompose` 四处多表写入未包裹事务。统一用 `db.transaction()` → `tx.execute(...)` → `tx.commit()` 模式。`persist_findings` 的 DELETE+INSERT 序列、`rebuild_kb_index` 的 DELETE+8 INSERT 序列尤其需要原子性。

### KTD-4: N+1 查询批量化 — 单条 JOIN 替代嵌套循环

- `agent::scan_project_risks` stagnant 检查：N 次 `task_activity_log` 查询 → 1 次 `LEFT JOIN ... GROUP BY task_id` 批量取回所有 in_progress 任务的最后活动时间
- `agent::scan_project_risks` conflict 检查：O(N×R) 嵌套循环 → 预构建 `to_id → Vec<from_id>` HashMap，O(N+E)
- `projects::get_gantt_data`：phase×main×sub 三层 N+1 → 单条 JOIN 一次性取回全部层级，Rust 端按 `phase_id`/`main_id` 分组
- `TimeViews.tsx`：四层嵌套 `Promise.all` → 后端新增 `get_due_subs(view)` 命令，单条 SQL JOIN 返回今日/逾期所有 subs 含 project_title

### KTD-5: CodeMirror 生命周期修复 — 卸载销毁 + EditorPane 复用 Hook

`useCodeMirror` cleanup 仅设 `cancelled = true`，未 `viewRef.current.destroy()`，CodeMirror EditorView 及 DOM 监听器、定时器泄漏。修复：cleanup 中销毁 view。同时 `EditorPane` 重新实现了 useCodeMirror 全部逻辑（~80 行重复），改为复用 hook，通过 `onContentChange` 回调注入自动保存逻辑。

### KTD-6: 模块级状态迁移到 ref — useChat + useNotify

`useChat` 的 `msgCounter` 和 `useNotify` 的 `idCounter` 是模块级 `let` 变量，多实例/HMR 下冲突。迁移到 `useRef` 在组件实例内维护。`useNotify` 的 `setTimeout` 在 cleanup 中 `clearTimeout`，防止卸载后 setState。

### KTD-7: AI CLI 超时机制 — spawn_and_stream 加 5 分钟 kill

`spawn_and_stream` 无超时，AI CLI 挂起时 `spawn_blocking` 永久阻塞。在 stdout 读取循环中检查 `Instant::now() - start > Duration::from_secs(300)`，超时后 `child.kill()` 并返回错误。

### KTD-8: URL 协议白名单 — open_external_url 只允许 http/https

`open::that(&url)` 接受任意协议，`file://`/`javascript:`/`ms-settings:` 均可触发。添加 `url.to_lowercase().starts_with("http://") || starts_with("https://")` 校验，不通过返回错误。

### KTD-9: delete_file 根目录保护 — 拒绝删除 allowed_roots 本身

`validate_path_any_root` 会通过根目录自身的校验。在 `delete_file` 中遍历 `allowed_roots`，若 `safe == root` 则返回错误「禁止删除工作区根目录」。

### KTD-10: wiki ingest DRY — 删除 run_provider_capture_simple

`wiki/ingest.rs::run_provider_capture_simple` 与 `adapter::run_provider_capture` 逻辑几乎完全一致，且 ingest 版本用 `.lock().unwrap()` 在 Mutex 中毒时会二次 panic。删除 ingest 版本，直接调用 adapter 的统一函数（已用 `map_err` 优雅处理锁中毒）。

### KTD-11: get_project_progress 不污染 updated_at — 读命令只更新 progress

当前 `UPDATE projects SET progress=?1, updated_at=?2` 在每次轮询时更新 `updated_at`，导致「按最后修改时间排序」失真。改为 `UPDATE projects SET progress=?1 WHERE id=?2`，不触碰 `updated_at`。

### KTD-12: GlobalSearch 防抖 + 竞态取消 — 250ms 防抖 + cancelled 标志

`search(query)` 每次变化直接调后端，快速输入产生大量并发 IPC + 旧结果覆盖新结果。加 250ms `setTimeout` 防抖 + `cancelled` 标志取消旧请求。`useEffect` 依赖仅 `[query]`，内部函数用 ref 或内联避免闭包过期。

### KTD-13: App.tsx 渲染纯函数化 — ref 修改移入 useEffect

`mountedRef.current.add(activeModule)` 在渲染体内执行违反 React 19 并发渲染纯函数原则。移入 `useEffect([activeModule])`，`mountedRef` 在首次渲染时已含初始值，后续 effect 在 commit 前更新，不影响 `panels` useMemo 正确性。

## Implementation Units

### U1. 修复 Rust High 级安全问题（管道死锁 + DB 降级 + URL 协议）

- **Goal**: 消除 3 个 High 级风险：子进程管道死锁、数据库静默降级、URL 协议未校验
- **Requirements**: 修复安全漏洞 High H1/H2/H3
- **Dependencies**: 无
- **Files**:
  - `src-tauri/src/adapter/mod.rs` (修改 `spawn_and_stream`：stderr 独立线程 + 5 分钟超时)
  - `src-tauri/src/lib.rs` (修改 `setup`：`Connection::open` 失败 panic 而非 fallback)
  - `src-tauri/src/commands/bookmarks.rs` (修改 `open_external_url`：URL 协议白名单)
- **Approach**:
  - `spawn_and_stream`：在 `child.spawn()` 后 `take` stderr，`std::thread::spawn` 读取到 `String`；主线程消费 stdout；`child.wait()` 后 `join()` stderr 线程。在 stdout 循环中检查 `start.elapsed() > Duration::from_secs(300)`，超时 `child.kill()` 并返回错误
  - `lib.rs` setup：`Connection::open(&db_path).unwrap_or_else(|e| panic!("无法打开数据库 {}: {}", db_path.display(), e))`，`init_database(&conn).expect("数据库初始化失败")`
  - `open_external_url`：`let lower = url.to_lowercase(); if !lower.starts_with("http://") && !lower.starts_with("https://") { return Err(...) }`
- **Patterns to follow**: Rust 标准库 `std::thread::spawn` + `JoinHandle` 模式；现有 `open::that` 调用
- **Test scenarios**:
  - Happy path: `spawn_and_stream` 正常执行，stdout 行回调触发，stderr 内容在错误信息中
  - Error path: 子进程 stderr 输出 > 64KB 时不死锁（验证 stdout 仍正常消费）
  - Error path: 子进程超时 5 分钟后被 kill，返回超时错误
  - Happy path: 数据库正常打开时行为不变
  - Error path: 数据库路径无权限时应用启动失败并显示明确错误（非静默降级）
  - Error path: `open_external_url("javascript:alert(1)")` 返回错误
  - Error path: `open_external_url("file:///etc/passwd")` 返回错误
  - Happy path: `open_external_url("https://github.com")` 正常打开
- **Verification**: `cargo test --lib` 通过，`cargo clippy` 零警告

### U2. 修复 Rust 事务缺失 + delete_file 根目录保护 + get_project_progress

- **Goal**: 保证多表写入原子性；防止删除工作区根；读命令不污染 updated_at
- **Requirements**: 修复数据完整性 Medium M2/M5/M6
- **Dependencies**: 无
- **Files**:
  - `src-tauri/src/agent.rs` (修改 `persist_findings`：包裹 `unchecked_transaction`)
  - `src-tauri/src/commands/knowledge.rs` (修改 `rebuild_kb_index_impl`：包裹事务)
  - `src-tauri/src/commands/concierge.rs` (修改 `create_project_from_plan_impl`：包裹事务)
  - `src-tauri/src/commands/chat.rs` (修改 `run_decompose`：包裹事务)
  - `src-tauri/src/fs.rs` (修改 `delete_file`：拒绝删除 allowed_roots 本身)
  - `src-tauri/src/commands/projects.rs` (修改 `get_project_progress`：不更新 updated_at)
- **Approach**:
  - 事务模式：`let tx = db.transaction()?; tx.execute(...)?; ...; tx.commit()?;`
  - `delete_file`：`for root in &roots { if safe == *root { return Err("禁止删除工作区根目录".into()) } }`
  - `get_project_progress`：`db.execute("UPDATE projects SET progress=?1 WHERE id=?2", params![pct, project_id])?`（移除 updated_at 字段）
- **Patterns to follow**: rusqlite `Transaction` + `commit` 模式
- **Test scenarios**:
  - Happy path: `persist_findings` 正常写入 findings + 关系
  - Error path: `persist_findings` 中途 INSERT 失败时 DELETE 不生效（事务回滚）
  - Happy path: `rebuild_kb_index` 正常重建 FTS 索引
  - Error path: `rebuild_kb_index` 中途失败时原索引不变
  - Happy path: `create_project_from_plan` 正常创建 project + phases + mains + subs
  - Error path: `create_project_from_plan` 第 3 个 phase 失败时前 2 个不残留
  - Happy path: `delete_file` 正常删除子目录
  - Error path: `delete_file(workspace_root)` 返回错误
  - Happy path: `get_project_progress` 返回正确百分比
  - Integration: 多次调用 `get_project_progress` 不改变 `projects.updated_at`
- **Verification**: `cargo test --lib` 通过，`cargo clippy` 零警告

### U3. 修复 Rust N+1 查询 + wiki DRY

- **Goal**: 消除 agent.scan_project_risks 和 projects.get_gantt_data 的 N+1；合并 wiki ingest 重复实现
- **Requirements**: 修复性能 Medium M3/M4/M1
- **Dependencies**: 无
- **Files**:
  - `src-tauri/src/agent.rs` (修改 `scan_project_risks`：stagnant 批量查询 + conflict HashMap)
  - `src-tauri/src/commands/projects.rs` (修改 `get_gantt_data`：单条 JOIN 替代三层 N+1)
  - `src-tauri/src/wiki/ingest.rs` (删除 `run_provider_capture_simple`，改用 `crate::adapter::run_provider_capture`)
- **Approach**:
  - `scan_project_risks` stagnant：单次 `LEFT JOIN (SELECT task_id, MAX(changed_at) AS last FROM task_activity_log GROUP BY task_id) tal ON tal.task_id = ts.id WHERE ts.status='in_progress' AND (tal.last IS NULL OR tal.last < datetime('now','localtime','-7 days'))`
  - `scan_project_risks` conflict：预构建 `HashMap<String, Vec<String>>` from `relations`，O(N+E) 查找
  - `get_gantt_data`：单条 JOIN 查询 `task_subs JOIN task_mains JOIN task_phases WHERE tp.project_id=?1 ORDER BY ...`，Rust 端用 `HashMap<String, Phase>` 分组
  - wiki ingest：`use crate::adapter::run_provider_capture; let ai_output_raw = run_provider_capture(provider, &prompt, on_progress).await?;`，删除 `run_provider_capture_simple` 函数和 `use std::sync::{Arc, Mutex}` 导入
- **Patterns to follow**: SQL JOIN + Rust HashMap 分组模式；现有 `run_provider_capture` 调用风格
- **Test scenarios**:
  - Happy path: `scan_project_risks` 返回结果与原实现一致
  - Integration: 100 个 in_progress 任务时 stagnant 检查只产生 1 次 SQL 查询（非 100 次）
  - Happy path: `get_gantt_data` 返回完整 phase/main/sub 层级
  - Integration: `get_gantt_data` 对 5 phase × 10 main × 10 sub 项目只产生 1 次 SQL 查询
  - Happy path: `ingest_source` 正常调用 AI + 解析 + 写入
  - Error path: AI provider 错误正确传播（不 panic）
- **Verification**: `cargo test --lib` 通过，`cargo clippy` 零警告

### U4. 修复前端 React 反模式（App.tsx + useChat + useNotify）

- **Goal**: 消除渲染体内修改 ref、模块级可变状态、setTimeout 未清理
- **Requirements**: 修复前端 High H1/H5/H6
- **Dependencies**: 无
- **Files**:
  - `src/App.tsx` (修改：`mountedRef.current.add` 移入 `useEffect`)
  - `src/hooks/useChat.ts` (修改：`msgCounter` 迁移到 `useRef`，`newId` 用 `useCallback`)
  - `src/hooks/useNotify.tsx` (修改：`idCounter` 迁移到 `useRef`，`setTimeout` 在卸载时清理)
- **Approach**:
  - App.tsx：删除渲染体内的 `mountedRef.current.add(activeModule)`，新增 `useEffect(() => { mountedRef.current.add(activeModule); }, [activeModule])`
  - useChat.ts：`const msgCounterRef = useRef(0); const newId = useCallback(() => { msgCounterRef.current += 1; return \`msg-${Date.now()}-${msgCounterRef.current}\` }, [])`，删除模块级 `let msgCounter = 0` 和 `function newId()`
  - useNotify.tsx：`const idCounterRef = useRef(0); const timersRef = useRef<Set<ReturnType<typeof setTimeout>>>(new Set())`，`notify` 内 `idCounterRef.current += 1`，`timersRef.current.add(timer)`，`useEffect(() => () => { timersRef.current.forEach(clearTimeout); timersRef.current.clear() }, [])`
- **Patterns to follow**: React 19 ref + useCallback 模式；标准 timer cleanup 模式
- **Test scenarios**:
  - Happy path: App.tsx Keep-Alive 行为不变，切换模块后 `mountedRef` 正确更新
  - Happy path: useChat 消息 ID 生成正常，唯一性保持
  - Happy path: useNotify 通知显示和 4 秒后自动消失
  - Edge case: NotifyProvider 卸载后所有 timer 清理，无 setState 警告
  - Edge case: 多次快速触发 notify 不产生 ID 冲突
- **Verification**: `npx tsc --noEmit` 通过，`npx vitest run` 通过，useChat 测试保持通过

### U5. 修复前端 CodeMirror 内存泄漏 + EditorPane DRY

- **Goal**: 消除 CodeMirror 实例泄漏；EditorPane 复用 useCodeMirror 消除 ~80 行重复
- **Requirements**: 修复前端 High H2 + Medium M1
- **Dependencies**: 无
- **Files**:
  - `src/hooks/useCodeMirror.ts` (修改：cleanup 中 `viewRef.current.destroy()`；新增 `onContentChange` 回调参数)
  - `src/modules/writing/EditorPane.tsx` (修改：复用 `useCodeMirror`，删除重复逻辑，保留自动保存)
  - `src/modules/review/ReviewModule.tsx` (验证：现有调用兼容新签名)
- **Approach**:
  - useCodeMirror.ts：签名改为 `useCodeMirror(filePath: string, onContentChange?: (content: string) => void)`；在 `updateListener` 中调用 `onContentChange(doc.toString())`；cleanup 增加 `if (viewRef.current) { viewRef.current.destroy(); viewRef.current = null }`
  - EditorPane.tsx：删除内部 EditorView 创建逻辑（L33-110），改为 `const { editorRef, viewRef, insertMd } = useCodeMirror(filePath, handleContentChange)`；`handleContentChange` 内实现防抖自动保存（1500ms）+ wordCount 更新 + isDirty 标记
- **Patterns to follow**: 现有 useCodeMirror 的 EditorView 初始化模式；EditorPane 现有自动保存防抖模式
- **Test scenarios**:
  - Happy path: EditorPane 加载文件、编辑、自动保存行为不变
  - Happy path: ReviewModule 编辑、保存行为不变
  - Edge case: 切换 filePath 时旧实例销毁，新实例创建
  - Edge case: 组件卸载时 EditorView.destroy() 被调用（无内存泄漏）
  - Integration: 自动保存防抖仍为 1500ms
- **Verification**: `npx tsc --noEmit` 通过，`npx vitest run` 通过

### U6. 修复前端 TimeViews N+1 + GlobalSearch 防抖

- **Goal**: 消除 TimeViews 四层嵌套 Promise.all；GlobalSearch 加防抖 + 竞态取消
- **Requirements**: 修复前端 High H3/H4
- **Dependencies**: 无
- **Files**:
  - `src-tauri/src/commands/projects.rs` (新增 `get_due_subs` 命令：单条 JOIN 查询今日/逾期 subs 含 project_title)
  - `src-tauri/src/lib.rs` (注册 `get_due_subs`)
  - `src/services/tauri.ts` (新增 `getDueSubs` IPC 封装)
  - `src/types/index.ts` (新增 `DueSub` 类型)
  - `src/modules/projects/TimeViews.tsx` (重构 `loadData`：单次 `getDueSubs` 调用)
  - `src/components/common/GlobalSearch.tsx` (修改 `useEffect`：250ms 防抖 + cancelled 标志)
- **Approach**:
  - `get_due_subs` Rust 命令：`SELECT ts.id, ts.main_id, ts.title, ts.assignee, ts.start_date, ts.due_date, ts.completed, ts.status, ts.priority, ts.tags, ts.sort_order, p.title AS project_title FROM task_subs ts JOIN task_mains tm ON ts.main_id = tm.id JOIN task_phases tp ON tm.phase_id = tp.id JOIN projects p ON tp.project_id = p.id WHERE ts.due_date IS NOT NULL AND (view='today' AND date(ts.due_date)=date('now','localtime')) OR (view='overdue' AND date(ts.due_date) < date('now','localtime') AND ts.status != 'done')`
  - TimeViews.tsx：`async function loadData() { try { const subs = await getDueSubs(view); setItems(subs); } catch (e) { notify(\`加载失败: ${e}\`); } }`
  - GlobalSearch.tsx：`useEffect` 内 `let cancelled = false; const timer = setTimeout(async () => { ... if (cancelled) return; ... }, 250); return () => { cancelled = true; clearTimeout(timer) }`
- **Patterns to follow**: 现有 `getTaskSubs` JOIN 查询模式；React 标准 `setTimeout` 防抖模式
- **Test scenarios**:
  - Happy path: TimeViews 'today' 视图正确显示今日到期 subs
  - Happy path: TimeViews 'overdue' 视图正确显示逾期 subs
  - Integration: 10 项目 × 5 phase × 5 main × 5 sub 时 TimeViews 只产生 1 次 IPC（非 311 次）
  - Happy path: GlobalSearch 输入 "test" 后 250ms 触发搜索
  - Edge case: 快速输入 "test123" 只触发 1 次搜索（非 7 次）
  - Edge case: 输入 "test" 后立即输入 "test1" 时，"test" 的旧结果不覆盖 "test1"
- **Verification**: `cargo test --lib` 通过，`npx tsc --noEmit` 通过，`npx vitest run` 通过

### U7. 扩展测试覆盖 — 关键修复模块

- **Goal**: 为 U1-U6 修复的关键模块补充单元测试，验证修复行为
- **Requirements**: 测试覆盖扩展
- **Dependencies**: U1, U2, U3, U4, U5, U6
- **Files**:
  - `src-tauri/src/commands/bookmarks.rs` (新增 `test_open_external_url_rejects_javascript`、`test_open_external_url_rejects_file_protocol`、`test_open_external_url_allows_https`)
  - `src-tauri/src/agent.rs` (新增 `test_persist_findings_transactional_rollback`、`test_scan_risks_stagnant_batch_query`)
  - `src-tauri/src/commands/projects.rs` (新增 `test_get_project_progress_no_updated_at_change`、`test_get_due_subs_today`、`test_get_due_subs_overdue`)
  - `src/hooks/useNotify.test.tsx` (新建：`test_notify_auto_dismiss_4s`、`test_notify_clear_on_unmount`、`test_notify_unique_ids`)
  - `src/hooks/useCodeMirror.test.tsx` (新建：`test_destroy_on_unmount`、`test_on_content_change_callback`)
- **Approach**:
  - Rust 测试：用内存 SQLite + 临时目录，验证事务回滚、URL 拒绝、progress 不更新 updated_at 等
  - 前端测试：`@testing-library/react` + `renderHook`，验证 timer 清理、回调触发、实例销毁
- **Patterns to follow**: 现有 `test_kb_search_*`、`test_validate_path_*` 测试风格
- **Test scenarios**:
  - Happy path: 各新增测试通过
  - Edge case: 事务回滚测试模拟 INSERT 失败，验证数据未持久化
- **Verification**: `cargo test --lib` 新增测试通过，`npx vitest run` 新增测试通过

### U8. 最终验证 — 全套门槛 + 构建冒烟

- **Goal**: 确保所有修复通过完整验证链
- **Requirements**: 0 bug 验收
- **Dependencies**: U1, U2, U3, U4, U5, U6, U7
- **Files**: 无修改
- **Approach**: 依次运行全套验证命令，确认零错误
- **Test scenarios**:
  - `cargo clippy --lib --all-targets -- -D warnings` 零警告
  - `cargo test --lib` 所有测试通过（含新增）
  - `npx tsc --noEmit` 零错误
  - `npx vitest run` 所有测试通过（含新增）
  - `npm run build` 构建成功
  - `cargo fmt --check` 格式化检查通过
- **Verification**: 所有命令退出码 0

## Verification Contract

- `cd src-tauri && cargo clippy --lib --all-targets -- -D warnings` — 零警告
- `cd src-tauri && cargo test --lib` — 所有 Rust 测试通过（≥ 44 + 新增）
- `cd src-tauri && cargo fmt --check` — 格式化通过
- `npx tsc --noEmit` — TypeScript 零错误
- `npx vitest run` — 所有前端测试通过（≥ 58 + 新增）
- `npm run build` — 前端构建成功
- 手动验证：EditorPane 编辑/保存、TimeViews 今日/逾期视图、GlobalSearch 防抖

## Definition of Done

- 所有 8 个 Implementation Unit 完成
- 11 个 High 级问题全部修复（Rust 3 + 前端 6，含 CodeMirror 合并修复）
- 关键 Medium 级问题修复（Rust 事务 4 处、N+1 2 处、AI 超时、delete_file 保护、wiki DRY；前端 TimeViews N+1、GlobalSearch 防抖、useChat/useNotify 模块级状态）
- 新增测试覆盖关键修复模块
- Verification Contract 全部门槛通过
- 无新增 `as any`、未使用 import、死代码
- `cargo clippy` + `tsc` 零警告/错误

## Risks

- U1 管道死锁修复涉及多线程，stderr 线程 `join` 时机不当可能阻塞；需确保 `child.wait()` 后立即 join
- U2 事务包裹后，`?` 提前返回的代码路径需改为 `tx.execute(...)?` 在 commit 前的错误都会自动回滚（ rusqlite Transaction Drop 时自动 rollback）
- U3 `get_gantt_data` 单条 JOIN 返回的扁平数据需正确分组，分组逻辑错误会导致层级混乱
- U5 EditorPane 复用 useCodeMirror 后，自动保存防抖逻辑需正确注入 `onContentChange`，否则保存行为变化
- U6 `get_due_subs` SQL 查询需正确处理 timezone（`datetime('now','localtime')`），否则今日/逾期判定错误

## System-Wide Impact

- **数据完整性**：4 处多表写入事务化后，崩溃时不再残留不完整数据
- **性能**：N+1 查询批量化后，大型项目（100+ 任务）的扫描和 Gantt 加载显著加速
- **安全**：URL 协议白名单 + delete_file 根目录保护减少攻击面
- **稳定性**：数据库不再静默降级，AI CLI 超时防止线程池耗尽
- **内存**：CodeMirror 实例正确销毁，useNotify timer 清理
