---
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
execution: code
product_contract_source: ce-plan-bootstrap
created: 2026-07-12
title: "feat: 项目功能点详细日志输出 — 供 AI 快速理解并修复报错"
plan_depth: standard
---

# feat: 项目功能点详细日志输出 — 供 AI 快速理解并修复报错

## Goal Capsule

**一句话目标**：为 personal-os 的全部功能点（13 个命令模块 + 前端模块）添加结构化、双输出（终端 + 滚动文件）的详细日志，使任何报错都带有"在做什么 / 用了什么参数 / 为什么失败"的完整上下文，用户可直接把日志文件交给 AI 快速定位修复。

**非目标（Out of Scope）**：
- 不引入 OpenTelemetry / tracing 等重型可观测性框架
- 不做远程日志上报 / 日志聚合
- 不新增日志查看器 UI 组件（仅提供日志文件路径命令，用户用系统编辑器打开）
- 不重构现有业务逻辑（仅添加日志语句，不改变行为）
- 不创建独立的日志格式说明文档（日志本身自描述，格式约定内联在代码注释中）

**成功标准**：
1. 所有 Tauri 命令的错误路径都有 `log::error!` 携带操作名 + 关键参数 + 错误原因
2. 所有 AI CLI 调用有完整的生命周期日志（provider、prompt 大小、耗时、退出码、输出大小）
3. 日志同时写入 stderr（开发）和 `app_data_dir/logs/app.log`（生产），文件按天滚动、单文件 ≤ 5MB
4. 前端所有 `invoke()` 调用经 `safeInvoke` 包装，失败时输出结构化错误日志（命令名 + 参数摘要 + 错误）
5. 前端关键用户操作的 catch 块有 `logger.error` 调用
6. `cargo clippy` / `cargo test` / `tsc` / `vitest` / `npm run build` 全部通过，零回归

---

## Problem Frame

**现状**：personal-os 是 Tauri 2.x 桌面应用（Rust 后端 + React 19 前端），~120 个 Tauri 命令。当前日志基础设施虽已配置（`log` + `env_logger`），但存在三个关键缺口：

1. **错误静默化**：绝大多数命令通过 `.map_err(|e| e.to_string())` 将底层错误转成字符串返回前端，**不记录任何日志**。例如 `commands::projects::create_project` 的数据库失败、`fs::delete_file` 的权限错误，都只是把 `e.to_string()` 抛给前端，后端日志里看不到。

2. **生产环境无日志可见**：`env_logger` 默认输出到 stderr。开发时从终端启动 `tauri dev` 能看到日志，但**已安装的生产版本没有终端**，用户无法获取日志文件交给 AI。这是"给到 AI 让它修复"的核心阻塞点。

3. **缺乏操作上下文**：现有的 ~20 条 log 语句只记录错误消息本身（如 `"Failed to begin transaction: {}"`），不记录"在做什么操作、用了什么参数"。AI 拿到日志后无法判断是哪个命令、哪次调用失败。

**前端同样薄弱**：仅 `useDueNotify.ts` 和 `SkillsModule.tsx` 各有 1 条 console 语句。`services/tauri.ts` 中 120+ 个 `invoke()` 调用全部裸调，失败时错误被各模块的 catch 块分散处理（或吞掉），无集中错误日志。

**为什么重要**：用户明确目标是"发现报错 + 给 AI 快速理解并修复"。没有文件日志（生产可见）、没有操作上下文（AI 可理解），这个目标无法达成。

---

## Requirements

