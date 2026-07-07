import { invoke } from '@tauri-apps/api/core';
import type {
  Project,
  TaskPhase,
  TaskMain,
  TaskSub,
  TaskRelation,
  KanbanCard,
  Skill,
  SkillCategory,
  Bookmark,
  FsEntry,
  DashboardSection,
  DashboardCard,
  DashboardSectionType,
  DashboardCardType,
  PomodoroSession,
  Countdown,
  HeatmapRecord,
  WeekTaskItem,
  SelectableSub,
  FocusSeconds,
  DueTask,
  TaskActivity,
  CompletionTrendPoint,
  HealthScore,
  RiskFinding,
  AgentPermission,
  ConciergePlan,
  PlanSelection,
  KbHit,
} from '@/types';

// ═════════════════════════════════════════════════════
// PROJECTS
// ═════════════════════════════════════════════════════

export const getProjects = () => invoke<Project[]>('get_projects');
export const createProject = (title: string, description: string, owner: string, due_date: string) =>
  invoke<Project>('create_project', { title, description, owner, dueDate: due_date });
export const deleteProject = (id: string) => invoke<void>('delete_project', { id });
export const getProjectProgress = (projectId: string) => invoke<number>('get_project_progress', { projectId });

// ═════════════════════════════════════════════════════
// GLOBAL SEARCH
// ═════════════════════════════════════════════════════

export interface GlobalSearchHit {
  id: string;
  title: string;
  subtitle: string;
  category: string;
}

export const globalSearch = (query: string) => invoke<GlobalSearchHit[]>('global_search', { query });

// ═════════════════════════════════════════════════════
// TASK PHASES
// ═════════════════════════════════════════════════════

export const getPhases = (projectId: string) => invoke<TaskPhase[]>('get_phases', { projectId });
export const createPhase = (projectId: string, title: string, targetDate?: string, phaseType?: string) =>
  invoke<TaskPhase>('create_phase', { projectId, title, targetDate, phaseType });
export const updatePhase = (id: string, title: string, targetDate?: string, phaseType?: string) =>
  invoke<void>('update_phase', { id, title, targetDate, phaseType });
export const deletePhase = (id: string) => invoke<void>('delete_phase', { id });

// ═════════════════════════════════════════════════════
// TASK MAINS
// ═════════════════════════════════════════════════════

export const getTaskMains = (phaseId: string) => invoke<TaskMain[]>('get_task_mains', { phaseId });
export const createTaskMain = (phaseId: string, title: string, priority?: string) =>
  invoke<TaskMain>('create_task_main', { phaseId, title, priority });
export const updateTaskMain = (id: string, title: string, status: string, priority?: string) =>
  invoke<void>('update_task_main', { id, title, status, priority });
export const deleteTaskMain = (id: string) => invoke<void>('delete_task_main', { id });

// ═════════════════════════════════════════════════════
// TASK SUBS
// ═════════════════════════════════════════════════════

export const getTaskSubs = (mainId: string) => invoke<TaskSub[]>('get_task_subs', { mainId });
export const createTaskSub = (
  mainId: string,
  title: string,
  assignee: string,
  startDate: string,
  dueDate: string,
  priority?: string,
  status?: string,
  tags?: string,
) => invoke<TaskSub>('create_task_sub', { mainId, title, assignee, startDate, dueDate, priority, status, tags });
export const toggleTaskSub = (id: string) => invoke<boolean>('toggle_task_sub', { id });
export const updateTaskSub = (
  id: string,
  title: string,
  assignee: string,
  startDate: string,
  dueDate: string,
  priority?: string,
  status?: string,
  tags?: string,
) => invoke<void>('update_task_sub', { id, title, assignee, startDate, dueDate, priority, status, tags });
export const deleteTaskSub = (id: string) => invoke<void>('delete_task_sub', { id });
export const bulkToggleTaskSubs = (mainId: string, completed: boolean) =>
  invoke<void>('bulk_toggle_task_subs', { mainId, completed });
export const moveTaskSub = (id: string, direction: 'up' | 'down') =>
  invoke<void>('move_task_sub', { id, direction });
