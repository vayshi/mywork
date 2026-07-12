import { invoke } from '@tauri-apps/api/core';
import { logger } from '../utils/logger';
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
  DueSub,
  TaskActivity,
  CompletionTrendPoint,
  HealthScore,
  RiskFinding,
  AgentPermission,
  ConciergePlan,
  PlanSelection,
  KbHit,
  Learning,
  Decision,
  StrategyDoc,
  WikiIndex,
  IngestResult,
  LintResult,
} from '@/types';

/**
 * 安全 invoke 包装器：调用 Tauri 命令，失败时记录结构化错误日志后 rethrow。
 *
 * @param cmd - Tauri 命令名（如 'create_project'）
 * @param args - 命令参数对象
 * @returns 命令返回值
 * @throws 原始 Tauri 错误（rethrow 保持现有错误处理契约不变）
 */
async function safeInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    // 仅记录键名，不记录值（避免大对象噪声和隐私泄露）
    const argSummary = args ? Object.keys(args).join(',') : '(none)';
    logger.error('[tauri] invoke failed:', cmd, 'args=', argSummary, 'error=', e);
    throw e;
  }
}

// ═════════════════════════════════════════════════════
// PROJECTS
// ═════════════════════════════════════════════════════

export const getProjects = () => safeInvoke<Project[]>('get_projects');
export const createProject = (title: string, description: string, owner: string, due_date: string) =>
  safeInvoke<Project>('create_project', { title, description, owner, dueDate: due_date });
export const deleteProject = (id: string) => safeInvoke<void>('delete_project', { id });
export const getProjectProgress = (projectId: string) => safeInvoke<number>('get_project_progress', { projectId });

// ═════════════════════════════════════════════════════
// GLOBAL SEARCH
// ═════════════════════════════════════════════════════

export interface GlobalSearchHit {
  id: string;
  title: string;
  subtitle: string;
  category: string;
}

export const globalSearch = (query: string) => safeInvoke<GlobalSearchHit[]>('global_search', { query });

// ═════════════════════════════════════════════════════
// TASK PHASES
// ═════════════════════════════════════════════════════

export const getPhases = (projectId: string) => safeInvoke<TaskPhase[]>('get_phases', { projectId });
export const createPhase = (projectId: string, title: string, targetDate?: string, phaseType?: string) =>
  safeInvoke<TaskPhase>('create_phase', { projectId, title, targetDate, phaseType });
export const updatePhase = (id: string, title: string, targetDate?: string, phaseType?: string) =>
  safeInvoke<void>('update_phase', { id, title, targetDate, phaseType });
export const deletePhase = (id: string) => safeInvoke<void>('delete_phase', { id });

// ═════════════════════════════════════════════════════
// TASK MAINS
// ═════════════════════════════════════════════════════

export const getTaskMains = (phaseId: string) => safeInvoke<TaskMain[]>('get_task_mains', { phaseId });
export const createTaskMain = (phaseId: string, title: string, priority?: string) =>
  safeInvoke<TaskMain>('create_task_main', { phaseId, title, priority });
export const updateTaskMain = (id: string, title: string, status: string, priority?: string) =>
  safeInvoke<void>('update_task_main', { id, title, status, priority });
export const deleteTaskMain = (id: string) => safeInvoke<void>('delete_task_main', { id });

// ═════════════════════════════════════════════════════
// TASK SUBS
// ═════════════════════════════════════════════════════

export const getTaskSubs = (mainId: string) => safeInvoke<TaskSub[]>('get_task_subs', { mainId });
export const createTaskSub = (
  mainId: string,
  title: string,
  assignee: string,
  startDate: string,
  dueDate: string,
  priority?: string,
  status?: string,
  tags?: string,
) => safeInvoke<TaskSub>('create_task_sub', { mainId, title, assignee, startDate, dueDate, priority, status, tags });
export const toggleTaskSub = (id: string) => safeInvoke<boolean>('toggle_task_sub', { id });
export const updateTaskSub = (
  id: string,
  title: string,
  assignee: string,
  startDate: string,
  dueDate: string,
  priority?: string,
  status?: string,
  tags?: string,
) => safeInvoke<void>('update_task_sub', { id, title, assignee, startDate, dueDate, priority, status, tags });
export const deleteTaskSub = (id: string) => safeInvoke<void>('delete_task_sub', { id });
export const bulkToggleTaskSubs = (mainId: string, completed: boolean) =>
  safeInvoke<void>('bulk_toggle_task_subs', { mainId, completed });
