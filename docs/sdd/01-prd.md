# 01 — 产品需求文档 (PRD)

> Personal OS | 更新日期: 2026-08-02（原稿 2025-07-05，已大幅重写以反映 AI 原生改造）

## 1. 产品定位

**Personal OS** 是一款 **Local-first（本地优先）** 的个人智能体桌面应用，面向 AI 时代的极客与知识工作者。它将项目管理、知识管理、写作、复盘整合为统一的本地工作空间，并通过内置 **Agent 智能体** 实现主动盯盘、自动整合、统一入口的智能辅助。

### 核心理念

| 原则 | 说明 |
|------|------|
| **Local-first** | 数据存储在本地 SQLite + 文件系统，不依赖云端 |
| **AI-native** | 内置 **rllm HTTP Provider** 统一适配（anthropic / openai 兼容 / gemini / ollama）；前端零 Key，全部 LLM 调用收口 Rust `adapter` 层 |
| **Markdown-first** | 所有内容以 `.md` 格式存储，可移植、可版本控制 |
| **主动智能体** | 从「我记、我问」演进为「它盯、它想、它帮」：哨兵主动扫描、Dream 自动沉淀、Concierge 统一入口，知识复利累积 |

## 2. 目标用户

- **个人开发者 / 极客**：需要一个统一的本地工作空间管理项目和知识
- **知识工作者**：日常使用 Markdown 写作、需要复盘习惯
- **AI 工具使用者**：已配置 LLM Provider（OpenAI / Anthropic / Gemini / 本地 Ollama 等），希望在桌面应用内统一调用

## 3. 核心功能模块（9 个）

### 3.1 工作台 Dashboard (`dashboard`)

| 功能 | 描述 |
|------|------|
| 哨兵健康度总览 | 本地规则气压表（零 LLM），展示工作健康度与需关注项目数 |
| 今日聚合 | 跨模块汇聚：逾期任务 + 待写复盘 + 待确认学习，一键跳转 |
| 番茄钟 | 专注计时，按日统计 |
| 周历 / 倒计时 | 临近截止可视化 |
| 灵感捕获 / 可配置分区 | 速记 + 用户自定义卡片分区 |

### 3.2 项目计划 (`projects`)

| 功能 | 描述 |
|------|------|
| 三级任务分解 | 阶段 (Phase) → 主任务 (Main) → 子任务 (Sub) |
| 进度自动汇总 | 子任务完成率自动汇总为项目进度百分比 |
| 看板 / 甘特 / 迭代 Backlog | 拖拽看板、时间轴、迭代视图、按优先级排序的未完成任务 |
| 今日 / 逾期视图 | 跨项目聚合待处理项 |

### 3.3 Skill 管理 (`skills`)

| 功能 | 描述 |
|------|------|
| 卡片网格展示 | 展示 Skill 元数据（标题、摘要、标签） |
| 目录扫描 | 递归扫描 `skills_root` 目录的 `.md` 文件，解析 Frontmatter |
| 泳道分类 | 自定义分类泳道（skill_categories）+ 拖拽重排 |
| 内容 / SOP 编辑 | 编辑 Skill / SOP 内容；AI 逆向生成 SOP（generate_sop_from_skill） |

### 3.4 写作室 (`writing`)

| 功能 | 描述 |
|------|------|
| 文件树 | 递归展示工作区目录树（`.md` / `.txt`） |
| CodeMirror 6 编辑器 | Markdown 语法高亮、自动补全、搜索 |
| 自动保存 | 1.5s 防抖自动保存到文件 |
| 双向链接 | `[[页面名]]` 语法，支持反向链接查找 |

### 3.5 每日复盘 (`review`)

| 功能 | 描述 |
|------|------|
| 模板生成 | 一键生成当日复盘模板（`YYYY-MM/YYYY-MM-DD.md`） |
| 日期文件树 | 按日期组织复盘文件 |
| 复盘索引 | SQLite 记录复盘日期、文件路径、使用的模板 |

### 3.6 在线文档 (`online-docs`)

| 功能 | 描述 |
|------|------|
| 书签管理 | 分类管理在线文档书签，CRUD 操作 |
| 内嵌浏览 | iframe 加载外部页面 |

### 3.7 记忆库 (`memory`)

| 功能 | 描述 |
|------|------|
| 学习记录 learnings | AI（Dream）或手动沉淀的结构化学习，FTS5 检索 |
| 决策记录 decisions | 带状态（active/superseded/archived）的决策资产 |
| 策略文档 strategy_docs | 长期策略沉淀 |

### 3.8 知识库 (`knowledge`)