export const getTaskRelations = (taskId: string) => invoke<TaskRelation[]>('get_task_relations', { taskId });
export const createTaskRelation = (fromId: string, toId: string, relationType: string) =>
  invoke<void>('create_task_relation', { fromId, toId, relationType });
export const deleteTaskRelation = (id: string) => invoke<void>('delete_task_relation', { id });
export const getGanttData = (projectId: string) =>
  invoke<{ phases: TaskPhase[]; mains: TaskMain[]; subs: TaskSub[]; relations: TaskRelation[] }>('get_gantt_data', { projectId });

// ═════════════════════════════════════════════════════
// KANBAN
// ═════════════════════════════════════════════════════

export const getKanbanCards = (projectId: string) => invoke<KanbanCard[]>('get_kanban_cards', { projectId });
export const createKanbanCard = (
  projectId: string,
  columnType: string,
  title: string,
  tags: string,
  sourceTaskId?: string,
) => invoke<KanbanCard>('create_kanban_card', { projectId, columnType, title, tags, sourceTaskId });
export const moveKanbanCard = (id: string, newColumn: string) =>
  invoke<void>('move_kanban_card', { id, newColumn });
export const deleteKanbanCard = (id: string) => invoke<void>('delete_kanban_card', { id });

// ═════════════════════════════════════════════════════
// SKILLS
// ═════════════════════════════════════════════════════

export const getSkills = () => invoke<Skill[]>('get_skills');
export const scanSkillsDirectory = (dirPath: string) => invoke<Skill[]>('scan_skills_directory', { dirPath });
export const translateSkillExcerpts = () => invoke<number>('translate_skill_excerpts');

// ── Skill Categories ──
export const getSkillCategories = () => invoke<SkillCategory[]>('get_skill_categories');
export const createSkillCategory = (name: string, color: string) =>
  invoke<SkillCategory>('create_skill_category', { name, color });
export const updateSkillCategory = (id: string, name?: string, color?: string) =>
  invoke<void>('update_skill_category', { id, name, color });
export const deleteSkillCategory = (id: string) =>
  invoke<void>('delete_skill_category', { id });
export const moveSkillCategory = (skillId: string, newCategoryId: string, newSortOrder: number) =>
  invoke<void>('move_skill_category', { skillId, newCategoryId, newSortOrder });
export const reorderSkillCategories = (ids: string[]) =>
  invoke<void>('reorder_skill_categories', { ids });
export const debugSkillsState = () => invoke<string>('debug_skills_state');

// ═════════════════════════════════════════════════════
// BOOKMARKS
// ═════════════════════════════════════════════════════

export const getBookmarks = () => invoke<Bookmark[]>('get_bookmarks');
export const createBookmark = (category: string, title: string, url: string) =>
  invoke<Bookmark>('create_bookmark', { category, title, url });
export const updateBookmark = (id: string, category: string, title: string, url: string) =>
  invoke<void>('update_bookmark', { id, category, title, url });
export const deleteBookmark = (id: string) => invoke<void>('delete_bookmark', { id });
export const openExternalUrl = (url: string) => invoke<void>('open_external_url', { url });

// ═════════════════════════════════════════════════════
// REVIEWS
// ═════════════════════════════════════════════════════

export const generateDailyReview = (reviewRoot: string) =>
  invoke<string>('generate_daily_review', { reviewRoot });

// ═════════════════════════════════════════════════════
// SETTINGS
// ═════════════════════════════════════════════════════

export const getSetting = (key: string) => invoke<string>('get_setting', { key });
export const setSetting = (key: string, value: string) => invoke<void>('set_setting', { key, value });

// ═════════════════════════════════════════════════════
// SYSTEM — CLI DETECTION & GIT
// ═════════════════════════════════════════════════════

export interface CliToolInfo {
  name: string;
  found: boolean;
  path: string;
  version: string | null;
}

export interface GitStatus {
  branch: string;
  changes: number;
  ahead: number;
  behind: number;
  last_commit: string;
}