- **R1**: 后端日志双输出 — stderr（开发可见）+ 滚动文件（`app_data_dir/logs/app.log`，按天滚动，单文件 5MB 上限，保留 3 个历史文件），无新 crate 依赖
- **R2**: 所有 Tauri 命令的错误路径（`.map_err(|e| e.to_string())` 等转换点）补 `log::error!`，携带模块名、操作名、关键参数、原始错误
- **R3**: 所有变更类操作（create/update/delete/toggle）在入口处补 `log::info!` 记录"开始做什么"（查询类操作用 `log::debug!` 避免噪声）
- **R4**: AI CLI 调用（`adapter::spawn_and_stream` + `run_provider_capture`）记录完整生命周期：provider 名、prompt 字节数、耗时毫秒、退出码、stdout 行数、stderr 摘要
- **R5**: sentinel 扫描循环（`agent::start_sentinel_watcher`）记录每轮扫描：耗时、发现风险数、持久化结果
- **R6**: 文件操作（fs 模块）记录操作类型 + 路径 + 结果
- **R7**: 前端提供 `src/utils/logger.ts`，开发模式输出到 console，生产模式静默（避免污染控制台），但错误级别始终输出
- **R8**: 前端 `services/tauri.ts` 所有 `invoke()` 改用 `safeInvoke` 包装，失败时 `logger.error` 输出命令名 + 参数摘要 + 错误，并原样 rethrow
- **R9**: 前端关键模块的 catch 块补 `logger.error`（projects / skills / bookmarks / dashboard / memory / writing / online-docs / chat / concierge）
- **R10**: 提供 Tauri 命令 `get_log_file_path` 返回日志文件绝对路径，供前端设置页展示"打开日志"入口
- **R11**: 日志格式结构化、自描述 — `[ISO时间] [级别] [模块] 操作 key=value ...`，便于 AI 正则解析

---

## Key Technical Decisions

### KTD1: 双输出日志器不引入新 crate，手写 `log::Log` 实现

**决策**：不使用 `simplelog` / `fern` / `flexi_logger` 等日志 crate，手写一个 ~80 行的 `DualLogger` 结构体实现 `log::Log` trait，内部持有一个 `Mutex<File>`（按天滚动 + 大小截断）。

**理由**：
- 项目已用 `log` facade + `env_logger`，只需替换初始化逻辑即可接入自定义 logger
- 新增日志 crate 对"加日志"这一任务属于过度工程化
- 手写实现可精确控制文件滚动策略（按天 + 5MB），与 simplelog 默认行为不同
- `log` crate 的 `set_logger` API 原生支持自定义实现

**风险**：自定义 logger 需正确处理 `Mutex<File>` 的并发写入和 panic 安全。通过 `log::set_boxed_logger` 传入 `Box<dyn Log>` 即可，`log` crate 内部已有 `Mutex` 保护。

### KTD2: 日志文件位置 = `app_data_dir/logs/app.log`

**决策**：日志文件写入 Tauri 的 `app_data_dir()` 下的 `logs/` 子目录，文件名固定 `app.log`，滚动时重命名为 `app.YYYY-MM-DD.log`。

**理由**：
- `app_data_dir` 是 Tauri 官方推荐的应用数据目录（Windows: `%APPDATA%/<bundle>`，macOS: `~/Library/Application Support/<bundle>`），用户可访问
- 与数据库文件 `personal-os.db` 同目录，便于用户一次性备份/导出
- 路径可通过 `get_log_file_path` 命令暴露给前端，设置页可展示

### KTD3: 命令日志不写宏，用 `log::info!`/`log::error!` + 模块前缀

**决策**：不引入 `log_command!` 自定义宏，直接在每个命令的入口和错误点用 `log::info!("[projects] create_project: title={}", title)` 和 `log::error!("[projects] create_project failed: title={} error={}", title, e)`。

**理由**：
- 宏会引入一层间接，增加阅读成本
- `log` crate 的宏已足够简洁
- 模块前缀（`[projects]`、`[bookmarks]`）通过字符串字面量即可，且让 AI 解析时一眼可见来源
- DRY 原则：错误日志格式通过代码审查保证一致性，而非通过宏强制

### KTD4: 前端 `safeInvoke` 包装而非劫持 `invoke`

