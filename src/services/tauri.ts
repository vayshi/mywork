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
  Sop,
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
  SentinelReport,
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
  ProjectRecentSub,
  McpServerConfig,
  McpServerStatus,
  McpToolSpec,
  FeishuConfig,
  DreamConfig,
  DreamStatus,
  KnowledgeNote,
  KnowledgeNoteContent,
  KnowledgeSearchResult,
  KnowledgeRebuildReport,
  KnowledgeNoteListItem,
  CostSummary,
  ToolCallStat,
  ModelPricing,
  CostPeriod,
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
export const reorderSkillsInCategory = (categoryId: string, skillIds: string[]) =>
  safeInvoke<void>('reorder_skills_in_category', { categoryId, skillIds });
export const debugSkillsState = () => safeInvoke<string>('debug_skills_state');

// ── SOPs ──
export const getSops = () => safeInvoke<Sop[]>('get_sops');
export const getSop = (id: string) => safeInvoke<Sop>('get_sop', { id });
export const createSop = (payload: {
  skillId?: string;
  title: string;
  content: string;
  source: 'manual' | 'ai_decomposed';
}) =>
  safeInvoke<Sop>('create_sop', {
    skill_id: payload.skillId ?? null,
    title: payload.title,
    content: payload.content,
    source: payload.source,
  });
export const updateSop = (id: string, payload: { title?: string; content?: string }) =>
  safeInvoke<void>('update_sop', { id, title: payload.title, content: payload.content });
export const deleteSop = (id: string) => safeInvoke<void>('delete_sop', { id });
export const generateSopFromSkill = (skillId: string) =>
  safeInvoke<Sop>('generate_sop_from_skill', { skillId });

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

/** 加载最近 N 条对话历史（默认 100，按时间升序返回）。 */
export const listChatMessages = (limit?: number) =>
  safeInvoke<ChatMessageRecord[]>('list_chat_messages', limit ? { limit } : {});

/** 清空所有对话历史。 */
export const clearChatMessages = () => safeInvoke<void>('clear_chat_messages');

/** 后端返回的对话历史记录结构。 */
export interface ChatMessageRecord {
  id: string;
  role: string;
  content: string;
  tool_calls: string;
  tool_call_id: string;
  tool_name: string;
  seq: number;
  created_at: string;
}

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
  sourceProjectId?: string,
  gcol?: number,
  grow?: number,
) =>
  safeInvoke<DashboardCard>('create_dashboard_card', {
    sectionId,
    cardType,
    content,
    sourceTaskId,
    sourceProjectId,
    gcol,
    grow,
  });
export const updateDashboardCard = (
  id: string,
  payload: {
    cardType?: DashboardCardType;
    content?: string;
    sourceTaskId?: string;
    sourceProjectId?: string;
    gcol?: number;
    grow?: number;
  },
) =>
  safeInvoke<void>('update_dashboard_card', {
    id,
    cardType: payload.cardType,
    content: payload.content,
    sourceTaskId: payload.sourceTaskId,
    sourceProjectId: payload.sourceProjectId,
    gcol: payload.gcol,
    grow: payload.grow,
  });
export const getProjectRecentSubs = (projectId: string, days?: number) =>
  safeInvoke<ProjectRecentSub[]>('get_project_recent_subs', { projectId, days });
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
export const getSentinelReport = () => safeInvoke<SentinelReport>('get_sentinel_report');
export const dismissFinding = (id: string) => safeInvoke<void>('dismiss_finding', { id });
export const rescanSentinel = () => safeInvoke<void>('rescan_sentinel');
export const getAgentPermissions = () => safeInvoke<AgentPermission[]>('get_agent_permissions');
export const setAgentPermission = (tool: string, level: string) =>
  safeInvoke<void>('set_agent_permission', { tool, level });
// 哨兵总开关（用户手动控制）
export const getSentinelEnabled = () => safeInvoke<boolean>('get_sentinel_enabled');
export const setSentinelEnabled = (enabled: boolean) =>
  safeInvoke<void>('set_sentinel_enabled', { enabled });
export const applySentinelSuggestion = (
  target_task_id: string,
  action_type: string,
  payload: string,
) => safeInvoke<void>('apply_sentinel_suggestion', { target_task_id, action_type, payload });

