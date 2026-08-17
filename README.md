# Personal OS

> 本地优先的个人智能体 · AI 时代极客版

Personal OS 是一款 **Local-first（本地优先）** 的个人操作系统桌面应用，面向 AI 时代的极客与知识工作者。它将项目管理、知识管理、写作、复盘整合为统一的本地工作空间，并通过内置 **Agent 智能体** 实现「主动盯盘、自动整合、统一入口」的智能辅助——从「我记、我问」演进为「它盯、它想、它帮」。

## 核心理念

| 原则 | 说明 |
|------|------|
| **Local-first** | 数据存储在本地 SQLite + 文件系统，不依赖云端 |
| **AI-native** | 内置 **rllm HTTP Provider** 统一适配（OpenAI 兼容 / Anthropic / Gemini / Ollama）；前端**零 Key**（掩码回读），密钥存 OS 钥匙串，全部 LLM 调用收口 Rust `adapter` 层 |
| **Markdown-first** | 所有内容以 `.md` 格式存储，可移植、可版本控制 |
| **主动智能体** | 哨兵主动扫描风险、Dream 自动沉淀记忆、Concierge 统一自然语言入口，知识复利累积 |

## 功能模块（9 个）

| 模块 | 说明 |
|------|------|
| **工作台 Dashboard** | 哨兵健康度总览、今日聚合（逾期/复盘/学习）、番茄钟、周历、倒计时、灵感捕获、可配置分区 |
| **项目计划 Projects** | 三级任务分解（阶段/主任务/子任务）、看板拖拽、甘特、迭代 Backlog、今日/逾期视图 |
| **Skill 管理** | 卡片网格、目录扫描、泳道分类、SOP 编辑与 AI 逆向生成 |
| **写作室 Writing** | 文件树、CodeMirror 6 编辑器、1.5s 自动保存、双向链接、Frontmatter 解析 |
| **每日复盘 Review** | 一键生成当日模板、日期文件树、复盘索引 |
| **在线文档 Online Docs** | 书签分类管理、iframe 内嵌浏览 |
| **记忆库 Memory** | learnings / decisions / strategy_docs 三层知识资产，FTS5 检索 |
| **知识库 Knowledge** | Markdown wiki、反向链接、语义检索（FTS5，阶段 2 可选本地 Embedding） |
| **设置 Settings** | 工作区配置、AI Provider、飞书、MCP、Git 提交推送 |

> 全局能力：`Cmd/Ctrl+K` 跨模块搜索、侧边栏 AI Chat（斜杠命令）、哨兵风险盯盘、Concierge 自然语言规划。

## AI 原生架构

Personal OS 已演进为**本地优先个人智能体**，核心由 Rust 端 Agent Runtime 驱动：

- **哨兵 Sentinel**：跨模块常驻值守。本地规则气压表（零 LLM）+ AI 风险研判（5+1 类风险），建议可一键采纳；前端仅展示，不持有 API Key。
- **Dream 记忆整合**：后台整合对话历史，AI 生成结构化 `learnings` 写入记忆库，实现知识复利。
- **Concierge 统一入口**：自然语言 → 结构化计划 → 项目落库；LLM 不可用时降级为斜杠白名单。
- **adapter 安全边界**：所有 LLM 调用经 `adapter` 层；Key 存 OS 钥匙串（keyring），`settings` 表仅存非敏感配置，永不下发前端。

Agent 能力由 `agent/` 子系统承载：loop_runner（执行）、sentinel（哨兵）、dream（整合）、mcp（工具）、tools（工具定义）。

## 技术栈

- **桌面框架**：Tauri 2（Windows / macOS / Linux）
- **前端**：React 19 + TypeScript（strict）+ Vite 6 + Zustand 5
- **编辑器**：CodeMirror 6（写作室 + 知识库统一，已移除 TipTap 冗余依赖）
- **后端**：Rust + SQLite（rusqlite + FTS5）
- **IPC**：163 个 Tauri 命令；24 张数据表
- **AI 适配**：rllm HTTP Provider（OpenAI 兼容 / Anthropic / Gemini / Ollama），Key 存本机 OS 钥匙串

