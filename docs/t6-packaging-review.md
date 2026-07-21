# T6 打包构建 — 飞行前配置审查（Pre-flight Review）

> 目标：产出单一可分发的 `Personal OS.exe`（Tauri 2 + React 19 + Rust/rusqlite）。
> 审查日期：2026-07-21
> 审查范围：`tauri.conf.json` / `Cargo.toml` / `package.json` / `vite.config.ts` / `build.rs` /
> 运行时文件依赖扫描（`src-tauri/src` + `flowix-core/src`）、入口 `lib.rs`/`main.rs`、图标集。
> 注：实际编译打包**必须在用户本机**（Windows + MSVC + Node vite）。本审查只确认「配置是否就绪」。

---

## 1. 结论（Verdict）

✅ **可以打包，应用完全自包含，单一 exe 可移植性无碍。**

- 所有运行时数据（SQLite `personal-os.db`、知识库 `knowledge/vault/*.md` + `index.db`、日志 `logs/app.log`）均落在 `app_data_dir`（用户数据目录，运行时目录，**不在 bundle 内**）。
- 唯一的「内容」资源（欢迎文档）通过 `include_str!` **编译期嵌入二进制**（`flowix-core/.../onboarding.rs`），无运行时文件依赖。
- 前端 `dist` 由 Tauri 从 `../dist` **嵌入二进制**（vite `base: './'` 保证相对路径，portable 友好）。
- 主 crate（`src-tauri/src`）**无任何 `include_str!` / `include_bytes!`**，故 `bundle.resources` 留空即可，无需额外打进包的资源。

> 唯一外部前置：Windows **WebView2 Runtime**（Win10/11 默认已装）。Tauri 安装器会自动引导安装；极少数裸机需手动装一次。

---

## 2. 单一 exe 方案（Single-exe Approach）

Tauri 2 在 Windows 上 `bundle.targets: "all"` 会同时产出：

| 产物 | 文件 | 说明 |
|------|------|------|
| NSIS 安装器 | `Personal OS_1.1.0_x64-setup.exe` | **推荐给最终用户**：双击安装、写开始菜单/卸载项、自动引导 WebView2 |
| MSI 安装器 | `Personal OS_1.1.0_x64_en-US.msi` | WiX 产物，企业分发用 |
| 便携目录 (`app`) | `target/release/bundle/<app>/Personal OS.exe` + 少量支撑文件 | 无需安装，但严格说不是「单文件」 |

**关于「真正单一 exe」**：
- 安装后的 `Personal OS.exe`（位于 `C:\Users\<you>\AppData\Local\...` 或安装目录）**本身即单文件可执行**，依赖系统 WebView2，不依赖其他随附文件。
- 若你要一个**不依赖安装、拷到哪都能跑的便携 exe**：用 NSIS 安装器解压即得上述 exe；或只取 `app` target 的目录。Tauri 不支持把 WebView2 运行时压进单个 .exe（那是系统组件），所以「单文件」等价于「单 exe + 系统 WebView2」。
- 推荐交付路径：**NSIS `setup.exe`**（最干净），用户在「程序」里拿到 `Personal OS.exe`。

---

## 3. 外部依赖清单（External Dependency Inventory）

| 依赖项 | 来源 | 打包内？ | 可移植性 |
|--------|------|----------|----------|
| SQLite 数据库 `personal-os.db` | `app_data_dir`（`lib.rs:51`） | 否（运行时生成） | ✅ 无碍 |
| 知识库 vault `*.md` + `index.db` | `app_data_dir/knowledge`（`lib.rs:80`，`MemoFile::new(config_dir)`） | 否（运行时生成） | ✅ 无碍 |
| 日志 `logs/app.log` | `app_data_dir/logs`（`logger.rs`，早期用 `temp_dir` 兜底） | 否（运行时生成） | ✅ 无碍 |
| 欢迎文档（中英） | `include_str!("../../resources/welcome/*.md")`（`onboarding.rs:22,26`） | ✅ 编译期嵌入 | ✅ 无碍 |
| 前端资源 | Tauri 嵌 `../dist`（`vite base:'./'`） | ✅ 嵌入 | ✅ 无碍 |
| WebView2 Runtime | 系统组件 | 否 | ⚠️ 裸机需装一次（安装器自动引导） |
| AI CLI（claude/code 等） | `adapter/mod.rs` 查 `PATH` / `{NAME}_BIN` 环境变量 | 否（调用用户已装 CLI） | ✅ 设计如此（可选功能） |
| MCP filesystem server | `mcp.rs` 传 `std::env::temp_dir()` | 否（运行时临时目录） | ✅ 无碍 |

**结论**：无「必须随包分发却缺失」的资源。图标集（NSIS 只需 `icon.ico`）齐全。

---

## 4. 图标与资源结论

`src-tauri/icons/` 现有：`32x32.png` / `128x128.png` / `128x128@2x.png` / `icon.icns` / `icon.png` / `icon.ico`。

- ✅ NSIS / 可执行文件图标：`icon.ico` 存在，**够用**。
- ⚠️ 缺 Windows Store 那批（`Square30x30Logo.png` … `StoreLogo.png`）：仅 MS Store 上架需要，**不影响 NSIS/MSI 安装器**，本次可忽略。
- `tauri.conf.json` 的 `bundle.icon` 数组已列前 5 项（icns 在非 macOS 上会被忽略，无害）。

---

## 5. Release Profile（已应用优化）

原 `Cargo.toml` **缺少 `[profile.release]`** → 默认 release 不带 `strip`/`lto`，分发包偏大（含调试符号）。

