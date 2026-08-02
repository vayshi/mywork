# 08 — 验证检查清单

> Personal OS v1.1.0 | 更新日期: 2026-08-02
>
> 每次代码变更后，对照本清单逐项检查。**全部通过后方可提交**。

## 1. 自动化检查（必须全部通过）

```bash
# ── 前端 ──
npx tsc --noEmit                    # TypeScript 零错误
npm run build                       # Vite 构建成功
npx vitest run                      # 前端测试全部通过（基线 104 个）

# ── 后端 ──
cd src-tauri && cargo test          # Rust 测试全部通过（基线 327 个）
cd src-tauri && cargo fmt --check   # Rust 代码格式化
cd src-tauri && cargo clippy        # Rust 代码规范检查（零警告）
```

> Windows PowerShell 注意：先设置 `$env:CI='true'` 与 `$env:YARN_ENABLE_IMMUTABLE_INSTALLS='false'`
> 避免 npm 安装阶段报错。

## 2. 架构一致性检查

### 2.1 模块完整性
- [ ] 模块数量仍为 9 个（dashboard, projects, memory, skills, writing, online-docs, review, knowledge, settings）
- [ ] 未新增/删除模块目录
- [ ] `navConfig.ts` 导航项与 `ModuleId` 类型一致
- [ ] `App.tsx` 的 `MODULE_COMPONENTS` 覆盖所有 `ModuleId`

### 2.2 IPC 注册一致性
- [ ] 新增的命令已在 `lib.rs` 的 `invoke_handler` 中注册（当前共 163 个）
- [ ] `services/tauri.ts` 中的封装与 Rust 命令签名一致
- [ ] **无「前端有封装、后端未注册」的死封装**（历史反例：get_heatmap_records / upsert_heatmap_record）
- [ ] 前端类型 (`types/index.ts`) 与 Rust 结构体字段一致
- [ ] 命令参数命名: Rust `snake_case` ↔ 前端 `camelCase`

### 2.3 数据模型一致性
- [ ] 数据库 Schema 变更已更新 `db.rs` 的 `init_database()`（当前 24 表 + FTS5）
- [ ] Schema 变更已更新 `04-data-model.md`
- [ ] 新增表已添加外键约束与 `ON DELETE CASCADE`（如需要）
- [ ] 旧表加列使用 `add_column_if_missing` 容错迁移（勿依赖 CREATE TABLE IF NOT EXISTS）

## 3. 安全检查

- [ ] 文件系统操作经过 `fs.rs` 校验（`..` 拒绝 + Canonicalize 复检 + workspace_root 限定 + 配额）
- [ ] 无 `..` 路径绕过风险
- [ ] SQL 参数化查询（无字符串拼接 SQL）
- [ ] CSP 策略未被弱化
- [ ] LLM / Feishu 密钥未下发前端（只存 settings 表）
- [ ] 错误输出经 `redact_url_secrets` 脱敏
- [ ] AI 斜杠命令白名单未被绕过（help, status, clear, decompose, analyze）
- [ ] 无直接执行用户输入作为 shell 命令

## 4. 性能检查

- [ ] 新模块使用 `lazy()` 懒加载
- [ ] 数据获取使用 `useAsyncData` Hook
- [ ] 无不必要的重渲染（检查 `useCallback` / `useMemo`）
- [ ] 动画使用 CSS transform / opacity（GPU 加速）
- [ ] 文件树深度有限制
- [ ] AI 输出使用流式推送（chat-stream）

## 5. 代码规范检查

### 前端
- [ ] 导入使用 `@/` 别名（非深层相对路径）
- [ ] IPC 调用通过 `services/tauri.ts`（非直接 `invoke()`）
- [ ] CSS 使用变量（无硬编码颜色）
- [ ] 组件文件名 PascalCase / Hook 文件 camelCase
- [ ] TypeScript strict 模式无报错

