# 05 — API 契约 (IPC 命令签名)

> Personal OS v1.1.0 | 更新日期: 2025-07-05
>
> 本文档锁定全部 51 个 Tauri IPC 命令的签名。**任何命令的增删改必须同步更新本文档和 `lib.rs` 中的 `invoke_handler` 注册。**

## 命令注册位置

所有命令在 `src-tauri/src/lib.rs` 的 `tauri::generate_handler![...]` 中注册。

## 1. Projects (5)

| 命令 | 参数 | 返回值 | 前端封装 |
|------|------|--------|----------|
| `get_projects` | — | `Project[]` | `getProjects()` |
| `create_project` | title, description, owner, dueDate | `Project` | `createProject(title, desc, owner, due)` |
| `update_project` | id, title, description, owner, dueDate, progress | `void` | `updateProject(id, title, desc, owner, due, progress)` |
| `delete_project` | id | `void` | `deleteProject(id)` |
| `get_project_progress` | projectId | `f64` | `getProjectProgress(projectId)` |

## 2. Task Phases (4)

| 命令 | 参数 | 返回值 | 前端封装 |
|------|------|--------|----------|
| `get_phases` | projectId | `TaskPhase[]` | `getPhases(projectId)` |
| `create_phase` | projectId, title, targetDate?, phaseType? | `TaskPhase` | `createPhase(projectId, title, targetDate?, phaseType?)` |
| `update_phase` | id, title, targetDate?, phaseType? | `void` | `updatePhase(id, title, targetDate?, phaseType?)` |
| `delete_phase` | id | `void` | `deletePhase(id)` |

## 3. Task Mains (4)

| 命令 | 参数 | 返回值 | 前端封装 |
|------|------|--------|----------|
| `get_task_mains` | phaseId | `TaskMain[]` | `getTaskMains(phaseId)` |
| `create_task_main` | phaseId, title, priority? | `TaskMain` | `createTaskMain(phaseId, title, priority?)` |
| `update_task_main` | id, title, status, priority? | `void` | `updateTaskMain(id, title, status, priority?)` |
| `delete_task_main` | id | `void` | `deleteTaskMain(id)` |

## 4. Task Subs (5→8)

| 命令 | 参数 | 返回值 | 前端封装 |
|------|------|--------|----------|
| `get_task_subs` | mainId | `TaskSub[]` | `getTaskSubs(mainId)` |
| `create_task_sub` | mainId, title, assignee, startDate, dueDate, priority?, status?, tags? | `TaskSub` | `createTaskSub(mainId, title, assignee, start, due, priority?, status?, tags?)` |
| `toggle_task_sub` | id | `bool` | `toggleTaskSub(id)` |
| `update_task_sub` | id, title, assignee, startDate, dueDate, priority?, status?, tags? | `void` | `updateTaskSub(id, title, assignee, start, due, priority?, status?, tags?)` |
| `delete_task_sub` | id | `void` | `deleteTaskSub(id)` |
| `bulk_toggle_task_subs` | mainId, completed | `void` | `bulkToggleTaskSubs(mainId, completed)` |
| `move_task_sub` | id, direction | `void` | `moveTaskSub(id, direction)` |
| `get_task_relations` | taskId | `TaskRelation[]` | `getTaskRelations(taskId)` |

> `toggle_task_sub` 行为变更 (v1.2)：在 `todo/in_progress/done` 间推进，并回写 `completed`（done=1）；`blocked`/`cancelled` 不通过 toggle 设置。

## 5. Kanban (4)

| 命令 | 参数 | 返回值 | 前端封装 |
|------|------|--------|----------|
| `get_kanban_cards` | projectId | `KanbanCard[]` | `getKanbanCards(projectId)` |
| `create_kanban_card` | projectId, columnType, title, tags, sourceTaskId? | `KanbanCard` | `createKanbanCard(projectId, col, title, tags, sourceTaskId?)` |
| `move_kanban_card` | id, newColumn | `void` | `moveKanbanCard(id, newCol)` |
| `delete_kanban_card` | id | `void` | `deleteKanbanCard(id)` |

> `create_kanban_card` (v1.2)：`sourceTaskId` 可选，关联真实 `task_subs.id`（不再硬编码 `''`）。`move_kanban_card` (v1.2)：若卡片 `source_task_id` 非空，联动更新对应 `task_subs.status`（todo→todo / in_progress→in_progress / done→done）。

## 5.1 Task Relations (3) — v1.2 新增

| 命令 | 参数 | 返回值 | 前端封装 |
|------|------|--------|----------|
| `create_task_relation` | fromId, toId, relationType | `void` | `createTaskRelation(fromId, toId, relationType)` |
| `get_task_relations` | taskId | `TaskRelation[]` | `getTaskRelations(taskId)` |
| `delete_task_relation` | id | `void` | `deleteTaskRelation(id)` |

> `create_task_relation` 写入前做环检测：若 `fromId` 已（间接）依赖 `toId` 则返回 `Err("CYCLE_DETECTED")`。`relationType` ∈ {blocks, blocked_by, relates_to}。

## 6. Skills (4)

| 命令 | 参数 | 返回值 | 前端封装 |
|------|------|--------|----------|
| `get_skills` | — | `Skill[]` | `getSkills()` |
| `upsert_skill` | id, title, excerpt, tags, filePath | `void` | `upsertSkill(id, title, excerpt, tags, path)` |
| `scan_skills_directory` | dirPath | `Skill[]` | `scanSkillsDirectory(dirPath)` |
| `git_clone_skills` | url, targetDir | `String` | `gitCloneSkills(url, targetDir)` |

