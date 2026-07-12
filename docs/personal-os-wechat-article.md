# 我用 Tauri + Rust 造了个本地优先的「个人 OS」：把 AI 塞进每一个工作流

> 当你的项目、知识、写作、复盘散落在五六个 SaaS 里，每天切换成本比实际产出还高的时候，也许该考虑——把操作系统搬到桌面上了。

## 一、为什么需要一个「个人 OS」

过去两年，我的数字生活被切成碎片：

- 项目计划住在 Notion
- 笔记住在 Obsidian
- 代码技能住在本地文件夹
- 写作住在另一个 Markdown 编辑器
- 复盘住在日记本
- AI 助手住在浏览器标签页

每个工具都很好，但它们之间没有共同的「记忆」。我在 Notion 写的项目目标，AI 不知道；我在 Obsidian 里的复盘，项目面板看不到。更关键的是——**数据不在自己手里**。

于是花了三个月，用 Tauri 2 + Rust + React 19 造了一个 17MB 的桌面应用，叫 **Personal OS**。

## 二、它是什么

一句话定义：**Local-first 的 AI 原生个人操作系统**。

| 原则 | 落地方式 |
|------|----------|
| **Local-first** | 数据在本地 SQLite + 文件系统，零云端依赖 |
| **AI-native** | 多 Provider HTTP 直连（Anthropic/OpenAI/Gemini），AI 能力下沉到每个模块 |
| **Markdown-first** | 所有内容 `.md` 存储，可移植、可 git 版本控制 |
| **极简高效** | 一个应用覆盖项目管理 + 知识管理 + 写作 + 复盘 + 记忆库 |

最终产物长这样（8 大模块）：

```
┌────────┬────────────────────────────────────┐
│ 侧边栏  │            主内容区                 │
│ + AI   │  ① 仪表盘  ② 记忆库  ③ 项目计划     │
│ Chat   │  ④ 技能管理 ⑤ 写作室  ⑥ 在线文档    │
│        │  ⑦ 每日复盘 ⑧ 设置                  │
└────────┴────────────────────────────────────┘
```

## 三、八个模块各自做什么

### ① 仪表盘 — 一天的指挥中心

打开应用第一眼。集成项目进度卡、今日待办、番茄钟、倒计时、本周日历、快速操作。底部一条「哨兵栏」做主动盯盘——逾期任务会直接推桌面通知。

### ② 记忆库 — 这是最有意思的一个

这是我重构过一次的板块，故事后面讲。它有四个 Tab：

- **Learnings（学习）**：碎片化知识，标题 + 正文 + 标签
- **Decisions（决策）**：重要决策记录，含理由、备选方案、状态
- **Strategy Docs（战略文档）**：长篇战略思考
- **Knowledge（知识库检索）**：FTS5 全文检索，跨 8 类来源一键跳转

### ③ 项目计划 — 三级任务分解 + AI 拆解

项目 → 阶段 → 主任务 → 子任务。子任务完成率自动汇总成项目进度。配套看板视图（拖拽）、甘特图、今日/逾期时间视图。

**关键能力**：在新建项目表单底部点「🧠 AI 拆解」，输入一句自然语言（"筹备一次线下技术分享"），后端调 AI Provider 返回结构化计划，确认后一键落库为真实项目。

### ④ 技能管理 — 卡片看板

扫描本地 `.md` 技能文件，解析 Frontmatter，按泳道分类展示。支持 GitHub 克隆、内容编辑。每个泳道是一类技能，末端有虚线「+」按钮加新分类。

### ⑤ 写作室 — CodeMirror 6 + 双向链接

文件树 + 编辑器分栏。1.5 秒防抖自动保存，YAML Frontmatter 解析，`[[页面名]]` 双向链接。

### ⑥ 在线文档 — 书签 + AI 标签

分类管理在线书签，iframe 内嵌浏览（支持 X-Frame 的站点）或系统浏览器外链打开。AI 自动打标签、生成摘要。

### ⑦ 每日复盘 — 模板 + 索引

一键生成当日复盘模板（`YYYY-MM/YYYY-MM-DD.md`），按日期组织，SQLite 索引可查。