export const moveTaskSub = (id: string, direction: 'up' | 'down') =>
  safeInvoke<void>('move_task_sub', { id, direction });
export const getTaskRelations = (taskId: string) => safeInvoke<TaskRelation[]>('get_task_relations', { taskId });
export const createTaskRelation = (fromId: string, toId: string, relationType: string) =>
  safeInvoke<void>('create_task_relation', { fromId, toId, relationType });
export const deleteTaskRelation = (id: string) => safeInvoke<void>('delete_task_relation', { id });
export const getGanttData = (projectId: string) =>
  safeInvoke<{ phases: TaskPhase[]; mains: TaskMain[]; subs: TaskSub[]; relations: TaskRelation[] }>('get_gantt_data', { projectId });

// ═════════════════════════════════════════════════════
// KANBAN
// ═════════════════════════════════════════════════════

export const getKanbanCards = (projectId: string) => safeInvoke<KanbanCard[]>('get_kanban_cards', { projectId });
export const createKanbanCard = (
  projectId: string,
  columnType: string,
  title: string,
  tags: string,
  sourceTaskId?: string,
) => safeInvoke<KanbanCard>('create_kanban_card', { projectId, columnType, title, tags, sourceTaskId });
export const moveKanbanCard = (id: string, newColumn: string) =>
  safeInvoke<void>('move_kanban_card', { id, newColumn });
export const deleteKanbanCard = (id: string) => safeInvoke<void>('delete_kanban_card', { id });

// ═════════════════════════════════════════════════════
// SKILLS
// ═════════════════════════════════════════════════════

export const getSkills = () => safeInvoke<Skill[]>('get_skills');
export const scanSkillsDirectory = (dirPath: string) => safeInvoke<Skill[]>('scan_skills_directory', { dirPath });
export const translateSkillExcerpts = () => safeInvoke<number>('translate_skill_excerpts');

// ── Skill Categories ──
export const getSkillCategories = () => safeInvoke<SkillCategory[]>('get_skill_categories');
export const createSkillCategory = (name: string, color: string) =>
  safeInvoke<SkillCategory>('create_skill_category', { name, color });
export const updateSkillCategory = (id: string, name?: string, color?: string) =>
  safeInvoke<void>('update_skill_category', { id, name, color });
export const deleteSkillCategory = (id: string) =>
  safeInvoke<void>('delete_skill_category', { id });
export const moveSkillCategory = (skillId: string, newCategoryId: string, newSortOrder: number) =>
  safeInvoke<void>('move_skill_category', { skillId, newCategoryId, newSortOrder });
export const reorderSkillCategories = (ids: string[]) =>
  safeInvoke<void>('reorder_skill_categories', { ids });
export const debugSkillsState = () => safeInvoke<string>('debug_skills_state');

// ═════════════════════════════════════════════════════
// BOOKMARKS
// ═════════════════════════════════════════════════════

export const getBookmarks = () => safeInvoke<Bookmark[]>('get_bookmarks');
export const getBookmark = (id: string) => safeInvoke<Bookmark>('get_bookmark', { id });
export const getArchivedBookmarks = () => safeInvoke<Bookmark[]>('get_archived_bookmarks');
export const getFavoriteBookmarks = () => safeInvoke<Bookmark[]>('get_favorite_bookmarks');
export const createBookmark = (
  category: string,
  title: string,
  url: string,
  description?: string,
  tags?: string[],
) => safeInvoke<Bookmark>('create_bookmark', { category, title, url, description, tags });
export const updateBookmark = (
  id: string,
  category: string,
  title: string,
  url: string,
  description?: string,
  tags?: string[],
) => safeInvoke<void>('update_bookmark', { id, category, title, url, description, tags });
export const updateBookmarkNotes = (id: string, notes: string) =>
  safeInvoke<void>('update_bookmark_notes', { id, notes });
export const toggleBookmarkFavorite = (id: string) =>
  safeInvoke<void>('toggle_bookmark_favorite', { id });
export const toggleBookmarkArchived = (id: string) =>
  safeInvoke<void>('toggle_bookmark_archived', { id });
export const deleteBookmark = (id: string) => safeInvoke<void>('delete_bookmark', { id });
export const searchBookmarks = (query: string) =>
  safeInvoke<Bookmark[]>('search_bookmarks', { query });
export const aiTagBookmark = (id: string) => safeInvoke<string[]>('ai_tag_bookmark', { id });
export const aiSummarizeBookmark = (id: string) =>
  safeInvoke<string>('ai_summarize_bookmark', { id });
export const openExternalUrl = (url: string) => safeInvoke<void>('open_external_url', { url });