export const detectCliTool = (name: string) => invoke<CliToolInfo>('detect_cli_tool', { name });
export const gitStatus = (repoPath: string) => invoke<GitStatus>('git_status', { repoPath });
export const gitCommitPush = (repoPath: string, message: string) =>
  invoke<string>('git_commit_push', { repoPath, message });

// ═════════════════════════════════════════════════════
// CHAT / AI AGENT
// ═════════════════════════════════════════════════════

export const chatExecute = (message: string) => invoke<void>('chat_execute', { message });

// ═══════════════════════════════════════
// CONCIERGE & KNOWLEDGE (P1 AI 原生最小闭环)
// ═══════════════════════════════════════

/** 自然语言生成结构化计划（不写库）。 */
export const conciergePlan = (nl: string) =>
  invoke<ConciergePlan>('concierge_plan', { nl });
/** 把计划落库为项目（可选部分采纳）。 */
export const createProjectFromPlan = (plan: ConciergePlan, selected?: PlanSelection) =>
  invoke<Project>('create_project_from_plan', { plan, selected });
/** 全量重建 FTS5 知识库索引，返回写入行数。 */
export const rebuildKbIndex = () => invoke<number>('rebuild_kb_index');
/** FTS5 全文检索，返回命中列表。 */
export const searchKb = (query: string, limit?: number) =>
  invoke<KbHit[]>('search_kb', { query, limit });

// ═════════════════════════════════════════════════════
// FILESYSTEM
// ═════════════════════════════════════════════════════

export const readDirectoryTree = (path: string, depth?: number) =>
  invoke<FsEntry[]>('read_directory_tree', { path, depth });
export const readTextFile = (path: string) => invoke<string>('read_text_file', { path });
export const writeTextFile = (path: string, content: string) =>
  invoke<void>('write_text_file', { path, content });
export const createDirectory = (path: string) => invoke<void>('create_directory', { path });
export const deleteFileOrDir = (path: string) => invoke<void>('delete_file', { path });
export const renameFile = (oldPath: string, newPath: string) =>
  invoke<void>('rename_file', { oldPath, newPath });

// ═════════════════════════════════════════════════════
// DASHBOARD — SECTIONS
// ═════════════════════════════════════════════════════

export const getDashboardSections = () => invoke<DashboardSection[]>('get_dashboard_sections');
export const createDashboardSection = (title: string, sectionType: DashboardSectionType) =>
  invoke<DashboardSection>('create_dashboard_section', { title, sectionType });
export const updateDashboardSection = (
  id: string,
  payload: { title?: string; sectionType?: DashboardSectionType; collapsed?: boolean },
) =>
  invoke<void>('update_dashboard_section', {
    id,
    title: payload.title,
    sectionType: payload.sectionType,
    collapsed: payload.collapsed,
  });
export const deleteDashboardSection = (id: string) =>
  invoke<void>('delete_dashboard_section', { id });
export const reorderDashboardSections = (ids: string[]) =>
  invoke<void>('reorder_dashboard_sections', { ids });

// ═════════════════════════════════════════════════════
// DASHBOARD — CARDS
// ═════════════════════════════════════════════════════

export const getDashboardCards = (sectionId: string) =>
  invoke<DashboardCard[]>('get_dashboard_cards', { sectionId });
export const createDashboardCard = (
  sectionId: string,
  cardType: DashboardCardType,
  content: string,
  sourceTaskId?: string,
  gcol?: number,
  grow?: number,
) =>
  invoke<DashboardCard>('create_dashboard_card', {
    sectionId,
    cardType,
    content,
    sourceTaskId,
    gcol,
    grow,
  });
export const updateDashboardCard = (
  id: string,
  payload: {
    cardType?: DashboardCardType;
    content?: string;
    sourceTaskId?: string;
    gcol?: number;
    grow?: number;
  },
) =>
  invoke<void>('update_dashboard_card', {
    id,
    cardType: payload.cardType,
    content: payload.content,
    sourceTaskId: payload.sourceTaskId,
    gcol: payload.gcol,
    grow: payload.grow,
  });
export const deleteDashboardCard = (id: string) =>
  invoke<void>('delete_dashboard_card', { id });
