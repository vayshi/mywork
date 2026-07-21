# Test Coverage Inventory

Generated: 2026-07-17T11:30:00.000Z

## Summary

| Suite | Test Files / Modules | Test Cases | Untested Source Files |
|---|---|---|---|
| Frontend (Vitest) | 15 | 76 | 50 |
| Rust (cargo test) | 16 | 211 | 12 |

## Frontend Test Files

| Test File | Covers Source | Test Cases |
|---|---|---|
| `src\components\common\ConfirmDialog.test.tsx` | `src\components\common\ConfirmDialog` | 5 |
| `src\components\common\GlobalSearch.test.tsx` | `src\components\common\GlobalSearch` | 5 |
| `src\components\common\ProgressBar.test.tsx` | `src\components\common\ProgressBar` | 4 |
| `src\hooks\useAsyncData.test.tsx` | `src\hooks\useAsyncData` | 6 |
| `src\hooks\useChat.test.ts` | `src\hooks\useChat` | 9 |
| `src\hooks\useCmdK.test.ts` | `src\hooks\useCmdK` | 4 |
| `src\hooks\useNotify.test.tsx` | `src\hooks\useNotify` | 4 |
| `src\modules\dashboard\DashboardModule.test.tsx` | `src\modules\dashboard\DashboardModule` | 3 |
| `src\modules\dashboard\SentinelBar.test.tsx` | `src\modules\dashboard\SentinelBar` | 8 |
| `src\modules\memory\KnowledgeView.test.tsx` | `src\modules\memory\KnowledgeView` | 8 |
| `src\modules\projects\BacklogView.test.tsx` | `src\modules\projects\BacklogView` | 4 |
| `src\modules\projects\ProjectDetail.test.tsx` | `src\modules\projects\ProjectDetail` | 6 |
| `src\modules\projects\ProjectList.test.tsx` | `src\modules\projects\ProjectList` | 4 |
| `src\modules\skills\SkillsModule.test.tsx` | `src\modules\skills\SkillsModule` | 3 |
| `src\stores\appStore.test.ts` | `src\stores\appStore` | 3 |

## Frontend Untested Source Files

### `src`

- `src\App.tsx`
- `src\main.tsx`
- `src\vite-env.d.ts`

### `src\components\common`

- `src\components\common\GlobalSearch.tsx`
- `src\components\common\ProgressBar.tsx`
- `src\components\common\index.ts`

### `src\components\icons`

- `src\components\icons\index.tsx`

### `src\components\layout`

- `src\components\layout\Sidebar.tsx`
- `src\components\layout\SidebarChat.tsx`
- `src\components\layout\Topbar.tsx`
- `src\components\layout\navConfig.ts`

### `src\hooks`

- `src\hooks\useAsyncData.ts`
- `src\hooks\useChat.ts`
- `src\hooks\useCmdK.ts`
- `src\hooks\useDueNotify.ts`
- `src\hooks\useNetworkStatus.ts`
- `src\hooks\useNotify.tsx`

### `src\modules\concierge`

- `src\modules\concierge\ConciergeModule.tsx`
- `src\modules\concierge\KnowledgeView.tsx`
- `src\modules\concierge\PlanCard.tsx`

### `src\modules\dashboard`

- `src\modules\dashboard\Card.tsx`
- `src\modules\dashboard\DashboardModule.tsx`
- `src\modules\dashboard\QuickActions.tsx`
- `src\modules\dashboard\Section.tsx`
- `src\modules\dashboard\SentinelBar.tsx`

### `src\modules\dashboard\cards`

- `src\modules\dashboard\cards\ProjectsCard.tsx`
- `src\modules\dashboard\cards\TodoCard.tsx`

### `src\modules\dashboard\widgets`

- `src\modules\dashboard\widgets\Countdown.tsx`
- `src\modules\dashboard\widgets\Pomodoro.tsx`
- `src\modules\dashboard\widgets\WeekCalendar.tsx`

### `src\modules\online-docs`