## 7. Bookmarks (5)

| 命令 | 参数 | 返回值 | 前端封装 |
|------|------|--------|----------|
| `get_bookmarks` | — | `Bookmark[]` | `getBookmarks()` |
| `create_bookmark` | category, title, url | `Bookmark` | `createBookmark(cat, title, url)` |
| `update_bookmark` | id, category, title, url | `void` | `updateBookmark(id, cat, title, url)` |
| `delete_bookmark` | id | `void` | `deleteBookmark(id)` |
| `open_external_url` | url | `void` | `openExternalUrl(url)` |

## 8. Reviews (3)

| 命令 | 参数 | 返回值 | 前端封装 |
|------|------|--------|----------|
| `get_reviews` | — | `Review[]` | `getReviews()` |
| `upsert_review` | date, filePath, templateUsed | `void` | `upsertReview(date, path, template)` |
| `generate_daily_review` | reviewRoot | `String` (文件路径) | `generateDailyReview(root)` |

## 9. Settings (2)

| 命令 | 参数 | 返回值 | 前端封装 |
|------|------|--------|----------|
| `get_setting` | key | `String` | `getSetting(key)` |
| `set_setting` | key, value | `void` | `setSetting(key, value)` |

## 10. Global Search & Backlinks (2)

| 命令 | 参数 | 返回值 | 前端封装 |
|------|------|--------|----------|
| `global_search` | query | `GlobalSearchHit[]` | `globalSearch(query)` |
| `find_backlinks` | pageName, workspaceRoot | `Backlink[]` | `findBacklinks(pageName, root)` |

## 11. System / CLI / Git (3)

| 命令 | 参数 | 返回值 | 前端封装 |
|------|------|--------|----------|
| `detect_cli_tool` | name | `CliToolInfo` | `detectCliTool(name)` |
| `git_status` | repoPath | `GitStatus` | `gitStatus(repoPath)` |
| `git_commit_push` | repoPath, message | `String` | `gitCommitPush(repoPath, msg)` |

## 12. Chat / AI Agent (2)

| 命令 | 参数 | 返回值 | 前端封装 |
|------|------|--------|----------|
| `get_context` | — | `AppContext` | `getContext()` |
| `chat_execute` | message | `void` (流式推送 via `chat-stream` event) | `chatExecute(message)` |

### Chat 斜杠命令

| 命令 | 说明 |
|------|------|
| `/help` | 显示帮助 |
| `/status` | 查看 AI 状态 |
| `/clear` | 清除聊天历史 (返回 Err("CLEAR_CHAT")) |
| `/provider [name]` | 查看/切换 AI 提供者 |
| `/decompose <desc>` | AI 分解项目为任务 |
| `/analyze <path>` | AI 分析文件/Skill |
| `/context` | 工作区上下文 |
| `/git` | 显示 Git 状态 |

## 13. Filesystem (8)

| 命令 | 参数 | 返回值 | 前端封装 |
|------|------|--------|----------|
| `read_directory_tree` | path, depth? | `FsEntry[]` | `readDirectoryTree(path, depth?)` |
| `read_text_file` | path | `String` | `readTextFile(path)` |
| `write_text_file` | path, content | `void` | `writeTextFile(path, content)` |
| `create_directory` | path | `void` | `createDirectory(path)` |
| `delete_file` | path | `void` | `deleteFileOrDir(path)` |
| `rename_file` | oldPath, newPath | `void` | `renameFile(old, new)` |
| `parse_frontmatter` | content | `[String, String]` (fm_json, body) | `parseFrontmatter(content)` |
| `get_app_data_dir` | — | `String` | `getAppDataDir()` |

## 类型定义

### 前端类型 (`src/types/index.ts`)

```typescript
type ModuleId = 'projects' | 'skills' | 'writing' | 'online-docs' | 'review' | 'settings';
type KanbanColumn = 'todo' | 'in_progress' | 'done';

interface Project { id, title, description, owner, due_date, progress }
interface TaskPhase { id, project_id, title, target_date, phase_type, sort_order }
interface TaskMain { id, phase_id, title, status, priority, sort_order }
interface TaskSub { id, main_id, title, assignee, start_date, due_date, completed, status, priority, tags, sort_order }
interface TaskRelation { id, from_id, to_id, relation_type }
interface KanbanCard { id, project_id, column_type, title, tags, source_task_id, sort_order }
interface Skill { id, title, excerpt, tags, file_path }
interface Bookmark { id, category, title, url, sort_order }
interface Review { date, file_path, template_used }
interface FsEntry { name, path, is_dir, children }
interface AppSettings { workspace_root, skills_root, review_root }
```

### 后端类型 (`commands.rs`)

Rust 端类型使用 `#[derive(Serialize, Deserialize)]`，字段名使用 snake_case，与前端类型一一对应。

## 命名约定

- **Rust 命令名**: `snake_case`（如 `get_projects`）
- **前端封装名**: `camelCase`（如 `getProjects`）
- **参数名**: Rust 端 `snake_case`，前端传递时 Tauri 自动转换为 `camelCase`
- **事件名**: `kebab-case`（如 `chat-stream`）

## 命令总数: 60（v1.2 较 v1.1 增加 9 个：create/update_phase 扩展、create/update_task_main 扩展、create/update_task_sub 扩展、create/get/delete_task_relation 新增 3 个）