**决策**：在 `services/tauri.ts` 中新增 `safeInvoke<T>(cmd: string, args?: object): Promise<T>` 函数，内部调用 `invoke` 并在 reject 时 `logger.error` 后 rethrow。所有现有 `invoke()` 调用改为 `safeInvoke()`。

**理由**：
- 不修改 `@tauri-apps/api/core` 的 `invoke`，保持框架升级兼容性
- 集中点便于统一日志格式和未来扩展（如埋点、性能监控）
- rethrow 保持现有错误处理契约不变，调用方的 `.catch` 仍按原样工作

### KTD5: 前端 logger 区分 dev/prod 但错误始终输出

**决策**：`src/utils/logger.ts` 在 `import.meta.env.DEV` 为 true 时输出所有级别到 console；生产模式仅输出 `error` 级别（避免污染用户控制台，但保留错误可见性）。

**理由**：
- 生产环境用户不会打开 devtools，info/debug 噪声无意义
- 但错误级别即使在生产也应输出，便于用户打开 devtools 时能看到最近错误
- 开发时全量输出便于调试

---

## Implementation Units

### U1. 后端双输出日志器 + 日志文件路径命令

**Goal**: 搭建后端日志基础设施 — 手写 `DualLogger` 实现 `log::Log`，同时输出到 stderr 和滚动文件；提供 `get_log_file_path` Tauri 命令。

**Requirements**: R1, R10, R11
**Dependencies**: 无（基础设施层）

**Files**:
- Modify: `src-tauri/src/lib.rs` — 替换 `env_logger::Builder` 初始化为 `DualLogger` 初始化，保留 `RUST_LOG` 环境变量覆盖能力
- Create: `src-tauri/src/logger.rs` — `DualLogger` 实现 + `init_logger(app_data_dir: &Path)` 函数
- Modify: `src-tauri/src/commands/system.rs` — 新增 `get_log_file_path` 命令（返回 `app_data_dir/logs/app.log` 路径字符串）
- Modify: `src-tauri/src/lib.rs` — `mod logger;` + `generate_handler!` 注册 `get_log_file_path`

**Approach**:
- `DualLogger` 持有 `Option<Mutex<LogFile>>`，`LogFile` 封装当前文件句柄 + 当前日期 + 当前文件大小
- `log()` 方法：根据 `record.level()` 过滤（dev: debug+，prod: info+），格式化为 `[YYYY-MM-DDTHH:MM:SS.sss] [LEVEL] [module] message`，先写 stderr，再写文件
- 文件滚动：每次写入前检查日期是否变化（按天滚动）或文件大小 ≥ 5MB（按大小滚动）；滚动时关闭当前文件，重命名为 `app.YYYY-MM-DD.log`，打开新文件；保留最近 3 个历史文件（超出删除最旧）
- `init_logger` 在 `lib.rs::run()` 的 `setup` 闭包中、`app_data_dir` 解析后调用；用 `log::set_boxed_logger(Box::new(dual_logger))?` + `log::set_max_level(LevelFilter::Debug)`
- 日志级别由 `RUST_LOG` 环境变量控制（覆盖默认），默认 dev=Debug / prod=Info
- `get_log_file_path` 命令通过 `app.path().app_data_dir()` 解析路径并返回 `app_data_dir.join("logs/app.log").to_string_lossy()`，失败时返回错误字符串

**Patterns to follow**: 现有 `src-tauri/src/lib.rs` 中 `env_logger::Builder::from_env` 的初始化模式（保留环境变量覆盖）

**Test scenarios**:
- Happy path: `init_logger` 在存在 `app_data_dir` 时成功设置全局 logger，后续 `log::info!("test")` 同时输出到 stderr 和文件
- Edge case: `app_data_dir/logs/` 目录不存在时自动创建
- Edge case: 日志文件已达 5MB 时滚动 — 旧文件重命名为带日期后缀，新文件创建后继续写入
- Edge case: 跨天运行时滚动 — 模拟日期变更后下一次写入触发滚动
- Error path: 日志文件不可写（权限拒绝）时降级为仅 stderr 输出，不 panic
- Integration: `get_log_file_path` 命令返回的路径存在且可读

