# Personal OS v1.1 — 发布检查清单

## 构建前检查

### 代码质量

- [ ] `npm run tsc` — TypeScript 零错误
- [ ] `npm run build` — Vite 构建成功
- [ ] `npx vitest run` — 前端测试全部通过
- [ ] `cargo test --lib` — Rust 测试全部通过
- [ ] `cargo fmt --check` — Rust 代码格式化
- [ ] `cargo clippy` — Rust 代码规范检查

### 安全

- [ ] CSP 策略已配置（tauri.conf.json）
- [ ] Isolation Pattern 已启用
- [ ] 权限声明最小化（capabilities/default.json）
- [ ] 无敏感信息硬编码

## 构建

### Tauri 构建命令

```bash
# Windows (.msi)
npm run tauri build -- --target x86_64-pc-windows-msvc

# macOS (.dmg)
npm run tauri build -- --target x86_64-apple-darwin

# Linux (.deb)
npm run tauri build -- --target x86_64-unknown-linux-gnu
```

### 构建产物检查

- [ ] 打包大小 < 15MB（不含 WebView2 运行时）
- [ ] 应用图标正确
- [ ] 窗口标题正确：「Personal OS · AI 时代极客版」
- [ ] 默认窗口尺寸 1280x800，最小 1024x680

## 功能验证

### 侧边栏与导航

- [ ] 6 个 Tab 点击切换正常
- [ ] 活跃 Tab 高亮
- [ ] 侧边栏 Chat CLI 输入/发送/流式输出

### 项目计划

- [ ] 项目列表加载
- [ ] 点击进入项目详情
- [ ] 三级任务分解（阶段/主任务/子任务）
- [ ] 子任务打勾→进度自动汇总
- [ ] 看板拖拽跨列移动
- [ ] 今日视图 / 已逾期视图

### Skill 管理

- [ ] 卡片网格展示
- [ ] 扫描目录
- [ ] GitHub 克隆
- [ ] 编辑内容 Modal→保存

### 写作室

- [ ] 文件树展开/折叠
- [ ] CodeMirror 6 编辑器渲染
- [ ] 自动保存（1.5s 防抖）
- [ ] 工具栏 (B/I/H/Link)

### 每日复盘

- [ ] 生成今日模板→创建 .md 文件
- [ ] 日期文件树

### 在线文档

- [ ] 书签 CRUD
- [ ] iframe 加载外部页面

### 设置

- [ ] 工作区路径保存
- [ ] CLI 工具检测
- [ ] Git 状态展示
- [ ] Git Commit & Push

## 发布后

- [ ] GitHub Release 创建
- [ ] 更新日志（CHANGELOG.md）
- [ ] 版本号更新（Cargo.toml + package.json）