### ⑧ 设置 — 工作区 + Git

配置 workspace/skills/review 三大根目录。Git 状态显示 + 一键 commit push。

## 四、技术架构：为什么选 Tauri

核心选型：**Tauri 2 + Rust 后端 + React 19 前端**。

```
┌────────────────────────────────────────────────┐
│            Tauri Window (WebView2)              │
│  ┌──────────────────────────────────────────┐   │
│  │            React 19 Frontend             │   │
│  │  Zustand Store + CSS 变量主题系统         │   │
│  └────────────────┬─────────────────────────┘   │
│                   │ invoke() IPC                  │
│  ┌────────────────▼─────────────────────────┐   │
│  │      Rust Backend (Tauri 2 + tokio)      │   │
│  │  ┌──────────┐ ┌──────┐ ┌──────────────┐  │   │
│  │  │ commands │ │  fs  │ │ AI Provider   │  │   │
│  │  │  (60+)   │ │.rs   │ │ HTTP 直连      │  │   │
│  │  └────┬─────┘ └──┬───┘ └──────┬───────┘  │   │
│  │       │          │            │           │   │
│  │  ┌────▼────┐ ┌───▼────┐ ┌────▼────────┐  │   │
│  │  │ SQLite  │ │ 文件系统 │ │ Anthropic/  │  │   │
│  │  │ + FTS5  │ │ .md/.txt│ │ OpenAI/Gemini│  │   │
│  │  └─────────┘ └────────┘ └─────────────┘  │   │
│  └──────────────────────────────────────────┘   │
└────────────────────────────────────────────────┘
```

### 为什么不是 Electron

Electron 应用动辄 100MB+，内存占用几百 MB 起步。Tauri 用系统 WebView，**最终可执行文件 17.55MB**，启动后内存 50MB 左右。

### 为什么 Rust 后端

- **rusqlite 直接写原生 SQL**，不上 ORM——避免抽象层带来的不确定性
- **FTS5 全文检索**内置于 SQLite，零额外依赖
- **路径安全校验**在 Rust 层完成：拒绝 `..`、Canonicalize、workspace_root 边界检查
- **AI Provider 调用收口在后端**——前端绝不持有 API Key

### 为什么不用 UI 组件库

技术栈规范里硬性禁止：**不引 CSS 框架、不引 UI 组件库、不引路由库、不引 ORM**。所有组件自建，主题靠 CSS 变量切换（`--bg`/`--fg`/`--muted`/`--accent`）。

听起来反直觉，但收益是：**包体积小、首屏快、定制自由、没有样式冲突**。

## 五、AI 原生：从一个重构故事说起

这部分是我最想分享的。

### 第一版：Concierge 板块

最初做了一个独立的「Concierge」板块，定位是「自然语言办事入口」——用户输入一句话，AI 生成结构化计划，确认后落库为项目。同时集成 FTS5 知识库检索。

### 问题：架构脱节

上线后发现两个问题：

1. **CLI 检测脱节**：前端还在用 `detectCliTool` 检测本地 CLI 是否安装，但后端早已从 CLI 架构迁移到 HTTP Provider 直连
2. **AI 被困在一个板块里**：用户在项目面板想用 AI 拆解任务，得切到 Concierge 板块；在 Sidebar 聊天得到有价值的内容，没法收藏进知识库

### 重构决策

果断重构：

| 决策 | 做法 |
|------|------|
| **移除 Concierge 板块** | 删除 6 个文件 |
| **AI 下沉到各模块** | Projects 表单加「🧠 AI 拆解」按钮 |
| **新建「记忆库」板块** | 占用编号 2，三表通电（learnings/decisions/strategy_docs） |
| **Sidebar 收藏** | 聊天消息加「📌 收藏」按钮，一键存为 learning |
| **AI 日志复用记忆库** | 不单独建表 |

### FTS5 全文检索的修复

重构中发现 FTS5 索引也有 bug：`rebuild_kb_index` 实际写入了 bookmark 但代码注释没声明；learning/decision/strategy 声明了但没实际写入。一次性修掉，现在索引覆盖 8 类来源：