// ═════════════════════════════════════════════════════
// MCP SERVER (U1 MCP 集成)
// ═════════════════════════════════════════════════════

/** 列出所有已注册的 MCP Server 及其运行状态。 */
export const mcpListServers = () =>
  safeInvoke<McpServerStatus[]>('mcp_list_servers');

/** 启动指定 MCP Server。 */
export const mcpStartServer = (name: string) =>
  safeInvoke<void>('mcp_start_server', { name });

/** 停止指定 MCP Server。 */
export const mcpStopServer = (name: string) =>
  safeInvoke<void>('mcp_stop_server', { name });

/** 列出所有已连接 MCP Server 的工具（聚合后带 server 前缀）。 */
export const mcpGetTools = () =>
  safeInvoke<McpToolSpec[]>('mcp_get_tools');

/**
 * 调用指定 MCP Server 的工具。
 *
 * @param server Server 名称
 * @param tool 工具名称
 * @param args 工具参数对象（内部序列化为 JSON 字符串传给后端）
 */
export const mcpCallTool = (server: string, tool: string, args: unknown) =>
  safeInvoke<string>('mcp_call_tool', {
    serverName: server,
    toolName: tool,
    args: args === undefined ? '' : JSON.stringify(args),
  });

/** 读取 settings 中的 mcp_servers_config（返回配置数组）。 */
export const mcpGetConfig = () =>
  safeInvoke<McpServerConfig[]>('mcp_get_config');

/** 全量保存 MCP Server 配置列表到 settings 表。 */
export const mcpSetConfig = (configs: McpServerConfig[]) =>
  safeInvoke<void>('mcp_set_config', { configs });

/** 移除指定 MCP Server（停止连接 + 从注册表移除 + 持久化）。 */
export const mcpRemoveServer = (name: string) =>
  safeInvoke<void>('mcp_remove_server', { name });

// ═════════════════════════════════════════════════════
// 飞书集成 (U3/U4)
// ═════════════════════════════════════════════════════

/** 读取飞书应用配置（供设置页表单回填，配置缺失时返回全 null 默认值）。 */
export const getFeishuConfig = () =>
  safeInvoke<FeishuConfig>('get_feishu_config');

/** 保存飞书应用配置到 settings 表。 */
export const setFeishuConfig = (config: FeishuConfig) =>
  safeInvoke<void>('set_feishu_config', { config });

/**
 * 测试飞书连接（验证 app_id/app_secret 有效性）。
 *
 * 返回脱敏后的状态字符串（成功包含租户名，失败为错误信息）。
 */
export const testFeishuConnection = (config: FeishuConfig) =>
  safeInvoke<string>('test_feishu_connection', { config });

// ═════════════════════════════════════════════════════
// DREAM 记忆整合 (U5)
// ═════════════════════════════════════════════════════

/**
 * 手动触发一次 Dream 整合周期。
 *
 * 不需要前端传参（AppHandle 由 Tauri 自动注入）。
 */
export const triggerDream = () =>
  safeInvoke<DreamStatus>('trigger_dream');

/** 读取 Dream 运行状态快照（含上次运行时间与处理消息数）。 */
export const getDreamStatus = () =>
  safeInvoke<DreamStatus>('get_dream_status');

/** 读取 Dream 配置（enabled + interval_hours）。 */
export const getDreamConfig = () =>
  safeInvoke<DreamConfig>('get_dream_config');

// ═════════════════════════════════════════════════════
// KNOWLEDGE NOTES — flowix-core（T1，Markdown 真值）
// ═════════════════════════════════════════════════════
//
// 严格对齐 src-tauri/src/knowledge_core/mod.rs 注册的 6 个 Tauri 命令名（snake_case）。
// 命令名切勿自创，必须与 lib.rs 实际注册名一致。

/** 新建一篇知识笔记（Markdown）；body 可含 frontmatter（会被保留并注入 `key`）。
 *  notebook 缺省时落到默认知识笔记本 `kb_default`。返回新建笔记元信息（含 id）。 */
export const createKnowledgeNote = (body: string, notebook?: string) =>
  safeInvoke<KnowledgeNote>('create_knowledge_note', { body, notebook });

