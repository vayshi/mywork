# Personal OS — 项目长期记忆

## 项目概况
- **名称**: Personal OS (v1.1.0)
- **类型**: Tauri 2 桌面应用 (React 19 + Rust)
- **定位**: Local-first 个人操作系统，AI 时代极客版
- **6大模块**: projects, skills, writing, online-docs, review, settings

## 技术栈
- 前端: React 19, TypeScript (strict), Vite 6, Zustand 5, CodeMirror 6
- 后端: Rust, Tauri 2, rusqlite (SQLite), tokio
- AI: 多 CLI Provider 适配器 (Claude/Codex/OpenCode/Gemini)
- 禁止引入: CSS框架, UI组件库, 路由库, ORM

## SDD 文档体系
- 2025-07-05 创建完整 SDD 文档体系 (docs/sdd/)
- 包含: PRD, 技术栈, 架构, 数据模型, API契约, 模块规格, 设计约束, 验证清单
- 根目录 .cursorrules 作为 AI 编码规则约束
- 文档维护流程: 先改文档 → 再改代码 → 验证清单检查

## 关键架构约束
- 模块数量固定6个，不可增删
- 前端通过 services/tauri.ts 调用 IPC，不直接 invoke()
- 文件系统操作必须经 validate_path() 校验
- 数据库 8 张表 + 文件系统(.md/.txt)
- 51 个 Tauri IPC 命令