// ═════════════════════════════════════════════════════
// REVIEWS
// ═════════════════════════════════════════════════════

export const generateDailyReview = (reviewRoot: string) =>
  safeInvoke<string>('generate_daily_review', { reviewRoot });

// ═════════════════════════════════════════════════════
// SETTINGS
// ═════════════════════════════════════════════════════

export const getSetting = (key: string) => safeInvoke<string>('get_setting', { key });
export const setSetting = (key: string, value: string) => safeInvoke<void>('set_setting', { key, value });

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

export const gitStatus = (repoPath: string) => safeInvoke<GitStatus>('git_status', { repoPath });
export const gitCommitPush = (repoPath: string, message: string) =>
  safeInvoke<string>('git_commit_push', { repoPath, message });

// ═════════════════════════════════════════════════════
// AI PROVIDER CONFIG
// ═════════════════════════════════════════════════════

/** Provider 预设项（后端静态数据，含供应商元信息 + 推荐模型列表）。 */
export interface ProviderPreset {
  id: string;
  name: string;
  protocol: string;
  base_url: string;
  api_key_url: string;
  models: string[];
}

export interface ProviderConfig {
  provider: string;
  api_key: string;
  model: string;
  base_url: string;
}

export const listAiProviders = () => safeInvoke<ProviderPreset[]>('list_ai_providers');
export const getProviderConfig = () => safeInvoke<ProviderConfig>('get_provider_config');
export const setProviderConfig = (config: ProviderConfig) =>
  safeInvoke<void>('set_provider_config', { config });
export const testProviderConnection = (config: ProviderConfig) =>
  safeInvoke<string>('test_provider_connection', { config });

// ═════════════════════════════════════════════════════
// CHAT / AI AGENT
// ═════════════════════════════════════════════════════

export const chatExecute = (message: string) => safeInvoke<void>('chat_execute', { message });

// ═══════════════════════════════════════
// CONCIERGE & KNOWLEDGE (P1 AI 原生最小闭环)
// ═══════════════════════════════════════

/** 自然语言生成结构化计划（不写库）。 */
export const conciergePlan = (nl: string) =>
  safeInvoke<ConciergePlan>('concierge_plan', { nl });
/** 把计划落库为项目（可选部分采纳）。 */
export const createProjectFromPlan = (plan: ConciergePlan, selected?: PlanSelection) =>
  safeInvoke<Project>('create_project_from_plan', { plan, selected });
/** 全量重建 FTS5 知识库索引，返回写入行数。 */
export const rebuildKbIndex = () => safeInvoke<number>('rebuild_kb_index');
/** FTS5 全文检索，返回命中列表。 */
export const searchKb = (query: string, limit?: number) =>
  safeInvoke<KbHit[]>('search_kb', { query, limit });

// ═════════════════════════════════════════════════════
// MEMORY LIBRARY — LEARNINGS / DECISIONS / STRATEGY DOCS
// ═════════════════════════════════════════════════════

// ── Learnings ──

export const listLearnings = () => safeInvoke<Learning[]>('list_learnings');
export const getLearning = (id: string) => safeInvoke<Learning>('get_learning', { id });
export const createLearning = (title: string, content: string, sourceFile?: string, tags?: string) =>
  safeInvoke<Learning>('create_learning', { title, content, sourceFile, tags });
export const updateLearning = (
  id: string,
  title?: string,
  content?: string,
  sourceFile?: string,
  tags?: string,
) => safeInvoke<void>('update_learning', { id, title, content, sourceFile, tags });
export const deleteLearning = (id: string) => safeInvoke<void>('delete_learning', { id });

// ── Decisions ──

export const listDecisions = () => safeInvoke<Decision[]>('list_decisions');
export const getDecision = (id: string) => safeInvoke<Decision>('get_decision', { id });
export const createDecision = (title: string, rationale: string, alternatives?: string, sourceFile?: string) =>
  safeInvoke<Decision>('create_decision', { title, rationale, alternatives, sourceFile });
export const updateDecision = (
  id: string,
  title?: string,
  rationale?: string,
  alternatives?: string,
  sourceFile?: string,
  status?: string,
) => safeInvoke<void>('update_decision', { id, title, rationale, alternatives, sourceFile, status });
export const deleteDecision = (id: string) => safeInvoke<void>('delete_decision', { id });

// ── Strategy Docs ──

