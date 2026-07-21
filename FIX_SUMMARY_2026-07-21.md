# Personal OS 修复总结（2026-07-21）

依据《CODE_REVIEW_2026-07-21.md》逐项修复。**最终验证全绿**：前端 TSC 0 错、82 测试全过、构建成功；Rust clippy 0 警告 0 错误、229 测试全过。

---

## 最终健康度

| 检查项 | 修复前 | 修复后 |
|:---|:---|:---|
| TypeScript (`tsc --noEmit`) | ✅ 0 错 | ✅ 0 错 |
| 前端测试 (vitest) | ✅ 82 过 | ✅ 82 过 |
| Rust clippy | ❌ 1 error + 11 警告 | ✅ **0 error 0 警告** |
| Rust 测试 (cargo test) | 229 过 | ✅ 229 过 |
| 生产构建 (vite build) | — | ✅ 成功 |
| 编辑器依赖 | CodeMirror + TipTap 双套 | ✅ **仅 CodeMirror**（删 34 包） |

---

## 逐项修复明细

### 🔴 P0（阻塞 CI）
1. **`fs.rs:666` PI 近似值 clippy error** — 测试断言用 `3.14`/`2.71828` 触发 `approximate value of PI/E` lint。改用 `1.25`（非数学常量近似值），lint 消除。
2. **`rllm_provider.rs` 未使用 `ChatProvider` import** — `ChatProvider` trait 提供 `chat_stream_with_tools` 方法，必须留在作用域但 rustc 误报 unused。改为 `use ... ChatProvider as _;` + `#[allow(unused_imports)]` 显式标注。

### 📝 死代码
> 修正评审误判：多数标记为「死代码」的函数（`tools.rs list_tools`、`mcp.rs get_config/contains`、`db.rs mock_knowledge`）实际被单元测试引用。`mock_knowledge` 本就在 `#[cfg(test)]` 下，实现正确。

实际净删：
- `src/utils/date.ts` — 删 `isInWeek`（全工程 0 引用）
- `src/utils/knowledgeMarkdown.ts` — 删 `extractKey`（全工程 0 引用）
- `src/adapter/mod.rs` — 收窄导出，移除仅内部使用的 `ApprovalInstance`
- 更新 `tools.rs`/`mcp.rs` 中 `#[allow(dead_code)]` 注释，澄清「单测在用」的真实原因

### 🔁 重复代码（DRY）
3. **`emit_text` 两份复制** — 提取共享实现到 `src-tauri/src/agent/mod.rs::emit_text`（带 `log_tag` 参数区分日志来源），`loop_runner.rs` 与 `commands/chat.rs` 均改为单行委托。
4. **`read_http_config` 两份近乎一致** — 提取到 `agent/mod.rs::read_http_config`，`loop_runner.rs` 与 `dream.rs` 委托。顺带清理因此产生的两处 `PROVIDER_CONFIG_KEY` 死常量、`RllmProtocol` 改为 test 模块内 import。

### ⏱️ 前端定时器泄漏
5. **`SettingsModule.tsx` 9 处 `setTimeout(()=>setMsg(''),N)`** — 新建 `src/hooks/useTimedMessage.ts`（自动重置定时器 + 卸载清理），替换全部 9 处。消除「卸载后仍 setState」警告与泄漏。
6. **`KnowledgeView.tsx:832` 100ms 竞态** — 改为 `await` 顺序执行；在 `setMissingPage(null)` 前捕获 `pageTitle`，修复闭包取 null 缺陷；去掉脆弱 `setTimeout`。
7. **`Pomodoro.tsx` interval** — 评审误报：`useEffect` 已正确返回 `clearTick` cleanup，暂停/卸载均清理，无需改。

### 🎨 双编辑器统一（重点）
8. **TipTap → CodeMirror**：
   - `useCodeMirror.ts` 新增 `useCodeMirrorEditor`（内容驱动核心 hook，与按文件读盘的 `useCodeMirror` 互补），复用 `insertMarkdown` 工具函数。
   - `KnowledgeModule.tsx` 重写：删 `useEditor`/`EditorContent`/StarterKit/tiptap-markdown，改用 `useCodeMirrorEditor` + `setContent`/`viewRef.state.doc`；工具栏 9 个按钮从 TipTap 命令改为 CodeMirror Markdown 标记插入。
   - 卸载依赖：`@tiptap/pm`、`@tiptap/react`、`@tiptap/starter-kit`、`tiptap-markdown`（共 34 个 npm 包）。
   - 更新 `knowledge.css`、`knowledgeMarkdown.ts` 中的 "Tiptap" 注释为 CodeMirror。
   - **架构收益**：全应用统一为 CodeMirror 一套编辑器，契合「Markdown 为唯一真源」设计；知识库与写作室编辑器体验一致。

### 🤖 clippy 风格（`cargo clippy --fix` + 手工）
9. 自动修复 9 处 + 手工修 4 处：`MemoService::new` 多余 `&mut`、`push_str` 单字符、冗余 closure、`chat.rs` `explicit_counter_loop`（改 `enumerate`）、`feishu.rs` `useless_vec`（改数组字面量）等。

---

## 未处理项（评审中列为 P2 技术债务，不影响正确性）

- 巨型文件拆分：`commands/projects.rs`(2065 行)、`KnowledgeView.tsx`(1339 行)、`SettingsModule.tsx`、`sentinel.rs` — 需独立重构迭代，本次未动以避免引入回归。
- CSP `style-src 'unsafe-inline'`：React/Vite 内联样式依赖，彻底移除需 nonce 方案，列 P2。
- README 数据层/结构章节过时：建议单独重写。
- `AiProvider` trait 抽象（`RllmProvider::execute` 返回不支持）：架构层面的多态取舍，保留现状。

---

## 改动文件清单

**Rust**：`fs.rs`、`adapter/rllm_provider.rs`、`adapter/mod.rs`、`adapter/feishu.rs`、`agent/mod.rs`、`agent/loop_runner.rs`、`agent/dream.rs`、`agent/mcp.rs`、`agent/tools.rs`、`commands/chat.rs`

**前端**：`utils/date.ts`、`utils/knowledgeMarkdown.ts`、`hooks/useCodeMirror.ts`、`hooks/useTimedMessage.ts`(新增)、`modules/settings/SettingsModule.tsx`、`modules/memory/KnowledgeView.tsx`、`modules/knowledge/KnowledgeModule.tsx`、`modules/knowledge/knowledge.css`、`package.json` / `package-lock.json`