**已写入** `src-tauri/Cargo.toml` 末尾：

```toml
[profile.release]
opt-level = "s"      # 体积优先（亦可 "3" 速度优先）
lto = "thin"         # 跨 crate 链接期优化，兼顾构建时长
strip = true         # 去除调试符号，显著减小 exe
codegen-units = 1    # 更好优化
```

> 说明：`panic = "abort"` 未启用（避免个别库对 unwind 的隐式依赖；Tauri 桌面默认亦不强制）。如需极致体积可后续再加。
> `crate-type = ["lib", "cdylib", "staticlib"]` 中 `cdylib`/`staticlib` 为移动端/插件预留，桌面单 exe 仅需 `["lib"]`，**非必需改动**，留作可选清理。

---

## 6. 构建命令链（Build Command Chain）

从干净 checkout 到产出 exe：

```bash
# 1) 前端依赖（本机，一次）
cd f:/mywork/personal-os
npm install

# 2) Rust 工具链（本机，确认 MSVC 目标）
rustup target add x86_64-pc-windows-msvc
#    需要 Visual Studio Build Tools（含 "MSVC v143 + Windows 10/11 SDK"）

# 3) 前端构建（本机，产出 dist/）
npm run build          # = tsc && vite build && node scripts/patch-html.cjs

# 4) Tauri 打包（本机，耗时：aws-lc-sys 首次编译很长）
npm run tauri build    # 等价 cargo tauri build

# 产物位置：
#   src-tauri/target/release/bundle/nsis/Personal OS_1.1.0_x64-setup.exe   ← 推荐分发
#   src-tauri/target/release/bundle/msi/ Personal OS_1.1.0_x64_en-US.msi
#   src-tauri/target/release/bundle/<app>/Personal OS.exe                  ← 便携目录
#   src-tauri/target/release/Personal OS.exe                               ← 裸 exe（同便携）
```

**沙箱不可跑**：步骤 2/4 需 MSVC 与本机 vite build guard，当前环境无 MSVC 且 guard 拦截 → 必须在用户本机执行。

---

## 7. 已知坑（Gotchas）

1. **aws-lc-sys 首次编译极慢**（rllm/reqwest 的 rustls 后端）→ 可能 5–15 分钟，且需网络拉取/编译 C 代码；后续增量快。
2. **Windows 长路径**：`knowledge/vault` 嵌套深，确保注册表/组策略允许长路径（默认 Win10+ 已开）。
3. **防病毒误报**：Rust 打包的未签名 exe 偶被 Defender 拦；建议代码签名（无签名也能跑，仅提示）。
4. **WebView2**：裸机首次运行若缺 WebView2，安装器会联网引导；离线环境需预先部署。
5. **`tsc` 未设 `noEmit`**：`npm run build` 的 `tsc` 若为 emit 模式会在 `src/` 旁生成 `.js`（无害于 vite 构建，但会污染源码树）。建议 `tsconfig.json` 加 `"noEmit": true`（可选清理）。
6. **CSP `img-src` 不含 `https`**：前端若需加载远程图片，当前策略会拦截；纯本地/数据图无碍。如用到远程图，需在 `tauri.conf.json` 放开。

---

## 8. 需修配置清单（Config Fixes）

| 文件 | 改动 | 状态 |
|------|------|------|
| `src-tauri/Cargo.toml` | 追加 `[profile.release]`（strip/lto/opt-level） | ✅ 已应用（未提交，待 T6 构建前提交） |
| `src-tauri/tauri.conf.json` | 可选：将 `targets: "all"` 改为 `["nsis","app"]` 跳过 MSI 以加速 | ⬜ 可选 |
| `src-tauri/Cargo.toml` | 可选：`crate-type` 收敛为 `["lib"]` | ⬜ 可选 |
| `tsconfig.json` | 可选：加 `"noEmit": true` | ⬜ 可选 |
| `tauri.conf.json` | 可选：离线分发时设 `bundle.windows.webviewInstaller=false` + `webviewFixedRuntime` | ⬜ 可选（仅离线场景） |

> flowix-core **零改动**；其余均为本仓配置微调，无代码逻辑变更。

---

## 9. T6 本机 Runbook（给用户）

1. 本机开 **PowerShell / Git Bash**（管理员非必需）。
2. 确认已装：Node 22、Rustup + `x86_64-pc-windows-msvc`、VS Build Tools（MSVC）、WebView2（一般已有）。
3. `cd f:/mywork/personal-os && npm install`
4. `npm run tauri build`（首次会编译 aws-lc-sys，耐心等）。
5. 取 `src-tauri/target/release/bundle/nsis/Personal OS_1.1.0_x64-setup.exe` 分发/安装。
6. 安装后开始菜单 → `Personal OS` → 运行 `Personal OS.exe`。
7. 首次启动会在 `app_data_dir` 自动建 `personal-os.db` + `knowledge/vault`（含欢迎文档）。
8. 验证：建一篇笔记 → 搜一下 → 看 `app_data_dir/logs/app.log` 有无报错。

---

## 10. 本环境已做的准备

- ✅ 审查全部打包配置与运行时文件依赖，确认自包含、可移植。
- ✅ 应用 `[profile.release]` 瘦身（Cargo.toml，未提交）。
- ⏸️ 实际 `tauri build` 留待用户本机（沙箱无法执行）。
- ⏸️ 是否提交 `[profile.release]` 改动、是否做可选清理（crate-type/tsconfig/targets），由用户定。