export const listStrategyDocs = () => safeInvoke<StrategyDoc[]>('list_strategy_docs');
export const getStrategyDoc = (id: string) => safeInvoke<StrategyDoc>('get_strategy_doc', { id });
export const createStrategyDoc = (title: string, content: string, category?: string, sourceFile?: string) =>
  safeInvoke<StrategyDoc>('create_strategy_doc', { title, content, category, sourceFile });
export const updateStrategyDoc = (
  id: string,
  title?: string,
  content?: string,
  category?: string,
  sourceFile?: string,
) => safeInvoke<void>('update_strategy_doc', { id, title, content, category, sourceFile });
export const deleteStrategyDoc = (id: string) => safeInvoke<void>('delete_strategy_doc', { id });

// ═════════════════════════════════════════════════════
// LLM WIKI (知识编译引擎)
// ═════════════════════════════════════════════════════

/** 获取 Wiki 索引：目录树 + index.md + hot.md + 页面统计。 */
export const wikiGetIndex = () => safeInvoke<WikiIndex>('wiki_get_index');

/** 执行 Ingest：将原始资料编译为结构化 Wiki 页面。 */
export const wikiIngest = (sourcePath: string) =>
  safeInvoke<IngestResult>('wiki_ingest', { sourcePath });

/**
 * 带流式输出的 Ingest：执行编译并通过事件逐行推送 AI 输出。
 *
 * @param sourcePath 原始资料路径
 * @param onLine 每行输出的回调
 * @returns 最终编译结果
 */
export const wikiIngestWithStream = async (
  sourcePath: string,
  onLine: (line: string) => void,
): Promise<IngestResult> => {
  // 懒加载 event 模块，避免非 Tauri 环境报错
  const { listen } = await import('@tauri-apps/api/event');

  const unlisten = await listen<string>('wiki-ingest-stream', (event) => {
    onLine(event.payload);
  });

  try {
    const result = await safeInvoke<IngestResult>('wiki_ingest', { sourcePath });
    return result;
  } finally {
    unlisten();
  }
};

/** 运行 Wiki 健康检查：死链 / 孤儿页面 / 缺失标签 / 空页面 */
export const wikiLint = () => safeInvoke<LintResult>('wiki_lint');

// ═════════════════════════════════════════════════════
// FILESYSTEM
// ═════════════════════════════════════════════════════

export const readDirectoryTree = (path: string, depth?: number) =>
  safeInvoke<FsEntry[]>('read_directory_tree', { path, depth });
export const readTextFile = (path: string) => safeInvoke<string>('read_text_file', { path });
export const writeTextFile = (path: string, content: string) =>
  safeInvoke<void>('write_text_file', { path, content });
export const createDirectory = (path: string) => safeInvoke<void>('create_directory', { path });
export const deleteFileOrDir = (path: string) => safeInvoke<void>('delete_file', { path });
export const renameFile = (oldPath: string, newPath: string) =>
  safeInvoke<void>('rename_file', { oldPath, newPath });

// ═════════════════════════════════════════════════════
// DASHBOARD — SECTIONS
// ═════════════════════════════════════════════════════

export const getDashboardSections = () => safeInvoke<DashboardSection[]>('get_dashboard_sections');
export const createDashboardSection = (title: string, sectionType: DashboardSectionType) =>
  safeInvoke<DashboardSection>('create_dashboard_section', { title, sectionType });
export const updateDashboardSection = (
  id: string,
  payload: { title?: string; sectionType?: DashboardSectionType; collapsed?: boolean },
) =>
  safeInvoke<void>('update_dashboard_section', {
    id,
    title: payload.title,
    sectionType: payload.sectionType,
    collapsed: payload.collapsed,
  });
export const deleteDashboardSection = (id: string) =>
  safeInvoke<void>('delete_dashboard_section', { id });
export const reorderDashboardSections = (ids: string[]) =>
  safeInvoke<void>('reorder_dashboard_sections', { ids });

// ═════════════════════════════════════════════════════
// DASHBOARD — CARDS
// ═════════════════════════════════════════════════════

export const getDashboardCards = (sectionId: string) =>
  safeInvoke<DashboardCard[]>('get_dashboard_cards', { sectionId });
