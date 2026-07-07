// ── Module & View Types ────────────────────────────────

export type ModuleId = 'dashboard' | 'projects' | 'skills' | 'writing' | 'online-docs' | 'review' | 'settings' | 'concierge';

// ── Project Types ──────────────────────────────────────

export interface Project {
  id: string;
  title: string;
  description: string;
  owner: string;
  due_date: string;
  progress: number;
  tags?: string;
}

export interface TaskPhase {
  id: string;
  project_id: string;
  title: string;
  target_date: string;
  phase_type: 'phase' | 'milestone' | 'iteration';
  sort_order: number;
}

export interface TaskMain {
  id: string;
  phase_id: string;
  title: string;
  status: 'pending' | 'in_progress' | 'completed';
  priority: Priority;
  sort_order: number;
}

export interface TaskSub {
  id: string;
  main_id: string;
  title: string;
  assignee: string;
  start_date: string;
  due_date: string;
  completed: boolean;
  status: TaskStatus;
  priority: Priority;
  tags: string;
  sort_order: number;
}

/** Sub-task priority (decoupled from status). */
export type Priority = 'low' | 'normal' | 'high' | 'urgent';

/** Sub-task status machine (v1.2): replaces the boolean `completed` as source of truth. */
export type TaskStatus = 'todo' | 'in_progress' | 'done' | 'blocked' | 'cancelled';

/** Task dependency relation (v1.2). */
export interface TaskRelation {
  id: string;
  from_id: string;
  to_id: string;
  relation_type: 'blocks' | 'blocked_by' | 'relates_to';
}

// ── Kanban Types ───────────────────────────────────────

export type KanbanColumn = 'todo' | 'in_progress' | 'done';

export interface KanbanCard {
  id: string;
  project_id: string;
  column_type: string;
  title: string;
  tags: string;
  source_task_id: string;
  priority: Priority;
  sort_order: number;
}

// ── Skill Types ────────────────────────────────────────

export interface Skill {
  id: string;
  title: string;
  excerpt: string;
  tags: string;
  file_path: string;
  category: string;
  sort_order: number;
}

export interface SkillCategory {
  id: string;
  name: string;
  color: string;
  sort_order: number;
}

// ── Bookmark Types ─────────────────────────────────────

export interface Bookmark {
  id: string;
  category: string;
  title: string;
  url: string;
  sort_order: number;
}

// ── Review Types ───────────────────────────────────────

export interface Review {
  date: string;
  file_path: string;
  template_used: string;
}

// ── Filesystem Types ───────────────────────────────────

export interface FsEntry {
  name: string;
  path: string;
  is_dir: boolean;
  children: FsEntry[];
}

// ── Settings Types ─────────────────────────────────────

export interface AppSettings {
  workspace_root: string;
  skills_root: string;
  review_root: string;
}

// ── Dashboard Types (Apex Dashboard integration) ───────

export type DashboardSectionType = 'memo' | 'todo' | 'projects' | 'notes';
export type DashboardCardType = 'memo' | 'todo' | 'projects' | 'notes';

/** Dashboard section — a collapsible group of cards. */
export interface DashboardSection {
  id: string;
  title: string;
  section_type: DashboardSectionType;
  sort_order: number;
  collapsed: boolean;
}

/** Dashboard card — content JSON is parsed on the frontend. */
export interface DashboardCard {
  id: string;
  section_id: string;
  card_type: DashboardCardType;
  content: string; // JSON string; shape depends on card_type
  source_task_id: string;
  gcol: number;
  grow: number;
  sort_order: number;
}

/** Todo card content shape (stored as JSON in DashboardCard.content). */
export interface TodoCardContent {
  /** Optional user-defined section title. Falls back to "TODO" when missing. */
  title?: string;
  items?: TodoItem[];
}

export interface TodoItem {
  id: string;
  text: string;
  done: boolean;
}

