# 02 — 技术栈规范

> Personal OS v1.1.0 | 更新日期: 2025-07-05

## 技术栈锁定表

任何依赖变更必须先更新本文档，并在 PR 中说明变更理由。

### 前端 (Frontend)

| 技术 | 版本约束 | 用途 | 不可替换 |
|------|----------|------|----------|
| React | ^19 | UI 框架 | ✅ |
| TypeScript | ^5 | 类型系统 (strict 模式) | ✅ |
| Vite | ^6 | 构建工具 + Dev Server | ✅ |
| Zustand | ^5 | 全局状态管理 | ✅ |
| CodeMirror | ^6 | Markdown 编辑器 | ✅ |
| @tauri-apps/api | ^2 | Tauri 前端 IPC 调用 | ✅ |

### 前端开发依赖 (DevDependencies)

| 技术 | 版本约束 | 用途 |
|------|----------|------|
| @vitejs/plugin-react | ^4 | Vite React 插件 |
| @types/react / @types/react-dom | ^19 | React 类型定义 |
| vitest | ^3.2.6 | 单元测试框架 |
| @testing-library/react | ^16.3.2 | React 测试工具 |
| @testing-library/jest-dom | ^6.9.1 | Jest DOM 断言扩展 |
| jsdom | ^25.0.1 | 测试环境 DOM 模拟 |

### 后端 (Backend / Rust)

| 技术 | 版本约束 | 用途 | 不可替换 |
|------|----------|------|----------|
| Tauri | 2 | 桌面应用框架 | ✅ |
| rusqlite | 0.32 (bundled) | SQLite 数据库 | ✅ |
| serde / serde_json | 1 | 序列化/反序列化 | ✅ |
| tokio | 1 (rt-multi-thread, macros, time) | 异步运行时 | ✅ |
| uuid | 1 (v4) | UUID 生成 | ✅ |
| chrono | 0.4 | 日期时间处理 | ✅ |
| open | 5 | 打开外部 URL |

### Tauri 插件

| 插件 | 版本 | 用途 |
|------|------|------|
| tauri-plugin-shell | 2 | Shell 命令执行 |
| tauri-plugin-fs | 2 | 文件系统访问 |
| tauri-plugin-dialog | 2 | 原生对话框 |

## 构建工具链要求

| 工具 | 最低版本 | 用途 |
|------|----------|------|
| Rust | ≥ 1.70 | Tauri 后端编译 |
| Node.js | ≥ 18 | 前端构建 |
| Windows | VS 2022 Build Tools (MSVC) | Windows 原生编译 |
| macOS | Xcode Command Line Tools | macOS 原生编译 |

## 依赖管理规则

### 不可违反的规则

1. **禁止引入 CSS 框架**（Tailwind / Bootstrap 等）— 项目使用纯 CSS + CSS 变量主题系统
2. **禁止引入 UI 组件库**（Ant Design / MUI 等）— 所有组件自建
3. **禁止引入路由库**（React Router 等）— 模块切换通过 Zustand 状态管理
4. **禁止引入表单库** — 表单使用原生 React state
5. **禁止全局安装 npm 包** — 所有依赖必须在 `package.json` 中声明
6. **禁止引入额外的状态管理库** — 统一使用 Zustand
7. **Rust 侧禁止引入 ORM** — 直接使用 rusqlite 原生 SQL

### 版本升级策略

- **Patch 升级**（1.0.1 → 1.0.2）：可直接升级
- **Minor 升级**（1.0 → 1.1）：需测试通过后升级
- **Major 升级**（1.x → 2.x）：必须编写迁移方案，经评审后升级
- **Tauri / React 大版本升级**：需要完整回归测试

## 项目构建命令

```bash
# 前端开发
npm run dev              # Vite Dev Server (port 1420)

# Tauri 开发（前端 + 后端热重载）
npm run tauri dev

# 前端构建
npm run build            # tsc + vite build + patch-html

# 前端测试
npx vitest run           # 单次运行
npm run test:watch       # 监听模式

# Rust 测试
cd src-tauri && cargo test --lib

# Rust 格式化
cd src-tauri && cargo fmt

# Tauri 打包
npm run tauri build
```

## 路径别名

| 别名 | 指向 |
|------|------|
| `@/*` | `src/*` |

在 `tsconfig.json` 和 `vite.config.ts` 中同步配置。

## 目录结构约束

```
personal-os/
├── src/                        # 前端源码（不可重命名）
│   ├── components/             # 通用组件
│   │   ├── layout/             # 布局组件 (Sidebar, Topbar)
│   │   ├── common/             # 通用组件 (ProgressBar, GlobalSearch)
│   │   └── icons/              # SVG 图标
│   ├── modules/                # 功能模块（6个，不可新增/删除）
│   │   ├── projects/           # 项目计划
│   │   ├── skills/             # Skill 管理
│   │   ├── writing/            # 写作室
│   │   ├── online-docs/        # 在线文档
│   │   ├── review/             # 每日复盘
│   │   └── settings/           # 环境设置
│   ├── stores/                 # Zustand 状态管理
│   ├── hooks/                  # 自定义 Hooks
│   ├── services/               # Tauri IPC 封装 (tauri.ts)
│   ├── types/                  # TypeScript 类型定义
│   ├── styles/                 # CSS 样式
│   └── test/                   # 测试配置
├── src-tauri/                  # Rust 后端（不可重命名）
│   ├── src/
│   │   ├── main.rs             # 入口
│   │   ├── lib.rs              # Tauri Builder + Command 注册
│   │   ├── db.rs               # SQLite 初始化 + AppState
│   │   ├── commands.rs         # 全模型 CRUD Commands
│   │   ├── fs.rs               # 文件系统适配器
│   │   ├── adapter/            # AI CLI Provider 适配器
│   │   └── commands/           # (预留) 命令模块拆分
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   └── capabilities/           # 权限声明
├── docs/sdd/                   # SDD 文档（本目录）
├── scripts/                    # 构建脚本
├── .cursorrules                # AI 编码规则
├── package.json
├── vite.config.ts
└── tsconfig.json
```