| 功能 | 描述 |
|------|------|
| Markdown wiki | 双向链接、反向链接面板 |
| 语义检索 | FTS5 关键词检索（阶段 2 可选本地 Embedding） |

### 3.9 环境设置 (`settings`)

| 功能 | 描述 |
|------|------|
| 工作区配置 | 设置 workspace_root / skills_root / review_root / writing_root 路径 |
| AI Provider 配置 | cc-switch 预设选择 + Base URL/API Key/模型；连通性测试（test_provider_connection） |
| 飞书集成 | App ID / App Secret 配置 + 连通性测试 |
| MCP 管理 | Server 增删、stdio/SSE/HTTP 传输配置、工具聚合列表 |
| 哨兵 / Dream | 哨兵开关（set_sentinel_enabled）、Dream 间隔与开关 |
| Git 状态 / 提交推送 | 分支、变更数、一键 `git add . && commit && push` |

### 3.10 全局功能

| 功能 | 描述 |
|------|------|
| 全局搜索 | `Cmd+K` / `Ctrl+K` 唤起，跨项目/任务/Skill/知识搜索 |
| 侧边栏 AI Chat | 内置 Chat 面板，支持斜杠命令和 AI 对话 |
| 哨兵盯盘 | 跨模块风险扫描 + AI 研判 + 一键采纳 |
| Concierge | 统一自然语言入口，替代固定斜杠命令 |

## 4. AI 原生架构

Personal OS 已演进为**本地优先个人智能体**，核心由 Rust 端 Agent Runtime 驱动（详见《AI 原生改造研究交付》）：

| 组件 | 定位 | 关键约束 |
|------|------|----------|
| **哨兵 Sentinel** | 跨模块常驻值守，本地气压表（零 LLM）+ AI 风险研判（5+1 类） | 只建议不代执行；AI 失败退化为纯本地规则；用户可关闭（关闭后零后台开销） |
| **Dream 记忆整合** | 后台整合对话历史 → 结构化 `learnings` | 默认关闭，避免盲目消耗配额 |
| **Concierge** | 统一自然语言入口（concierge_plan → create_project_from_plan） | LLM 不可用降级为斜杠白名单 |
| **Agent Loop** | loop_runner 工具调用迭代（工具 → 结果 → 再调用），工具记录入 tool_calls_log | 成本/用量可统计 |
| **MCP 工具** | rmcp client 接入外部 MCP Server（stdio/SSE/HTTP） | Server 配置本地化 |
| **adapter** | 所有 LLM 调用收口层（rllm HTTP Provider + Feishu SDK） | Key 仅存 `settings` 表，前端零 Key |

Agent 能力由 `agent/` 子系统承载：loop_runner（执行）、sentinel（哨兵）、dream（整合）、mcp（工具）、tools（工具定义）、types（消息类型）。

**强制红线**：任何 LLM 调用必须经 `adapter`；Key 永不下发前端。

## 5. 非功能需求

| 维度 | 要求 |
|------|------|
| **性能** | 首屏加载 < 1.5s；模块懒加载；动画 60fps |
| **安全** | CSP 策略；文件系统路径校验（防目录遍历）；权限最小化；前端零 LLM Key |
| **兼容性** | Windows / macOS / Linux 三平台 |
| **数据安全** | 本地 SQLite + 文件系统，无云端依赖 |
| **可维护性** | TypeScript strict 模式；Rust clippy 零警告 |
| **打包大小** | < 15MB（不含 WebView2 运行时） |
| **窗口** | 默认 1280x800，最小 1024x680，可缩放 |

## 6. 不做什么 (Out of Scope)

- **不做云同步**（探索中：轻量捕获页 / Git 同步作为本地优先的延伸）
- **不做多用户协作**：单用户桌面应用
- **不做移动端原生**：专注桌面端（Tauri mobile entry point 保留但不主动开发；探索单文件 HTML 捕获页补位）
- **不自建 AI 模型服务**：AI 能力通过外部 LLM HTTP API（OpenAI 兼容 / Anthropic / Gemini / Ollama）适配，不自建模型
- **模块可扩展**：已突破「6 大模块固定」，现为 9 模块，新增模块按需求迭代

## 7. 版本路线

| 版本 | 状态 | 重点 |
|------|------|------|
| v1.0 | ✅ 已发布 | 核心功能完成 |
| v1.1 | ✅ 当前版本 | AI Chat 适配器、全局搜索、哨兵/Dream/Concierge 骨架、人性化 UI 优化 |
| v1.2 | 📋 规划中 | 今日聚合视图、知识复利可视化、Concierge v2、语义检索增强 |
| 长期 | 💡 探索 | 阶段 2 本地 Embedding（向量不出本机）、权限矩阵代执行、跨设备同步 |