/** Projects card content shape — only filter config; data comes from `projects` table. */
export interface ProjectsCardContent {
  project_filter?: {
    limit?: number;
    tag?: string;
  };
}

/** Pomodoro session record. */
export interface PomodoroSession {
  id: string;
  activity: string;
  task_sub_id: string;
  started_at: string;
  duration_sec: number;
}

/** A subtask that can be linked to a pomodoro session, with its path labels. */
export interface SelectableSub {
  id: string;
  title: string;
  project_id: string;
  project_title: string;
  phase_title: string;
  main_title: string;
}

/** Aggregated focus seconds for a single subtask. */
export interface FocusSeconds {
  sub_id: string;
  seconds: number;
}

/** A single field-change entry in a subtask's change timeline (P1-4). */
export interface TaskActivity {
  id: string;
  task_id: string;
  field: string;
  old_value: string;
  new_value: string;
  changed_at: string;
}

/** A single day's completed-task count for the completion-trend chart (P1-5). */
export interface CompletionTrendPoint {
  date: string; // YYYY-MM-DD
  count: number;
}

/** A single task that is due today or overdue, surfaced for desktop notifications (P2-1). */
export interface DueTask {
  id: string;
  title: string;
  due_date: string; // YYYY-MM-DD
  status: string;
  priority: string;
  project_name: string;
}

// ── Agent / Sentinel (P0 AI 原生地基) ──

/** 双轨健康度：本地规则气压表等级。 */
export type HealthLevel = 'healthy' | 'watch' | 'warning' | 'critical';
export interface HealthScore {
  project_id: string;
  score: number;
  level: HealthLevel;
}

/** 风险类型（5+1 类）。 */
export type RiskType = 'overdue' | 'near_due' | 'conflict' | 'stagnant' | 'overload' | 'priority';
export type RiskSeverity = 'high' | 'medium' | 'low';
export interface RiskFinding {
  id: string;
  project_id: string;
  project_title: string;
  risk_type: RiskType;
  severity: RiskSeverity;
  title: string;
  detail: string;
  task_id: string;
  created_at: string;
}

/** Agent 权限矩阵等级（P0-3 底座，供 P1 代执行）。 */
export type AgentPermissionLevel = 'read_only' | 'suggest' | 'exec_confirm' | 'exec_trusted' | 'forbidden';
export interface AgentPermission {
  tool_name: string;
  level: AgentPermissionLevel;
}

/** Countdown record. */
export interface Countdown {
  id: string;
  title: string;
  target_date: string;
  source_project_id: string;
  sort_order: number;
}

/** Heatmap record. */
export interface HeatmapRecord {
  date: string;
  value: number;
  label: string;
}

/** Week-calendar aggregation item — derived from task_subs. */
export interface WeekTaskItem {
  id: string;
  title: string;
  due_date: string;
  completed: boolean;
  main_id: string;
}

/** Cross-module focus target for dashboard navigation. */
export interface DashboardFocusTarget {
  module: ModuleId;
  id?: string;
}

// ── Concierge Plan (P1-1 对话式规划) ──

export interface ConciergePlan {
  title: string;
  description: string;
  phases: ConciergePhase[];
}

export interface ConciergePhase {
  title: string;
  tasks: ConciergeTask[];
}

export interface ConciergeTask {
  title: string;
  subs: ConciergeSub[];
}

export interface ConciergeSub {
  title: string;
  assignee?: string;
  due?: string;
}

/** 部分采纳（P1）：勾选的 phase/task 下标集合；空 = 全选。 */
export interface PlanSelection {
  phases: number[];
  tasks: [number, number][];
}

// ── Knowledge Base Search (P1-4 FTS5) ──

export type KbSourceType = 'project' | 'task' | 'note' | 'skill';

export interface KbHit {
  source_type: KbSourceType;
  source_id: string;
  title: string;
  snippet: string;
  project_id: string | null;
}
