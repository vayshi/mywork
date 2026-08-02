# 07 — 设计约束与编码规范

> Personal OS v1.1.0 | 更新日期: 2026-08-02
>
> 本文档定义所有代码变更必须遵循的设计约束和编码规范。**违反任何约束的代码不应被合并**。
>
> v1.1 变更：模块 6→9；AI CLI 子系统已移除（改为 rllm HTTP Provider）；fs 校验升级。

## 1. 架构约束（不可违反）

### 1.1 模块数量锁定
- 功能模块**固定为 9 个**：dashboard, projects, memory, skills, writing, online-docs, review, knowledge, settings
- **禁止新增模块**，**禁止删除模块**
- 新功能必须归入现有模块，或在 Settings 模块中扩展
- 新增模块必须：创建 `src/modules/<name>/`、注册 `navConfig.ts` 与 `MODULE_COMPONENTS`、同步本文档与 `06-module-specs.md`

### 1.2 技术栈锁定
- 前端框架: React 19（不可更换为 Vue/Svelte 等）
- 状态管理: Zustand（不可引入 Redux/Jotai 等）
- 构建工具: Vite（不可更换为 Webpack 等）
- 后端: Rust + Tauri 2（不可更换为 Electron 等）
- 数据库: SQLite via rusqlite（不可引入其他数据库）
- LLM 访问: **rllm HTTP Provider**（不可回退到 CLI 子进程方案）
- MCP: **rmcp client**（stdio / SSE / streamable-HTTP）

### 1.3 数据流约束
- 前端**不可直接调用** `@tauri-apps/api/core` 的 `invoke()`，必须通过 `services/tauri.ts` 封装
- 后端命令**必须在** `lib.rs` 的 `invoke_handler` 中注册后才能被前端调用
  （反例：`get_heatmap_records` / `upsert_heatmap_record` 前端有封装但后端未注册，调用必失败）
- 跨模块共享状态**必须放入** `appStore.ts`，模块内部状态使用 React state

### 1.4 文件系统安全
- 所有文件操作**必须经过** `fs.rs` 校验（目录遍历防护 + Canonicalize 复检 + workspace_root 限定 + 条目配额）
- **禁止**直接使用 `std::fs` 操作用户提供的路径
- **禁止**在路径中允许 `..` 组件

### 1.5 AI / Agent 约束
- LLM Key **只存本地**（settings 表），**永不下发前端**
- 错误信息必须经 `redact_url_secrets` 脱敏后输出
- **禁止**直接执行用户输入作为 shell 命令
- 斜杠命令白名单（chat_execute 内解析）: help, status, clear, decompose, analyze

## 2. 编码规范

### 2.1 TypeScript (前端)

```typescript
// ✅ 正确：使用 @ 别名导入
import { useAppStore } from '@/stores/appStore';
import type { ModuleId } from '@/types';

// ❌ 错误：使用相对路径深层导入
import { useAppStore } from '../../stores/appStore';

// ✅ 正确：使用 useAsyncData 获取数据
const { data: projects, loading, reload, setData } = useAsyncData(
  () => getProjects(),
  []
);

// ❌ 错误：手动管理 useState + useEffect + fetch
const [projects, setProjects] = useState([]);
useEffect(() => { getProjects().then(setProjects); }, []);

// ✅ 正确：通过 services/tauri.ts 调用 IPC
import { getProjects } from '@/services/tauri';

// ❌ 错误：直接调用 invoke
import { invoke } from '@tauri-apps/api/core';
const projects = await invoke('get_projects');
```

### 2.2 命名规范

| 类型 | 规范 | 示例 |
|------|------|------|
| 组件文件 | PascalCase.tsx | `ProjectsModule.tsx` |
| Hook 文件 | camelCase.ts | `useAsyncData.ts` |
| CSS 文件 | kebab-case.css | `projects.css` |
| Rust 文件 | snake_case.rs | `commands/projects.rs` |
| TS 类型 | PascalCase | `Project`, `TaskSub` |
| TS 变量 | camelCase | `activeModule` |
| Rust 函数 | snake_case | `get_projects` |
| Rust 结构体 | PascalCase | `AppState`, `Project` |
| CSS 类名 | kebab-case | `.module-placeholder` |
| CSS 变量 | `--kebab-case` | `--bg`, `--accent` |