**Verification**: `cargo clippy` 零警告；`cargo test` 中新增 `logger` 模块单测验证格式化与滚动逻辑；手动启动应用后 `app_data_dir/logs/app.log` 文件存在且包含启动日志

---

### U2. 后端命令模块 — 错误路径日志补全

**Goal**: 在全部 13 个命令模块的错误转换点（`.map_err(|e| e.to_string())`）补 `log::error!`，在变更类操作入口补 `log::info!`，使每个命令的"开始/失败"都可在日志中追溯。

**Requirements**: R2, R3, R11
**Dependencies**: U1（依赖 `DualLogger` 已初始化）

**Files**:
- Modify: `src-tauri/src/commands/projects.rs` — ~30 命令的错误点 + 变更入口
- Modify: `src-tauri/src/commands/bookmarks.rs` — ~14 命令
- Modify: `src-tauri/src/commands/dashboard.rs` — ~18 命令
- Modify: `src-tauri/src/commands/knowledge.rs` — 2 命令
- Modify: `src-tauri/src/commands/concierge.rs` — 2 命令
- Modify: `src-tauri/src/commands/chat.rs` — 1 命令
- Modify: `src-tauri/src/commands/memory.rs` — ~15 命令
- Modify: `src-tauri/src/commands/search.rs` — 1 命令
- Modify: `src-tauri/src/commands/system.rs` — ~9 命令
- Modify: `src-tauri/src/commands/reviews.rs` — 3 命令
- Modify: `src-tauri/src/commands/skills.rs` — ~10 命令（部分已有日志，补全缺失点）
- Modify: `src-tauri/src/commands/plan.rs` — JSON 提取错误点
- Modify: `src-tauri/src/commands/wiki.rs` — 3 命令

**Approach**:
- **错误点模式**：将 `db.execute(...).map_err(|e| e.to_string())?` 改为
  ```rust
  db.execute(...).map_err(|e| {
      log::error!("[projects] create_project db insert failed: title={} error={}", title, e);
      e.to_string()
  })?
  ```
  保留 `.map_err(|e| e.to_string())` 的返回契约（前端仍收到字符串），但在闭包内补日志。
- **变更入口模式**：create/update/delete/toggle 类命令在函数开头加
  ```rust
  log::info!("[projects] create_project: title={} owner={}", title, owner);
  ```
  查询类命令（get_*）不加入口日志（避免噪声），仅在错误时 `log::error!`。
- **敏感数据**：日志不记录完整 prompt 内容（可能含用户隐私），仅记录 prompt 字节数；不记录密码、token 字段（本项目无此类字段，但 bookmark URL 可能为内网地址，按需记录）。
- **模块前缀统一**：`[projects]` / `[bookmarks]` / `[dashboard]` / `[knowledge]` / `[concierge]` / `[chat]` / `[memory]` / `[search]` / `[system]` / `[reviews]` / `[skills]` / `[plan]` / `[wiki]`
- **DRY 处理**：不抽公共 helper 函数（会丢失调用点上下文），每个错误点就地写 `log::error!`，靠模块前缀 + 操作名保持可读性

**Patterns to follow**: `src-tauri/src/agent.rs` 中现有的 `log::error!("scan: prepare subs failed: {}", e)` 模式（带模块前缀 + 操作描述）

**Test scenarios**:
- Happy path: 命令成功执行时不产生 error 日志，变更类命令产生 1 条 info 日志
- Error path: 数据库锁失败时产生 error 日志，包含模块前缀、操作名、关键参数、原始错误消息
- Edge case: 多参数命令（如 `update_task_sub` 有 8 个参数）日志只记录关键标识字段（id + status），不记录全部字段避免噪声
- Integration: 前端调用 `create_project` 失败时，`app.log` 文件中能找到对应 `[projects] create_project` 的 error 行，AI 可据此定位

