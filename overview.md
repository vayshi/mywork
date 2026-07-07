# P1-6 迭代/Sprint Backlog — 实现完成概览

> 日期: 2026-07-07 | 模块: 项目计划 (projects) | 路线: P1 第六项（收官）

## 一、目标
给阶段增加「迭代」语义（不同底色呈现），并提供按优先级排序的 Backlog 子视图列出未完成任务。不含 Scrum 速度估算等重度机制。

## 二、关键发现（省掉大量工作）
探查确认 `phase_type` 在三层早已预留 `iteration`：
- `db.rs`：注释 `phase | milestone | iteration`，自由 `String` 列；
- `types/index.ts`：`phase_type: 'phase' | 'milestone' | 'iteration'` 联合类型；
- `ProjectDetail.tsx`：`PHASE_TYPE_META` 含 `iteration`，编辑弹窗 `<select>` 已有「迭代」选项；
- `projects.css`：`.phase-type-badge.type-iteration` 样式已存在。
→ **数据层零改动、零迁移、零新表**。

## 三、实现内容
### 1. 迭代阶段底色
- `ProjectDetail.tsx`：阶段容器 `task-phase` 按 `phase_type==='iteration'` 加 `phase-iteration` 类。
- `projects.css`：新增 `.task-phase.phase-iteration`（accent 左条 3px + `color-mix` 7% accent 底色 + hover 强化边框），与既有迭代 badge 配色一致，追求 subtle premium。

### 2. Backlog 子视图（新组件）
- 新建 `BacklogView.tsx`，**复用 `get_gantt_data(projectId)` 零新 IPC**：
  - 扁平化 subs → 过滤 `done`/`cancelled` → 按阶段分组 → 组内按优先级（urgent 在前）再按 due_date 升序排序。
  - 每条：优先级点（四色，urgent 带光晕）+ 标题 + 状态药丸（5 态配色）+ @负责人 + 📅到期。
  - 迭代阶段分组以 `.group-iteration` 同款 accent 底色突出。
  - 含无项目提示 / 空态(🎉) / 加载态。
- `ProjectsModule.tsx`：`ProjectView` 加 `'backlog'`、tabs 加「Backlog」、渲染 `<BacklogView>`。
- `projects.css`：新增 `.backlog-*` 一整套样式，沿用 oklch 令牌 + `color-mix` 明暗自适应。

## 四、验证结果（全绿）
| 项目 | 结果 |
|------|------|
| `cargo test --lib` | 23 / 23 ✅ |
| `npx tsc --noEmit` | 无错误 ✅ |
| `npx vitest run` | 33 / 33 ✅ |
| `npx vite build` | 成功（ProjectsModule 42.92 kB CSS / 47.50 kB JS）✅ |

## 五、文档与记忆同步
- `docs/项目计划模块功能补充计划.md`：P1-6 标注 `✅ 已实现（2026-07-07）`，补充实际实现（零迁移原因、Backlog 复用甘特接口、CSS 细节）。
- 每日记忆：`.workbuddy/memory/2026-07-07.md` 追加 P1-6 小节，P1 进度行更新为「全完成」。

## 六、P1 路线收官
- ✅ P1-1 标签 · ✅ P1-2 番茄钟打通 · ✅ P1-3 筛选排序搜索 · ✅ P1-4 变更时间线 · ✅ P1-5 完成趋势图 · ✅ P1-6 迭代 Backlog
- **下一步**：进入 P2（P2-1 到期桌面通知 ⭐ / P2-2 任务附件 / P2-3 项目模板复制 / P2-4 自定义字段——原计划建议用标签+优先级替代，优先级低）。
