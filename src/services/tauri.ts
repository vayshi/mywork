import { invoke } from '@tauri-apps/api/core';
import type {
  Project,
  TaskPhase,
  TaskMain,
  TaskSub,
  KanbanCard,
  Skill,
  Bookmark,
  Review,
  FsEntry,
} from '@/types';

// ── Greet (IPC handshake) ──────────────────────────
export const greet = (name: string) => invoke<string>('greet', { name });

// ═════════════════════════════════════════════════════
// PROJECTS
// ═════════════════════════════════════════════════════

export const getProjects = () => invoke<Project[]>('get_projects');
export const createProject = (title: string, description: string, owner: string, due_date: string) =>
  invoke<Project>('create_project', { title, description, owner, dueDate: due_date });
export const updateProject = (id: string, title: string, description: string, owner: string, due_date: string, progress: number) =>
  invoke<void>('update_project', { id, title, description, owner, dueDate: due_date, progress });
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
export const createPhase = (projectId: string, title: string) =>
  invoke<TaskPhase>('create_phase', { projectId, title });
export const updatePhase = (id: string, title: string) => invoke<void>('update_phase', { id, title });
export const deletePhase = (id: string) => invoke<void>('delete_phase', { id });

// ═════════════════════════════════════════════════════
// TASK MAINS
// ═════════════════════════════════════════════════════

export const getTaskMains = (phaseId: string) => invoke<TaskMain[]>('get_task_mains', { phaseId });
export const createTaskMain = (phaseId: string, title: string) =>
  invoke<TaskMain>('create_task_main', { phaseId, title });
export const updateTaskMain = (id: string, title: string, status: string) =>
  invoke<void>('update_task_main', { id, title, status });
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
) => invoke<TaskSub>('create_task_sub', { mainId, title, assignee, startDate, dueDate });
export const toggleTaskSub = (id: string) => invoke<boolean>('toggle_task_sub', { id });
export const updateTaskSub = (id: string, title: string, assignee: string, startDate: string, dueDate: string) =>
  invoke<void>('update_task_sub', { id, title, assignee, startDate, dueDate });
export const deleteTaskSub = (id: string) => invoke<void>('delete_task_sub', { id });

// ═════════════════════════════════════════════════════
// KANBAN
// ═════════════════════════════════════════════════════

export const getKanbanCards = (projectId: string) => invoke<KanbanCard[]>('get_kanban_cards', { projectId });
export const createKanbanCard = (projectId: string, columnType: string, title: string, tags: string) =>
  invoke<KanbanCard>('create_kanban_card', { projectId, columnType, title, tags });
export const moveKanbanCard = (id: string, newColumn: string) =>
  invoke<void>('move_kanban_card', { id, newColumn });
export const deleteKanbanCard = (id: string) => invoke<void>('delete_kanban_card', { id });

// ═════════════════════════════════════════════════════
// SKILLS
// ═════════════════════════════════════════════════════

export const getSkills = () => invoke<Skill[]>('get_skills');
export const upsertSkill = (id: string, title: string, excerpt: string, tags: string, filePath: string) =>
  invoke<void>('upsert_skill', { id, title, excerpt, tags, filePath });
export const scanSkillsDirectory = (dirPath: string) => invoke<Skill[]>('scan_skills_directory', { dirPath });
export const gitCloneSkills = (url: string, targetDir: string) => invoke<string>('git_clone_skills', { url, targetDir });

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

export const getReviews = () => invoke<Review[]>('get_reviews');
export const upsertReview = (date: string, filePath: string, templateUsed: string) =>
  invoke<void>('upsert_review', { date, filePath, templateUsed });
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

export interface AppContext {
  active_module: string;
  active_file: string | null;
  active_project: string | null;
  git_branch: string | null;
  platform: string;
}

export const getContext = () => invoke<AppContext>('get_context');
export const chatExecute = (message: string) => invoke<void>('chat_execute', { message });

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
export const parseFrontmatter = (content: string) =>
  invoke<[string, string]>('parse_frontmatter', { content });
export const getAppDataDir = () => invoke<string>('get_app_data_dir');

// ═════════════════════════════════════════════════════
// BACKLINKS
// ═════════════════════════════════════════════════════

export interface Backlink {
  source_file: string;
  context: string;
}

export const findBacklinks = (pageName: string, workspaceRoot: string) =>
  invoke<Backlink[]>('find_backlinks', { pageName, workspaceRoot });
