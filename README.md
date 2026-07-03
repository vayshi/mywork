# Personal OS v1.1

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

> ⚠️ 如果 `vswhere` 找不到实例，请手动运行 Visual Studio Installer，选择「Visual Studio BuildTools 2022」→「修改」，勾选「使用 C++ 的桌面开发」。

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
│   ├── components/         # UI 组件
│   │   ├── layout/         # 布局 (Sidebar, Topbar)
│   │   ├── common/         # 通用组件 (ProgressBar)
│   │   └── icons/          # SVG 图标
│   ├── modules/            # 6 大功能模块
│   ├── stores/             # Zustand 状态管理
│   ├── hooks/              # 自定义 Hooks
│   ├── services/           # Tauri IPC 封装
│   ├── types/              # TypeScript 类型
│   └── styles/             # CSS 主题
├── src-tauri/              # Rust 后端
│   ├── src/
│   │   ├── main.rs         # 入口
│   │   ├── lib.rs          # Tauri Builder + Command 注册 (51 个 Commands)
│   │   ├── db.rs           # SQLite 数据库初始化 (8 张表)
│   │   ├── commands.rs     # 全模型 CRUD Commands (Projects/Tasks/Kanban/Skills/Bookmarks/Reviews/Settings)
│   │   └── fs.rs           # 文件系统适配器 (目录树/读写.md/Frontmatter解析)
│   ├── Cargo.toml          # Rust 依赖 (tauri/rusqlite/serde/uuid/chrono)
│   ├── tauri.conf.json     # Tauri 配置
│   └── capabilities/       # 权限声明
├── package.json
├── vite.config.ts
└── tsconfig.json
```

## 数据层

| 数据库表 | 用途 | CRUD Commands |
|:---|:---|:---:|
| `projects` | 项目列表与进度 | 4 |
| `task_phases` | 任务阶段 (Level 1) | 3 |
| `task_mains` | 阶段主任务 (Level 2) | 3 |
| `task_subs` | 子任务 (Level 3) + 进度汇总 | 5 |
| `kanban_cards` | 看板卡片 + 拖拽状态 | 4 |
| `skills` | Skill 元数据缓存 | 2 |
| `bookmarks` | 在线文档书签 | 3 |
| `reviews` | 复盘记录索引 | 2 |
| `settings` | KV 配置存储 | 2 |

## 文件系统命令

| 命令 | 功能 |
|:---|:---|
| `read_directory_tree` | 递归读取目录树 (.md/.txt) |
| `read_text_file` / `write_text_file` | 读写文本文件 |
| `create_directory` | 创建文件夹 |
| `delete_file` | 删除文件或目录 |
| `rename_file` | 重命名 |
| `parse_frontmatter` | 解析 YAML Frontmatter → JSON |