**Verification**: `cargo clippy` 零警告；`cargo test` 全部通过（日志不改变行为）；手动 grep 确认每个命令模块的错误点都有 `log::error!`

---

### U3. 后端核心模块 — AI 调用 / sentinel / fs / db / wiki 诊断日志

**Goal**: 为核心业务流程（AI CLI 调用、sentinel 扫描、文件操作、数据库初始化、wiki 摄入）添加生命周期诊断日志，使这些长流程的故障可追溯。

**Requirements**: R4, R5, R6, R11
**Dependencies**: U1

**Files**:
- Modify: `src-tauri/src/adapter/mod.rs` — `spawn_and_stream` + `run_provider_capture` 加 AI 调用生命周期日志
- Modify: `src-tauri/src/agent.rs` — `start_sentinel_watcher` 循环 + `scan_project_risks` + `persist_findings` 加扫描周期日志
- Modify: `src-tauri/src/fs.rs` — `read_text_file` / `write_text_file` / `create_directory` / `delete_file` / `rename_file` / `read_directory_tree` 加操作日志
- Modify: `src-tauri/src/db.rs` — `init_database` 加 schema 初始化步骤日志（哪些表创建/迁移）
- Modify: `src-tauri/src/wiki/ingest.rs` — `ingest_source` 各阶段加日志（读取源、构建 prompt、AI 调用、解析输出、写文件）

**Approach**:
- **adapter AI 调用日志**：
  ```rust
  log::info!("[adapter] AI CLI start: provider={} prompt_bytes={} cmd={}", provider_name, prompt.len(), cmd);
  let start = Instant::now();
  // ... spawn_and_stream ...
  log::info!("[adapter] AI CLI done: provider={} duration_ms={} exit={} stdout_lines={}", provider_name, start.elapsed().as_millis(), status_code, line_count);
  // 失败时:
  log::error!("[adapter] AI CLI failed: provider={} duration_ms={} error={}", provider_name, start.elapsed().as_millis(), err);
  ```
- **sentinel 循环日志**：每轮扫描开始记录 `log::debug!("[agent] sentinel scan start")`，结束记录 `log::info!("[agent] sentinel scan done: duration_ms={} findings={}", elapsed, findings.len())`，持久化失败记录 `log::error!("[agent] persist_findings failed: {}", e)`
- **fs 日志**：每个文件操作记录 `log::debug!("[fs] write_text_file: path={} bytes={}", path, content.len())`，失败记录 `log::error!("[fs] write_text_file failed: path={} error={}", path, e)`；`delete_file` 记录 `log::warn!("[fs] delete_file: path={}", path)`（删除是危险操作用 warn）
- **db 日志**：`init_database` 中每个 `CREATE TABLE` / `ALTER TABLE` 记录 `log::info!("[db] schema: created table {}", table_name)`，迁移失败记录错误
- **wiki ingest 日志**：`ingest_source` 各阶段（读源文件、构建 prompt、调 AI、解析输出、写 wiki 页面）各加 `log::info!("[wiki] ingest: stage={} ...", stage)`，失败加 `log::error!`

**Patterns to follow**: `src-tauri/src/commands/skills.rs` 现有的 `log::info!("[skills] 开始批量翻译 {} 条英文摘要", total)` 模式（带模块前缀 + 中文描述）

**Test scenarios**:
- Happy path: AI CLI 调用成功时产生 start + done 两条 info 日志，包含 provider、耗时、输出大小
- Error path: AI CLI 超时或退出码非 0 时产生 error 日志，包含 provider、耗时、错误原因
- Edge case: sentinel 循环无风险发现时 findings=0 记录 info，有发现时记录数量
- Integration: wiki ingest 失败时日志能追溯到具体阶段（是读源失败 / AI 调用失败 / 写文件失败）

