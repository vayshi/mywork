# 08 — 验证检查清单

> Personal OS v1.1.0 | 更新日期: 2025-07-05
>
> 每次代码变更后，对照本清单逐项检查。**全部通过后方可提交**。

## 1. 自动化检查（必须全部通过）

```bash
# ── 前端 ──
npx tsc --noEmit                    # TypeScript 零错误
npm run build                       # Vite 构建成功
npx vitest run                      # 前端测试全部通过

# ── 后端 ──
cd src-tauri && cargo test --lib    # Rust 测试全部通过
cd src-tauri && cargo fmt --check   # Rust 代码格式化
cd src-tauri && cargo clippy        # Rust 代码规范检查（零警告）
```

## 2. 架构一致性检查

### 2.1 模块完整性
- [ ] 模块数量仍为 6 个（projects, skills, writing, online-docs, review, settings）
- [ ] 未新增模块目录
- [ ] 未删除模块目录
- [ ] `navConfig.ts` 导航项与 `ModuleId` 类型一致
- [ ] `App.tsx` 的 `renderModule()` 覆盖所有 `ModuleId`

### 2.2 IPC 注册一致性
- [ ] 新增的命令已在 `lib.rs` 的 `invoke_handler` 中注册
- [ ] `services/tauri.ts` 中的封装与 Rust 命令签名一致
- [ ] 前端类型 (`types/index.ts`) 与 Rust 结构体字段一致
- [ ] 命令参数命名: Rust `snake_case` ↔ 前端 `camelCase`

### 2.3 数据模型一致性
- [ ] 数据库 Schema 变更已更新 `db.rs` 的 `init_database()`
- [ ] Schema 变更已更新 `04-data-model.md`
- [ ] 新增表已添加外键约束（如需要）
- [ ] 新增表已添加 `ON DELETE CASCADE`（如需要）

## 3. 安全检查

- [ ] 文件系统操作经过 `validate_path()` 校验
- [ ] 无 `..` 路径绕过风险
- [ ] SQL 参数化查询（无字符串拼接 SQL）
- [ ] CSP 策略未被弱化
- [ ] 无敏感信息硬编码
- [ ] AI 斜杠命令白名单未被绕过
- [ ] 无直接执行用户输入作为 shell 命令

## 4. 性能检查

- [ ] 新模块使用 `lazy()` 懒加载
- [ ] 数据获取使用 `useAsyncData` Hook
- [ ] 无不必要的重渲染（检查 `useCallback` / `useMemo`）
- [ ] 动画使用 CSS transform / opacity（GPU 加速）
- [ ] 文件树深度有限制
- [ ] AI 输出使用流式推送

## 5. 代码规范检查

### 前端
- [ ] 导入使用 `@/` 别名（非深层相对路径）
- [ ] IPC 调用通过 `services/tauri.ts`（非直接 `invoke()`）
- [ ] CSS 使用变量（无硬编码颜色）
- [ ] 组件文件名 PascalCase
- [ ] Hook 文件名 camelCase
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
- [ ] 6 个 Tab 点击切换正常
- [ ] 活跃 Tab 高亮
- [ ] 侧边栏 Chat CLI 输入/发送/流式输出

### 项目计划
- [ ] 项目列表加载
- [ ] 点击进入项目详情
- [ ] 三级任务分解（阶段/主任务/子任务）
- [ ] 子任务打勾 → 进度自动汇总
- [ ] 看板拖拽跨列移动
- [ ] 今日视图 / 已逾期视图

### Skill 管理
- [ ] 卡片网格展示
- [ ] 扫描目录
- [ ] GitHub 克隆
- [ ] 编辑内容 Modal → 保存

### 写作室
- [ ] 文件树展开/折叠
- [ ] CodeMirror 6 编辑器渲染
- [ ] 自动保存（1.5s 防抖）
- [ ] 工具栏 (B/I/H/Link)

### 每日复盘
- [ ] 生成今日模板 → 创建 .md 文件
- [ ] 日期文件树

### 在线文档
- [ ] 书签 CRUD
- [ ] iframe 加载外部页面

### 设置
- [ ] 工作区路径保存
- [ ] CLI 工具检测
- [ ] Git 状态展示
- [ ] Git Commit & Push

### 全局
- [ ] `Cmd+K` / `Ctrl+K` 全局搜索
- [ ] 搜索结果跨项目/任务/Skill
- [ ] AI 斜杠命令正常（/help, /status, /decompose 等）

## 8. 打包检查

- [ ] 打包大小 < 15MB（不含 WebView2 运行时）
- [ ] 应用图标正确
- [ ] 窗口标题: 「Personal OS · AI 时代极客版」
- [ ] 默认窗口尺寸 1280x800，最小 1024x680
- [ ] `package.json` 和 `Cargo.toml` 版本号一致