```rust
// rebuild_kb_index_impl 核心逻辑（简化）
INSERT INTO kb_fts(source_type, source_id, title, body, project_id)
  SELECT 'project', id, title, description, id FROM projects;
INSERT INTO kb_fts(source_type, source_id, title, body, project_id)
  SELECT 'task', id, title, title, project_id FROM task_subs;
INSERT INTO kb_fts(source_type, source_id, title, body, project_id)
  SELECT 'learning', id, title, content, NULL FROM learnings;
// ...共 8 类来源
```

检索时用 `MATCH ? ORDER BY rank`，`snippet()` 函数生成高亮摘要。短中文查询走 LIKE 回退（避免 FTS5 分词问题）。

### 重构后的 AI 能力分布

- **Projects 模块**：🧠 AI 拆解按钮，一句话生成结构化计划
- **Sidebar Chat**：📌 收藏按钮，把有价值的 AI 回复存为 learning
- **记忆库**：FTS5 跨 8 类来源检索，点击命中跳转对应模块
- **后端**：统一 `run_provider_capture` 模板，所有 AI 调用收口

**AI 不再是一个独立板块，而是渗透进每一个工作流的能力。**这才是「AI 原生」该有的样子。

## 六、几个工程细节

### Keep-Alive 模式解决模块切换卡顿

重构前从「项目计划」切到「技能管理」有明显卡顿——每次切换都重新挂载组件、重新拉数据。

改成 Keep-Alive：用 `mountedRef: Set<ModuleId>` 记录已激活模块，**模块首次激活后永不卸载**，非活动模块用 CSS `display: none` 隐藏。

```tsx
// App.tsx 核心逻辑
const mountedRef = useRef<Set<ModuleId>>(new Set([activeModule]));
mountedRef.current.add(activeModule);

const panels = useMemo(() =>
  ALL_MODULE_IDS.map(id => (
    <ModulePanel
      key={id}
      moduleId={id}
      active={id === activeModule}
      mounted={mountedRef.current.has(id)}  // 首次激活后永远 true
    />
  )),
  [activeModule]
);
```

效果：首次进入每个模块有正常的加载开销，**之后切换瞬间完成**。

### 安全架构

| 层 | 措施 |
|----|------|
| CSP | `default-src 'self'; script-src 'self'` |
| 文件系统 | `validate_path()`：拒绝 `..`、Canonicalize、workspace_root 边界 |
| IPC | 60+ 命令显式注册，无动态调用 |
| AI Key | 前端绝不持有，所有调用经 Rust 后端 |

### 测试覆盖

- 前端：58 个 vitest 测试（含 useChat 11 项、ProjectDetail 6 项）
- Rust：44 个 cargo test（含 FTS5 索引全量重建、SQL 注入防护、路径校验）

## 七、不做什么

产品边界和功能同样重要：

- **不做云同步**：数据完全本地化
- **不做多用户协作**：单用户桌面应用
- **不做移动端**：专注桌面体验
- **不自建 AI 模型**：AI 能力通过外部 Provider 适配
- **不做插件系统**：模块固定，避免过度抽象

## 八、最后

这个项目想回答一个问题：**当 AI 成为日常工具，个人操作系统应该长什么样？**

我的答案是：

1. **本地优先**——数据在自己手里，AI 是调用方不是托管方
2. **AI 渗透**——不是一个 AI 板块，而是每个工作流都有 AI 入口
3. **记忆复利**——FTS5 让你「写完即能搜、搜到即能跳」，知识不再沉没
4. **极简单一**——一个 17MB 的应用，替代五六个 SaaS

代码在本地，文章在公众号，数据在 SQLite。

---

**技术栈速查**：Tauri 2 · Rust · React 19 · TypeScript · Vite 6 · Zustand · CodeMirror 6 · rusqlite + FTS5 · Anthropic/OpenAI/Gemini HTTP API

**下一步**：Chat v2 增强、FTS5 增量索引（写即索引）、更多 Provider 适配。

如果你也在折腾类似的本地优先工具，欢迎交流。