### 后端
- [ ] 命令返回 `Result<T, String>`
- [ ] 错误处理使用 `.map_err(|e| e.to_string())`
- [ ] SQL 使用 `rusqlite::params![]`
- [ ] Rust 代码经 `cargo fmt` 格式化
- [ ] `cargo clippy` 零警告

## 6. 文档同步检查

- [ ] PRD 变更已更新 `01-prd.md`
- [ ] 技术栈变更已更新 `02-tech-stack.md`
- [ ] 架构变更已更新 `03-architecture.md`
- [ ] 数据模型变更已更新 `04-data-model.md`
- [ ] API 变更已更新 `05-api-contract.md`
- [ ] 模块变更已更新 `06-module-specs.md`
- [ ] 约束变更已更新 `07-constraints.md`
- [ ] `package.json` 和 `Cargo.toml` 版本号一致

## 7. 功能验证（发布前）

### 侧边栏与导航
- [ ] 9 个 Tab 点击切换正常
- [ ] 活跃 Tab 高亮
- [ ] 侧边栏 AI Chat：输入/发送/流式输出（chat-stream）、/clear 清空（chat-clear）

### 工作台 dashboard
- [ ] 周历 / 番茄钟 / 倒计时 / 今日摘要 / 健康度渲染
- [ ] 分区与卡片增删、折叠、拖拽重排
- [ ] 哨兵条：开关（set_sentinel_enabled）、扫描后 findings/report 刷新

### 项目计划
- [ ] 项目列表加载（进度/到期/owner）
- [ ] 详情三级任务分解（阶段/主任务/子任务）
- [ ] 子任务打勾 → 进度自动汇总 + 写入 activity log
- [ ] 看板拖拽跨列移动（move_kanban_card）
- [ ] 甘特图 / Backlog / 时间视图
- [ ] 依赖关系（blocks/blocked_by）
- [ ] Concierge 自然语言 → 项目落库

### 记忆库
- [ ] Learnings / Decisions / Strategy 三 Tab CRUD
- [ ] Dream 整合（trigger_dream → learnings）

### Skill 管理
- [ ] 泳道分类 + 泳道内 Skill 展示
- [ ] 扫描目录（scan_skills_directory）
- [ ] SOP 列表 + AI 逆向生成（generate_sop_from_skill）

### 写作室
- [ ] 文件树展开/折叠
- [ ] CodeMirror 编辑器渲染 + 自动保存

### 在线文档
- [ ] 书签 CRUD / 收藏 / 归档
- [ ] AI 打标签 / AI 摘要
- [ ] 系统浏览器打开（open_external_url）

### 每日复盘
- [ ] 生成今日模板 → 创建 .md 文件
- [ ] 日期文件树

### 知识库
- [ ] KB 树 / 笔记 CRUD（flowix-core）
- [ ] wiki 导入（流式进度）
- [ ] FTS 检索（search_kb 中文子串）

### 设置
- [ ] 工作区路径保存（workspace_root 等）
- [ ] AI Provider 配置 + 连通性测试（test_provider_connection）
- [ ] 飞书配置 + 连通性测试（test_feishu_connection）
- [ ] MCP Server 启停与工具调用
- [ ] Git 状态 / Commit & Push
- [ ] 成本统计（get_cost_summary）

### 全局
- [ ] `Cmd+K` / `Ctrl+K` 全局搜索（跨项目/任务/笔记/Skill）
- [ ] AI 斜杠命令正常（/help, /status, /clear, /decompose, /analyze）
- [ ] 到期通知（useDueNotify）

## 8. 打包检查

- [ ] 打包大小 < 15MB（不含 WebView2 运行时）
- [ ] 应用图标正确
- [ ] 窗口标题: 「Personal OS · AI 时代极客版」
- [ ] 默认窗口尺寸 1280x800，最小 1024x680
- [ ] `package.json` 和 `Cargo.toml` 版本号一致