- `src\modules\online-docs\OnlineDocsModule.tsx`

### `src\modules\projects`

- `src\modules\projects\BacklogView.tsx`
- `src\modules\projects\GanttChart.tsx`
- `src\modules\projects\KanbanBoard.tsx`
- `src\modules\projects\ProjectDetail.tsx`
- `src\modules\projects\ProjectList.tsx`
- `src\modules\projects\ProjectsModule.tsx`
- `src\modules\projects\TimeViews.tsx`

### `src\modules\review`

- `src\modules\review\ReviewModule.tsx`

### `src\modules\settings`

- `src\modules\settings\SettingsModule.tsx`

### `src\modules\skills`

- `src\modules\skills\SkillLane.tsx`
- `src\modules\skills\SkillsModule.tsx`

### `src\modules\writing`

- `src\modules\writing\EditorPane.tsx`
- `src\modules\writing\FileTree.tsx`
- `src\modules\writing\WritingModule.tsx`

### `src\services`

- `src\services\tauri.ts`

### `src\stores`

- `src\stores\appStore.ts`

### `src\test`

- `src\test\setup.ts`

### `src\types`

- `src\types\index.ts`

### `src\utils`

- `src\utils\tags.ts`

## Rust Tested Modules

| Module | Test Cases |
|---|---|
| `src-tauri\src\adapter\feishu.rs` | 32 |
| `src-tauri\src\adapter\http.rs` | 32 |
| `src-tauri\src\agent\dream.rs` | 34 |
| `src-tauri\src\agent\mcp.rs` | 32 |
| `src-tauri\src\agent\sentinel.rs` | 20 |
| `src-tauri\src\agent\tools.rs` | 34 |
| `src-tauri\src\agent\types.rs` | 5 |
| `src-tauri\src\agent\loop_runner.rs` | 6 |
| `src-tauri\src\commands\bookmarks.rs` | 5 |
| `src-tauri\src\commands\concierge.rs` | 5 |
| `src-tauri\src\commands\knowledge.rs` | 12 |
| `src-tauri\src\commands\mcp.rs` | 2 |
| `src-tauri\src\commands\plan.rs` | 5 |
| `src-tauri\src\commands\projects.rs` | 1 |
| `src-tauri\src\db.rs` | 5 |
| `src-tauri\src\fs.rs` | 18 |
| `src-tauri\src\logger.rs` | 3 |
| `src-tauri\src\wiki\ingest.rs` | 11 |

## Rust Untested Modules

- `src-tauri\src\adapter\mod.rs`
- `src-tauri\src\commands\bookmarks.rs`
- `src-tauri\src\commands\chat.rs`
- `src-tauri\src\commands\dashboard.rs`
- `src-tauri\src\commands\mod.rs`
- `src-tauri\src\commands\projects.rs`
- `src-tauri\src\commands\reviews.rs`
- `src-tauri\src\commands\search.rs`
- `src-tauri\src\commands\skills.rs`
- `src-tauri\src\commands\system.rs`
- `src-tauri\src\lib.rs`
- `src-tauri\src\main.rs`

## Highest-Value Coverage Gaps

1. **Projects module** — KanbanBoard, GanttChart, TimeViews, ProjectsModule have no tests (ProjectDetail and BacklogView are now covered).
2. **Dashboard module** — Card, QuickActions, Section, widgets (Countdown, Pomodoro, WeekCalendar), and cards (ProjectsCard, TodoCard) lack tests (DashboardModule and SentinelBar are now covered).
3. **Skills module** — SkillLane and SkillsModule UI interactions lack tests (SkillsModule has basic render tests).
4. **Concierge module** — ConciergeModule and PlanCard lack tests (KnowledgeView is now covered).
5. **Hooks** — useNetworkStatus, useDueNotify lack tests (useCmdK and useNotify are now covered).
6. **Rust command modules** — skills, bookmarks, dashboard, reviews, search, system, and chat have limited or no direct unit tests beyond `db.rs`, `fs.rs`, and `knowledge.rs`.
