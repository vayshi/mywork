# Test Coverage Inventory

Generated: 2026-07-08T11:57:45.415Z

## Summary

| Suite | Test Files / Modules | Test Cases | Untested Source Files |
|---|---|---|---|
| Frontend (Vitest) | 7 | 37 | 50 |
| Rust (cargo test) | 6 | 44 | 12 |

## Frontend Test Files

| Test File | Covers Source | Test Cases |
|---|---|---|
| `src\components\common\GlobalSearch.test.tsx` | `src\components\common\GlobalSearch` | 5 |
| `src\components\common\ProgressBar.test.tsx` | `src\components\common\ProgressBar` | 4 |
| `src\hooks\useAsyncData.test.tsx` | `src\hooks\useAsyncData` | 6 |
| `src\hooks\useChat.test.ts` | `src\hooks\useChat` | 11 |
| `src\modules\concierge\PlanCard.test.tsx` | `src\modules\concierge\PlanCard` | 4 |
| `src\modules\projects\ProjectList.test.tsx` | `src\modules\projects\ProjectList` | 4 |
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
| `src-tauri\src\agent.rs` | 4 |
| `src-tauri\src\commands\concierge.rs` | 5 |
| `src-tauri\src\commands\knowledge.rs` | 7 |
| `src-tauri\src\commands\plan.rs` | 5 |
| `src-tauri\src\db.rs` | 5 |
| `src-tauri\src\fs.rs` | 18 |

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

1. **Projects module** — ProjectDetail, BacklogView, KanbanBoard, GanttChart, TimeViews have no tests.
2. **Dashboard module** — DashboardModule, widgets, cards, countdown, pomodoro lack tests.
3. **Skills module** — SkillsModule and SkillLane lack tests.
4. **Concierge module** — ConciergeModule and KnowledgeView lack tests.
5. **Hooks** — useCmdK, useNetworkStatus, useDueNotify, useNotify lack tests.
6. **Rust command modules** — projects, skills, bookmarks, dashboard, reviews, search, system, concierge, knowledge, fs, agent have no direct unit tests beyond `db.rs`.
