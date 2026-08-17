# 架构决策记录（ADR）

> 沉淀本仓易长期纠缠的职责边界与并发/子系统决策，避免"双轨"回归。
> 记录内容为**结论 + 依据**，不含实现代码。

---

## 1. 存储双轨：主库（personal-os.db）与 flowix-core 的职责边界

### 背景
项目存在两套长期共存的存储，历史上曾出现"两套都叫 knowledge"的混淆。此处明确硬边界，作为后续所有改动的前置约束。

### 结论（边界铁律）

| 维度 | 主库 `AppState.db`（`personal-os.db`） | flowix-core `AppState.knowledge`（`knowledge/` 目录） |
|---|---|---|
| 引擎 | rusqlite（SQLite，WAL） | Markdown 真源 + `index.db`（FTS 倒排，可重建） |
| 数据形态 | **结构化关系数据** | **非结构化自由文本笔记** |
| 承载内容 | projects / task_phases / skills / decisions / reviews / bookmarks / settings 等业务表 | 用户 Markdown 笔记（memo），含路径式 tag、衍生 frontmatter |
| 真源 | `personal-os.db` 文件本身 | `.md` 文件；`index.db` 仅索引、**可随时重建** |
| 迁移 | schema 迁移由 `db::init_database` 管理 | 无迁移；通过 `reconcile_with_disk_bidirectional` 自愈 |
| 并发控制 | 全局单 `Mutex<Connection>`（见 §2） | `Arc<RwLock<MemoFile>>`，写路径短暂持写锁 |
| 检索入口 | `kb_fts`（FTS5），统一检索入口 | CJK bigram 倒排 / 按 tag 检索 |

### 判定准则（新增/改动时自检）
- **结构化、需跨表 JOIN / 唯一约束 / 报表聚合** → 落主库。
- **自由文本、需保留原文格式、可被用户直接编辑 .md** → 落 flowix-core。
- **检索**：业务数据与笔记共用 `search_kb`（统一检索入口，委托 `kb_fts`）；笔记真源检索走 `search_kb_notes`。二者共享索引，职责互补而非重复。
- **禁止**：把业务结构化数据塞进 Markdown 笔记，或把笔记全文塞进主库业务表。

---

## 2. 全局 DB 锁：并发需求评估（结论：保留单锁，不池化）

### 现状事实
- `AppState.db: Mutex<Connection>`，单连接、启动时 `Connection::open` 一次，`init_database` 建 schema。
- 全仓 185 处 `db.lock()` 调用点，分布于 19 个文件，全部经同一把锁串行化。
- 连接已开启 `PRAGMA journal_mode=WAL; busy_timeout=5000`，可容忍瞬时写冲突。

### 并发需求评估
- 本产品为**单进程桌面应用（Tauri）**，单用户、无多进程/多租户并发写。
- 所有命令经 Tauri command 串行调度，锁竞争窗口极短；WAL + busy_timeout 已兜底跨连接场景。
- 池化（r2d2_sqlite 等）需引入新依赖 + 连接生命周期管理 + 重构 185 处调用点，换取的是**桌面场景几乎不会遇到**的并发吞吐。

### 结论
- **保留现有全局单 `Mutex<Connection>`，不做池化**。
- 标记为"有意设计"而非技术债，避免后续被误判为性能缺陷而盲目重写。
- 例外触发条件（未来若出现任一，再评估池化）：多进程写同一 DB、明确的并发写瓶颈度量、或引入后台长事务任务。

---

## 3. Agent 子系统（Sentinel）过度设计评估

### 背景
复盘指出"按实际调用频率精简 Agent 子系统（尤其默认关闭的 Sentinel）"。

### 评估结论
- Sentinel 为**默认关闭**的主动盯盘功能，含 watcher + 9 个命令 + 前端 UI + 完整测试，`mark_sentinel_dirty` 被 30+ 处写路径调用、前端可见。
- 关闭态零后台开销（`mark_sentinel_dirty` 在 `sentinel_enabled=false` 时直接短路），并非"常驻浪费"。
- 已清理：空函数 `ensure_memory_schema`（已删除）；**无死图标**（`src/components/icons/index.tsx` 全部 11 个图标均被 Sidebar / GlobalSearch / ProjectDetail 引用）。
- 各处 `#[allow(dead_code)]`（adapter::feishu 模块、mcp get_config/contains、capability ALL/is_valid、tools list_tools）均为**测试/防御性工具**，非残留。

### 结论
- **保留 Sentinel**（默认关闭的完整功能，非过度设计残留），仅清除其中确凿的死代码。
- 不因"默认关闭"而删除其能力；后续如需精简，应基于真实调用频率度量而非先验判断。