export const reorderDashboardCards = (ids: string[]) =>
  invoke<void>('reorder_dashboard_cards', { ids });

// ═════════════════════════════════════════════════════
// DASHBOARD — POMODORO
// ═════════════════════════════════════════════════════

export const completePomodoro = (
  activity: string,
  taskSubId: string | null,
  startedAt: string,
  durationSec: number,
) =>
  invoke<PomodoroSession>('complete_pomodoro', {
    activity,
    taskSubId,
    startedAt,
    durationSec,
  });
export const getPomodoroToday = () => invoke<PomodoroSession[]>('get_pomodoro_today');
export const getPomodoroStats = () => invoke<[number, number]>('get_pomodoro_stats');

/** List subtasks that can be linked to a pomodoro session (optionally scoped to a project). */
export const getSelectableTaskSubs = (projectId?: string) =>
  invoke<SelectableSub[]>('get_selectable_task_subs', { projectId: projectId ?? null });

/** Aggregate focus seconds per subtask for the given ids. */
export const getFocusSeconds = (subIds: string[]) =>
  invoke<FocusSeconds[]>('get_focus_seconds', { subIds });

export const getTaskActivity = (taskId: string) =>
  invoke<TaskActivity[]>('get_task_activity', { taskId });

/** Daily completed-task count trend for a project (P1-5). */
export const getCompletionTrend = (projectId: string, days?: number) =>
  invoke<CompletionTrendPoint[]>('get_completion_trend', { projectId, days });

// ═════════════════════════════════════════════════════
// DASHBOARD — COUNTDOWN
// ═════════════════════════════════════════════════════

export const getCountdowns = () => invoke<Countdown[]>('get_countdowns');
export const createCountdown = (
  title: string,
  targetDate: string,
  sourceProjectId?: string,
) =>
  invoke<Countdown>('create_countdown', { title, targetDate, sourceProjectId });
export const updateCountdown = (
  id: string,
  payload: { title?: string; targetDate?: string; sourceProjectId?: string },
) =>
  invoke<void>('update_countdown', {
    id,
    title: payload.title,
    targetDate: payload.targetDate,
    sourceProjectId: payload.sourceProjectId,
  });
export const deleteCountdown = (id: string) => invoke<void>('delete_countdown', { id });

// ═════════════════════════════════════════════════════
// DASHBOARD — HEATMAP
// ═════════════════════════════════════════════════════

export const getHeatmapRecords = () => invoke<HeatmapRecord[]>('get_heatmap_records');
export const upsertHeatmapRecord = (date: string, value: number, label?: string) =>
  invoke<void>('upsert_heatmap_record', { date, value, label });

// ═════════════════════════════════════════════════════
// DASHBOARD — AGGREGATION HELPERS
// ═════════════════════════════════════════════════════

export const getDashboardWeekTasks = () => invoke<WeekTaskItem[]>('get_dashboard_week_tasks');

// ═══════════════════════════════════════════════════════
// PROJECTS — DUE TASKS (P2-1 notification source)
// ═══════════════════════════════════════════════════════

export const getDueTasks = () => invoke<DueTask[]>('get_due_tasks');

// ═════════════════════════════════════════
// AGENT / SENTINEL (P0 AI 原生地基)
// ═══════════════════════════════════════

export const getHealthScores = () => invoke<HealthScore[]>('get_health_scores');
export const getRiskFindings = () => invoke<RiskFinding[]>('get_risk_findings');
export const dismissFinding = (id: string) => invoke<void>('dismiss_finding', { id });
export const rescanSentinel = () => invoke<void>('rescan_sentinel');
export const getAgentPermissions = () => invoke<AgentPermission[]>('get_agent_permissions');
export const setAgentPermission = (tool: string, level: string) =>
  invoke<void>('set_agent_permission', { tool, level });
// 哨兵总开关（用户手动控制）
export const getSentinelEnabled = () => invoke<boolean>('get_sentinel_enabled');
export const setSentinelEnabled = (enabled: boolean) =>
  invoke<void>('set_sentinel_enabled', { enabled });