export const createDashboardCard = (
  sectionId: string,
  cardType: DashboardCardType,
  content: string,
  sourceTaskId?: string,
  gcol?: number,
  grow?: number,
) =>
  safeInvoke<DashboardCard>('create_dashboard_card', {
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
  safeInvoke<void>('update_dashboard_card', {
    id,
    cardType: payload.cardType,
    content: payload.content,
    sourceTaskId: payload.sourceTaskId,
    gcol: payload.gcol,
    grow: payload.grow,
  });
export const deleteDashboardCard = (id: string) =>
  safeInvoke<void>('delete_dashboard_card', { id });
export const reorderDashboardCards = (ids: string[]) =>
  safeInvoke<void>('reorder_dashboard_cards', { ids });

// ═════════════════════════════════════════════════════
// DASHBOARD — POMODORO
// ═════════════════════════════════════════════════════

export const completePomodoro = (
  activity: string,
  taskSubId: string | null,
  startedAt: string,
  durationSec: number,
) =>
  safeInvoke<PomodoroSession>('complete_pomodoro', {
    activity,
    taskSubId,
    startedAt,
    durationSec,
  });
export const getPomodoroToday = () => safeInvoke<PomodoroSession[]>('get_pomodoro_today');
export const getPomodoroStats = () => safeInvoke<[number, number]>('get_pomodoro_stats');

/** List subtasks that can be linked to a pomodoro session (optionally scoped to a project). */
export const getSelectableTaskSubs = (projectId?: string) =>
  safeInvoke<SelectableSub[]>('get_selectable_task_subs', { projectId: projectId ?? null });

/** Aggregate focus seconds per subtask for the given ids. */
export const getFocusSeconds = (subIds: string[]) =>
  safeInvoke<FocusSeconds[]>('get_focus_seconds', { subIds });

export const getTaskActivity = (taskId: string) =>
  safeInvoke<TaskActivity[]>('get_task_activity', { taskId });

/** Daily completed-task count trend for a project (P1-5). */
export const getCompletionTrend = (projectId: string, days?: number) =>
  safeInvoke<CompletionTrendPoint[]>('get_completion_trend', { projectId, days });

// ═════════════════════════════════════════════════════
// DASHBOARD — COUNTDOWN
// ═════════════════════════════════════════════════════

export const getCountdowns = () => safeInvoke<Countdown[]>('get_countdowns');
export const createCountdown = (
  title: string,
  targetDate: string,
  sourceProjectId?: string,
) =>
  safeInvoke<Countdown>('create_countdown', { title, targetDate, sourceProjectId });
export const updateCountdown = (
  id: string,
  payload: { title?: string; targetDate?: string; sourceProjectId?: string },
) =>
  safeInvoke<void>('update_countdown', {
    id,
    title: payload.title,
    targetDate: payload.targetDate,
    sourceProjectId: payload.sourceProjectId,
  });
export const deleteCountdown = (id: string) => safeInvoke<void>('delete_countdown', { id });

// ═════════════════════════════════════════════════════
// DASHBOARD — HEATMAP
// ═════════════════════════════════════════════════════

export const getHeatmapRecords = () => safeInvoke<HeatmapRecord[]>('get_heatmap_records');
export const upsertHeatmapRecord = (date: string, value: number, label?: string) =>
  safeInvoke<void>('upsert_heatmap_record', { date, value, label });

// ═════════════════════════════════════════════════════
// DASHBOARD — AGGREGATION HELPERS
// ═════════════════════════════════════════════════════

export const getDashboardWeekTasks = () => safeInvoke<WeekTaskItem[]>('get_dashboard_week_tasks');

// ═══════════════════════════════════════════════════════
// PROJECTS — DUE TASKS (P2-1 notification source)
// ═══════════════════════════════════════════════════════

export const getDueTasks = () => safeInvoke<DueTask[]>('get_due_tasks');

/** 今日到期或逾期的子任务（含 project_title），用于时间视图（U6 N+1 修复）。 */
export const getDueSubs = (view: 'today' | 'overdue') =>
  safeInvoke<DueSub[]>('get_due_subs', { view });

// ═══════════════════════════════════════
// AGENT / SENTINEL (P0 AI 原生地基)
// ═══════════════════════════════════════

export const getHealthScores = () => safeInvoke<HealthScore[]>('get_health_scores');
export const getRiskFindings = () => safeInvoke<RiskFinding[]>('get_risk_findings');
export const dismissFinding = (id: string) => safeInvoke<void>('dismiss_finding', { id });
export const rescanSentinel = () => safeInvoke<void>('rescan_sentinel');
export const getAgentPermissions = () => safeInvoke<AgentPermission[]>('get_agent_permissions');
export const setAgentPermission = (tool: string, level: string) =>
  safeInvoke<void>('set_agent_permission', { tool, level });
// 哨兵总开关（用户手动控制）
export const getSentinelEnabled = () => safeInvoke<boolean>('get_sentinel_enabled');
export const setSentinelEnabled = (enabled: boolean) =>
  safeInvoke<void>('set_sentinel_enabled', { enabled });