## 前置要求

| 工具 | 版本 | 用途 |
|:---|:---|:---|
| Rust | ≥ 1.70 | Tauri 后端 |
| Node.js | ≥ 18 | 前端构建 |
| **Windows: Visual Studio 2022 Build Tools** | 17.x | MSVC 链接器 (Windows 必需) |
| macOS: Xcode Command Line Tools | - | 原生编译 |

**Windows 用户**（需要 PowerShell **以管理员身份运行**）：

```powershell
# 1. 安装 VS Build Tools
winget install --id Microsoft.VisualStudio.2022.BuildTools --source winget

# 2. 安装 C++ 桌面开发工作负载
& "C:\Program Files (x86)\Microsoft Visual Studio\Installer\setup.exe" `
  modify --installPath "C:\Program Files\Microsoft Visual Studio\2022\BuildTools" `
  --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended --quiet
```

## 快速开始

```bash
# 安装前端依赖
npm install

# 启动开发服务器（前端 Vite + Tauri）
npm run tauri dev
```

## 项目结构

```
personal-os/
├── src/                    # 前端 React 源码
│   ├── components/         # UI 组件 (layout / common / icons)
│   ├── modules/            # 9 大功能模块
│   ├── stores/             # Zustand 状态管理
│   ├── hooks/              # 自定义 Hooks
│   ├── services/           # Tauri IPC 封装（前端零 Key）
│   ├── types/              # TypeScript 类型
│   └── styles/             # CSS 主题（oklch 令牌 + 暗色 + reduced-motion）
├── src-tauri/              # Rust 后端
│   ├── src/
│   │   ├── main.rs         # 入口
│   │   ├── lib.rs          # Tauri Builder + 命令注册 (163 命令)
│   │   ├── db.rs           # SQLite 初始化 (24 张表)
│   │   ├── commands/       # 模块化命令 (dashboard/projects/skills/memory/reviews/sentinel...)
│   │   ├── agent/          # Agent Runtime (sentinel/dream/concierge/loop_runner/mcp/tools)
│   │   ├── adapter/        # LLM 调用收口层（Key 安全边界）
│   │   └── fs.rs           # 文件系统适配器
│   ├── Cargo.toml
│   └── tauri.conf.json     # Tauri 配置（CSP / 权限最小化）
├── package.json
└── vite.config.ts
```

## 数据层

24 张表，核心：`projects` / `task_phases` / `task_mains` / `task_subs` / `kanban_cards` / `skills` / `sops` / `bookmarks` / `reviews` / `risk_findings` / `sentinel_reports` / `learnings` / `decisions` / `strategy_docs` / `chat_messages` / `dashboard_sections` / `dashboard_cards` / `pomodoro_sessions` / `countdowns` / `task_activity_log`。

## 安全

- CSP 策略收敛（style-src 仍需 nonce 优化，列为技术债）；Isolation Pattern 启用
- 权限最小化（capabilities）
- 文件系统访问经路径校验，防目录遍历
- **前端绝不持有 LLM Key**（脱敏回读），密钥存 OS 钥匙串（keyring crate），所有 AI 调用经 Rust `adapter` 层

## 路线图

| 版本 | 状态 | 重点 |
|------|------|------|
| v1.0 | ✅ 已发布 | 核心功能完成 |
| v1.1 | ✅ 当前版本 | AI Chat 适配器、全局搜索、哨兵/Dream/Concierge 骨架、人性化 UI |
| v1.2 | 📋 规划中 | 今日聚合与知识复利可视化、Concierge v2、语义检索增强 |
| 长期 | 💡 探索 | 阶段 2 本地 Embedding（向量不出本机）、权限矩阵代执行、跨设备同步（轻量捕获页） |

## 开发命令

```bash
npm run tsc        # TypeScript 类型检查
npm run build      # 生产构建
npx vitest run     # 前端测试
cargo test --lib   # Rust 测试
cargo clippy       # Rust 规范检查（目标 0 警告）
```