**Verification**: `cargo clippy` 零警告；`cargo test` 全部通过；手动触发 AI 操作（如 ai_tag_bookmark）后 `app.log` 中有完整生命周期日志

---

### U4. 前端 logger 工具 + safeInvoke 集中包装

**Goal**: 创建前端结构化 logger 工具，将 `services/tauri.ts` 中所有裸 `invoke()` 改用 `safeInvoke` 包装，使前端调用后端命令的失败都集中记录。

**Requirements**: R7, R8, R11
**Dependencies**: 无（前端独立）

**Files**:
- Create: `src/utils/logger.ts` — 前端 logger 工具
- Modify: `src/services/tauri.ts` — 新增 `safeInvoke` 函数，将全部 `invoke()` 调用替换为 `safeInvoke()`

**Approach**:
- **logger.ts**：
  ```typescript
  // 生产模式仅输出 error，开发模式输出全级别
  const isDev = import.meta.env.DEV;
  export const logger = {
    debug: (...args) => isDev && console.debug('[debug]', ...args),
    info: (...args) => isDev && console.info('[info]', ...args),
    warn: (...args) => console.warn('[warn]', ...args),  // warn 始终输出
    error: (...args) => console.error('[error]', ...args), // error 始终输出
  };
  ```
  保持极简，不引入日志级别配置（避免过度工程化）。
- **safeInvoke**：
  ```typescript
  async function safeInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
    try {
      return await invoke<T>(cmd, args);
    } catch (e) {
      // 参数摘要：仅记录键名 + 值的字符串截断，避免大对象噪声
      const argSummary = args ? Object.keys(args).join(',') : '(none)';
      logger.error('[tauri] invoke failed:', cmd, 'args=', argSummary, 'error=', e);
      throw e;  // rethrow 保持现有契约
    }
  }
  ```
- **替换策略**：`services/tauri.ts` 中所有 `invoke<T>('cmd', {...})` 改为 `safeInvoke<T>('cmd', {...})`；不修改各模块对 service 函数的调用（契约不变）
- **敏感数据**：`argSummary` 仅记录键名不记录值（避免记录完整内容），错误对象 `e` 通常为字符串（Tauri 后端返回的 error string），安全输出

**Patterns to follow**: 现有 `src/hooks/useDueNotify.ts` 中 `console.warn('[useDueNotify] skipped:', e)` 的带前缀模式

**Test scenarios**:
- Happy path: `safeInvoke` 成功时返回结果，无 error 日志
- Error path: `safeInvoke` 失败时 console.error 输出命令名 + 参数键名 + 错误，并 rethrow
- Edge case: 参数为 undefined 时不崩溃，argSummary = '(none)'
- Integration: 前端调用 `createProject` 后端失败时，devtools console 出现 `[error] [tauri] invoke failed: create_project args= title,description,owner,dueDate error=...`

**Verification**: `npx tsc --noEmit` 零错误；`npx vitest run` 全部通过；`npm run build` 成功；grep 确认 `services/tauri.ts` 中无残留裸 `invoke(`（除 safeInvoke 内部调用外）

---

### U5. 前端模块 catch 块错误日志补全

**Goal**: 在前端关键模块的 catch 块补 `logger.error` 调用，使前端处理错误时不静默吞掉，便于用户把前端错误日志也交给 AI。

**Requirements**: R9
**Dependencies**: U4（依赖 `logger` 工具）

**Files**:
- Modify: `src/App.tsx` — 顶层错误边界补 logger.error（如有 ErrorBoundary）
- Modify: `src/modules/projects/ProjectList.tsx` — loadProjects / deleteProject 的 catch
- Modify: `src/modules/projects/ProjectDetail.tsx` — loadData 的 catch
- Modify: `src/modules/skills/SkillsModule.tsx` — 各异步操作的 catch（已有 console.log，替换为 logger）
- Modify: `src/modules/dashboard/DashboardModule.tsx` — 异步加载 catch
- Modify: `src/modules/memory/MemoryModule.tsx` — 异步加载 catch
- Modify: `src/modules/writing/EditorPane.tsx` — saveFile 的 catch
- Modify: `src/modules/online-docs/OnlineDocsModule.tsx` — 加载 catch
- Modify: `src/hooks/useChat.ts` — sendChat 的 catch
- Modify: `src/hooks/useNotify.tsx` — 已有 toast，补 logger.error 记录到 console
- Modify: `src/components/common/GlobalSearch.tsx` — search catch（已有防抖，补 logger）