### 2.3 Rust (后端)

```rust
// ✅ 正确：命令返回 Result<T, String>
#[tauri::command]
pub fn get_projects(state: State<AppState>) -> Result<Vec<Project>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    // ...
}

// ✅ 正确：使用 rusqlite::params! 防止 SQL 注入
db.execute(
    "INSERT INTO projects (id, title) VALUES (?1, ?2)",
    rusqlite::params![id, title],
).map_err(|e| e.to_string())?;

// ❌ 错误：字符串拼接 SQL
db.execute(&format!("INSERT INTO projects VALUES ('{}', '{}')", id, title), [])?;
```

### 2.4 CSS 样式

```css
/* ✅ 正确：使用 CSS 变量 */
.card {
  background: var(--bg-card);
  color: var(--fg);
  border: 1px solid var(--border);
}

/* ❌ 错误：硬编码颜色 */
.card {
  background: #ffffff;
  color: #333333;
  border: 1px solid #ddd;
}
```

## 3. 安全约束

### 3.1 CSP 策略
- `default-src 'self'`
- `script-src 'self'`
- `style-src 'self' 'unsafe-inline'`
- `img-src 'self' data: blob:`
- `connect-src 'self' ipc: http://ipc.localhost`

### 3.2 文件系统
- 路径校验必须拒绝 `..` 组件，Canonicalize 后复检符号链接
- 路径必须在 `workspace_root` 范围内
- 文件类型白名单: `.md`, `.txt`
- 目录列举配额（默认 5000 条目），防止超大数据目录拖垮 UI

### 3.3 LLM / 外部集成
- LLM 仅经 `adapter/rllm_provider.rs` 访问（anthropic / openai 兼容 / gemini / ollama）
- 飞书仅经 `adapter/feishu.rs` 访问（app_access_token 缓存）
- Provider / Feishu 密钥只存 settings 表；前端**不得**拿到 api_key / app_secret

## 4. 性能约束

| 指标 | 要求 |
|------|------|
| 首屏加载 | < 1.5s |
| 模块切换 | < 300ms（懒加载 chunk） |
| 动画帧率 | 60fps |
| 打包大小 | < 15MB（不含 WebView2） |
| SQLite 查询 | 单次 < 50ms |

### 性能实践
- 模块懒加载（9 个模块均 lazy()，已实现）
- `useAsyncData` 防止重复请求
- CodeMirror 按需加载扩展
- 文件树深度限制（默认 3 层）
- Skill 扫描深度限制（4 层）
- AI 输出流式推送（chat-stream，不等待完整输出）
- 哨兵：数据变更置脏 → 后台防抖扫描（零 LLM 本地规则优先）；用户关闭后**零后台开销**

## 5. 测试约束

### 前端测试
- 框架: Vitest + Testing Library
- 环境: jsdom
- 测试文件: `*.test.tsx` / `*.test.ts`（与源文件同目录）
- 已覆盖：DashboardModule、SentinelBar、ProjectList、ProjectDetail、BacklogView、SkillsModule、KnowledgeView、date、markdownPreview、useDueNotify

### 后端测试
- 框架: Rust 内置 `#[test]`
- 数据库测试: 使用 in-memory SQLite（`Connection::open_in_memory`）
- 命令: `cargo test`（基线 327 个测试全绿）

### 测试覆盖要求
- 新增功能**必须附带测试**
- 纯函数（date/markdown 等 utils）必须有单元测试
- 数据库迁移函数必须有建表/迁移测试
- 命令函数有 db 层测试覆盖（in-memory）

## 6. Git 规范

### 提交信息
```
<type>: <description>

类型: feat / fix / refactor / docs / test / chore
```

### 分支策略
- `main`: 稳定发布分支
- 开发分支: 按功能命名

## 7. 版本规范

- 版本号同步在 `package.json` 和 `Cargo.toml`
- 遵循 Semantic Versioning: `MAJOR.MINOR.PATCH`
- 发布前执行 `RELEASE_CHECKLIST.md` 检查（若存在）
- SDD 文档版本与代码版本保持同步，文档更新日期须标注