/** 读取一篇知识笔记，返回含 frontmatter `key` 的完整 Markdown。 */
export const readKnowledgeNote = (id: string) =>
  safeInvoke<KnowledgeNoteContent>('read_knowledge_note', { id });

/** 覆盖更新一篇知识笔记正文（保留 frontmatter `key`）。 */
export const updateKnowledgeNote = (id: string, body: string) =>
  safeInvoke<KnowledgeNote>('update_knowledge_note', { id, body });

/** 删除一篇知识笔记（.md 物理文件 + index 同步移除）。返回是否真正删除了文件。 */
export const deleteKnowledgeNote = (id: string) =>
  safeInvoke<boolean>('delete_knowledge_note', { id });

/** 以磁盘 .md 为准重建知识库索引（双向对账）。返回新增/移除条数报告。 */
export const rebuildKnowledgeIndex = () =>
  safeInvoke<KnowledgeRebuildReport>('rebuild_knowledge_index');

/** 全文搜索知识笔记。query 为空时后端返回空（设计如此），列表展示需走 listKnowledgeNotes。 */
export const searchKnowledge = (query: string, limit?: number) =>
  safeInvoke<KnowledgeSearchResult>('search_knowledge', { query, limit });

// ── 列表辅助：后端无「列笔记」命令，这里用文件系统接口扫描 vault 目录 ──
// 约定（与 lib.rs 对齐）：知识库 vault 位于 `<app_data_dir>/knowledge/vault/`。
// 逐文件读取 frontmatter 取 `key`（= 笔记主键，read/update/delete 所需）。

import { splitFrontmatter, parseTagsField, previewOf } from '@/utils/knowledgeMarkdown';

/**
 * 列出知识库全部笔记（来自 vault 目录扫描）。
 *
 * 后端 T1 只提供 CRUD / 搜索 / 重建索引命令，没有「列出笔记」命令；
 * 这里用现有 fs 命令（`read_directory_tree` + `read_text_file`）扫描 vault，
 * 从每篇 .md 的 frontmatter 取内部 `key` 作为 id。
 *
 * 注意：依赖 vault 路径约定；非 Tauri 环境（如测试）调用方应自行 mock。
 * 任何一步失败都静默跳过该文件，保证列表不整体崩溃。
 */
export async function listKnowledgeNotes(): Promise<KnowledgeNoteListItem[]> {
  const { appDataDir, join } = await import('@tauri-apps/api/path');
  const base = await appDataDir();
  const vault = await join(base, 'knowledge', 'vault');
  const entries = await readDirectoryTree(vault, 1);
  const notes: KnowledgeNoteListItem[] = [];
  for (const e of entries) {
    if (e.is_dir || !e.name.toLowerCase().endsWith('.md')) continue;
    try {
      const content = await readTextFile(e.path);
      const { fields, body } = splitFrontmatter(content);
      const key = fields['key'];
      if (!key) continue; // 缺 key 的不是标准知识笔记，跳过
      notes.push({
        id: key,
        filename: e.name,
        preview: previewOf(body),
        tags: parseTagsField(fields['tags']),
        updatedAt: 0,
      });
    } catch {
      // 单文件读取失败：跳过，不阻断整列
    }
  }
  return notes;
}

/** 保存 Dream 配置到 settings 表（enabled + interval_hours）。 */
export const setDreamConfig = (config: DreamConfig) =>
  safeInvoke<void>('set_dream_config', { config });

// ── 成本与调用（U5）──

/** 查询累计成本汇总（按 period 过滤，按模型分组）。 */
export const getCostSummary = (period: CostPeriod) =>
  safeInvoke<CostSummary>('get_cost_summary', { period });

/** 查询工具调用统计（按 period 过滤，按 tool_name 分组）。 */
export const getToolCallStats = (period: CostPeriod) =>
  safeInvoke<ToolCallStat[]>('get_tool_call_stats', { period });

/** 读取模型单价表（首次访问自动初始化默认值并持久化）。 */
export const getModelPricingConfig = () =>
  safeInvoke<Record<string, ModelPricing>>('get_model_pricing_config');

/** 保存模型单价表到 settings 表。 */
export const setModelPricingConfig = (config: Record<string, ModelPricing>) =>
  safeInvoke<void>('set_model_pricing_config', { config });