**Approach**:
- 在每个模块的 catch 块开头加 `logger.error('[ModuleName] operation failed:', e)`，然后保留现有的 toast/状态恢复逻辑
- 替换现有的 `console.log` / `console.warn` 为 `logger.debug` / `logger.warn`（统一入口）
- 不修改 try/catch 的控制流（仅添加日志，不改变错误处理行为）
- 模块前缀与后端对齐：`[projects]` / `[skills]` / `[dashboard]` / `[memory]` / `[writing]` / `[online-docs]` / `[chat]` / `[search]`

**Patterns to follow**: `src/hooks/useDueNotify.ts` 中 `console.warn('[useDueNotify] skipped:', e)` 的前缀模式

**Test scenarios**:
- Happy path: 操作成功时无 error 日志
- Error path: 操作失败时 console 出现 `[error] [projects] loadProjects failed: <error>`
- Edge case: catch 块内已有 toast 调用时，logger.error 在 toast 前调用（先记录后通知用户）
- Integration: 前端加载项目列表失败时，devtools console 有结构化错误日志，用户可复制交给 AI

**Verification**: `npx tsc --noEmit` 零错误；`npx vitest run` 全部通过；`npm run build` 成功

---

## Verification Contract

**实现完成门槛**（全部必须通过）：
1. `cargo fmt --check` — 格式化检查通过
2. `cargo clippy --lib --all-targets -- -D warnings` — 零警告
3. `cargo test --lib` — 所有测试通过（含新增 logger 模块单测）
4. `npx tsc --noEmit` — 零 TypeScript 错误
5. `npx vitest run` — 所有前端测试通过
6. `npm run build` — 前端构建成功

**行为不变性验证**：
- 所有现有测试（51 Rust + 62 前端）保持通过 — 日志添加不改变任何业务行为
- 现有错误处理契约不变 — `.map_err(|e| e.to_string())` 仍返回字符串给前端，仅闭包内补日志
- 前端 `safeInvoke` rethrow 错误，调用方 `.catch` 仍按原样工作

**手动验证场景**（实现后可由用户执行）：
1. 启动应用，检查 `app_data_dir/logs/app.log` 文件存在且有启动日志
2. 触发一个会失败的操作（如关闭数据库后尝试创建项目），检查日志文件有对应 error 行
3. 触发 AI 操作（如 ai_tag_bookmark），检查日志有 AI CLI 生命周期记录
4. 打开 devtools，触发前端错误，检查 console 有 `[error]` 结构化输出
5. 把 `app.log` 内容复制给 AI，验证 AI 能理解日志格式并定位问题

---

## Definition of Done

- [ ] U1: `DualLogger` 实现完成，`init_logger` 在 `lib.rs` 接入，`get_log_file_path` 命令注册
- [ ] U2: 13 个命令模块的错误点全部补 `log::error!`，变更类命令补 `log::info!`
- [ ] U3: adapter/agent/fs/db/wiki 核心流程补生命周期日志
- [ ] U4: `src/utils/logger.ts` 创建，`services/tauri.ts` 全部改用 `safeInvoke`
- [ ] U5: 前端关键模块 catch 块补 `logger.error`
- [ ] 全部验证门槛通过（cargo fmt/clippy/test + tsc/vitest/build）
- [ ] 无新增 crate 依赖（`DualLogger` 手写实现）
- [ ] 无业务逻辑变更（仅添加日志语句）
