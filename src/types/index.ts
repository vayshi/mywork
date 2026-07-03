// ── Module & View Types ────────────────────────────────

export type ModuleId = 'projects' | 'skills' | 'writing' | 'online-docs' | 'review' | 'settings';

export interface NavItem {
  id: ModuleId;
  label: string;
  icon: string;
}

// ── Project Types ──────────────────────────────────────

export interface Project {
  id: string;
  title: string;
  description: string;
  owner: string;
  due_date: string;
  progress: number;
}

export interface TaskPhase {
  id: string;
  project_id: string;
  title: string;
  sort_order: number;
}

export interface TaskMain {
  id: string;
  phase_id: string;
  title: string;
  status: 'pending' | 'in_progress' | 'completed';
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
  sort_order: number;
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
  sort_order: number;
}

// ── Skill Types ────────────────────────────────────────

export interface Skill {
  id: string;
  title: string;
  excerpt: string;
  tags: string;
  file_path: string;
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
