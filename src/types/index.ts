// ── Module & View Types ────────────────────────────────

export type ModuleId = 'dashboard' | 'projects' | 'skills' | 'writing' | 'online-docs' | 'review' | 'settings' | 'memory' | 'knowledge';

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
  /** U3：DeepTutor SKILL.md `soul` 字段 — 切换该 skill 时注入 system prompt。 */
  soul?: string | null;
  /** U3：DeepTutor SKILL.md `capabilities` 字段 — capability 白名单。 */
  capabilities?: string[] | null;
  /** U3：DeepTutor SKILL.md `allowed_tools` 字段 — 工具名白名单。 */
  allowed_tools?: string[] | null;
}

export interface SkillCategory {
  id: string;
  name: string;
  color: string;
  sort_order: number;
}

/** Standard Operating Procedure — 从 Skill 拆解或手工创建的操作步骤。 */
export interface Sop {
  id: string;
  skill_id: string | null;
  title: string;
  content: string;
  source: 'manual' | 'ai_decomposed';
  sort_order: number;
  created_at: string;
  updated_at: string;
}

// ── Bookmark Types ─────────────────────────────────────

export interface Bookmark {
  id: string;
  category: string;
  title: string;
  url: string;
  sort_order: number;
  description: string;
  tags: string; // JSON 数组字符串
  notes: string;
  ai_summary: string;
  favorite: number;
  archived: number;
  created_at: string;
  updated_at: string;
}

// ── Filesystem Types ───────────────────────────────────

export interface FsEntry {
  name: string;
  path: string;
  is_dir: boolean;
  children: FsEntry[];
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
  source_project_id: string; // projects 卡片绑定的项目 ID
  gcol: number;
  grow: number;
  sort_order: number;
}

/** Todo card content shape (stored as JSON in DashboardCard.content). */
export interface TodoCardContent {
  /** Optional user-defined section title. Falls back to "TODO" when missing. */
  title?: string;
  items?: TodoItem[];
  /** ISO dates (YYYY-MM-DD) on which at least one item was completed — drives streak / weekly compound metrics. */
  completedDates?: string[];
}

export interface TodoItem {
  id: string;
  text: string;
  done: boolean;
}

/** Projects card content shape — only filter config; data comes from `projects` table. */
export interface ProjectsCardContent {
  /** 待办天数窗口（默认 3 天）。 */
  days?: number;
}

/** 项目工作区卡片单条待办子任务（get_project_recent_subs 返回项）。 */
export interface ProjectRecentSub {
  id: string;
  title: string;
  due_date: string;
  status: string;
  priority: string;
  main_id: string;
  main_title: string;
  project_id: string;
  project_title: string;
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

/** 每日复盘索引条目（来自 reviews 表）。 */
export interface Review {
  date: string; // YYYY-MM-DD
  file_path: string;
  template_used: string;
}

/** 时间视图用的子任务（含项目标题），替代前端 N+1 链式查询（U6）。 */
export interface DueSub {
  id: string;
  mainId: string;
  title: string;
  assignee?: string;
  startDate?: string;
  dueDate?: string;
  completed: boolean;
  status: string;
  priority?: string;
  tags?: string;
  sortOrder?: number;
  projectTitle: string;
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
export type RiskType = 'overdue' | 'near_due' | 'conflict' | 'stagnant' | 'overload' | 'priority' | 'dependency_cycle' | 'blocking_chain';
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

/** 单条可执行建议（哨兵研判产出，可一键采纳）。 */
export interface RiskSuggestion {
  action_type: 'reschedule' | 'reassign';
  target_task_id: string;
  label: string;
  payload: string;
}

/** 单条风险研判（AI 对 high/medium 发现的根因拆解）。 */
export interface RiskBrief {
  finding_id: string;
  root_cause: string;
  /** P0 | P1 | P2 */
  priority: string;
  suggestions: RiskSuggestion[];
}

/** 哨兵综合研判报告（一次扫描的整体输出）。 */
export interface SentinelReport {
  summary: string;
  briefs: RiskBrief[];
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

export type KbSourceType = 'project' | 'task' | 'note' | 'skill' | 'bookmark' | 'learning' | 'decision' | 'strategy';

export interface KbHit {
  source_type: KbSourceType;
  source_id: string;
  title: string;
  snippet: string;
  project_id: string | null;
}

// ── Memory Library (learnings / decisions / strategy_docs) ──

/** 学习记录条目。tags 为 JSON 数组字符串。 */
export interface Learning {
  id: string;
  title: string;
  content: string;
  source_file: string;
  tags: string;
  created_at: string;
  updated_at: string;
}

/** 决策记录条目。alternatives 为 JSON 数组字符串，status 为 active|superseded|archived。 */
export interface Decision {
  id: string;
  title: string;
  rationale: string;
  alternatives: string;
  source_file: string;
  status: string;
  created_at: string;
  updated_at: string;
}

/** 战略文档条目。 */
export interface StrategyDoc {
  id: string;
  title: string;
  content: string;
  category: string;
  source_file: string;
  created_at: string;
  updated_at: string;
}

// ── LLM Wiki (P? 知识编译引擎) ──

/** Wiki 单页信息（目录树节点）。 */
export interface WikiPageInfo {
  title: string;
  relative_path: string;
  absolute_path: string;
  is_dir: boolean;
  children: WikiPageInfo[];
}

/** Wiki 索引：目录树 + index.md + hot.md + 统计。 */
export interface WikiIndex {
  wiki_root: string;
  index_content: string;
  hot_content: string;
  tree: WikiPageInfo[];
  total_pages: number;
}

/** Ingest 操作结果。 */
export interface IngestResult {
  source_path: string;
  created_pages: string[];
  extracted_entities: string[];
  extracted_concepts: string[];
  links_added: number;
  summary: string;
}

/** Wiki 健康检查结果。 */
export interface LintResult {
  dead_links: { page: string; target: string }[];
  orphan_pages: string[];
  missing_tags: string[];
  empty_pages: string[];
}

// ── Knowledge Notes (flowix-core T1, Markdown 真值) ──

/** 笔记清单项（来自 vault 目录扫描，供左侧列表展示）。id 即 frontmatter 的 `key`。 */
export interface KnowledgeNoteListItem {
  id: string;
  filename: string;
  preview: string;
  tags: string[];
  updatedAt: number;
}

/** 单篇知识笔记的元信息（create / update 返回）。 */
export interface KnowledgeNote {
  id: string;
  filename: string;
  preview: string;
  tags: string[];
  createdAt: number;
  updatedAt: number;
}

/** 单篇知识笔记的完整内容（read 返回，body 含 frontmatter `key`）。 */
export interface KnowledgeNoteContent {
  id: string;
  filename: string;
  body: string;
}

/** 搜索命中项。 */
export interface KnowledgeSearchHit {
  id: string;
  filename: string;
  snippet: string;
  score: number;
  updatedAt: number;
}

/** 搜索结果包。 */
export interface KnowledgeSearchResult {
  query: string;
  hits: KnowledgeSearchHit[];
  total: number;
}

/** 重建索引报告。 */
export interface KnowledgeRebuildReport {
  added: number;
  removed: number;
}

// ── MCP Server (U1 MCP 集成) ──

/** MCP Server 配置（持久化到 settings.mcp_servers_config）。 */
export interface McpServerConfig {
  /** Server 名称（唯一标识）。 */
  name: string;
  /** stdio 模式下要执行的可执行文件名（如 "npx"）；sse 模式下留空。 */
  command: string;
  /** stdio 模式下传递给 command 的参数列表。 */
  args: string[];
  /** stdio 模式下注入子进程的环境变量。 */
  env: Record<string, string>;
  /** 传输类型："stdio" | "sse"。 */
  transport_type: 'stdio' | 'sse';
  /** sse 模式下的 Server 端点 URL；stdio 模式下留空。 */
  url: string;
}

/** MCP Server 运行状态快照（前端展示用）。 */
export interface McpServerStatus {
  /** Server 配置。 */
  config: McpServerConfig;
  /** 是否正在运行。 */
  running: boolean;
}

/** MCP 工具规格（聚合所有已连接 server 的工具列表）。 */
export interface McpToolSpec {
  /** 工具名称（带 server 前缀）。 */
  name: string;
  /** 工具描述。 */
  description: string;
  /** 参数 JSON Schema。 */
  parameters: unknown;
}

// ── 飞书集成 (U3/U4) ──

/** 飞书应用配置（持久化到 settings.feishu_app_config）。 */
export interface FeishuConfig {
  /** 应用 app_id。 */
  app_id: string | null;
  /** 应用 app_secret（敏感字段，前端需脱敏展示）。 */
  app_secret: string | null;
  /** 事件订阅加密密钥（可选）。 */
  encrypt_key: string | null;
  /** 事件订阅验证 token（可选）。 */
  verification_token: string | null;
}

// ── Dream 记忆整合 (U5) ──

/** Dream 配置（持久化到 settings.dream_enabled / dream_interval_hours）。 */
export interface DreamConfig {
  /** 是否启用后台定时整合。 */
  enabled: boolean;
  /** 触发间隔（小时）。 */
  interval_hours: number;
}

/** Dream 运行状态快照（前端展示用）。 */
export interface DreamStatus {
  /** 是否启用。 */
  enabled: boolean;
  /** 触发间隔（小时）。 */
  interval_hours: number;
  /** 上次 Dream 整合处理到的 chat_messages.seq。 */
  last_seq: number;
  /** 上次 Dream 运行的 ISO 时间（null 表示从未运行）。 */
  last_run_at: string | null;
  /** 上次 Dream 处理的消息数（null 表示从未运行）。 */
  last_run_message_count: number | null;
}

// ── 成本与调用（U5）──

/** 模型单价（每 1M token 的 USD 价格）。 */
export interface ModelPricing {
  /** 输入 token 单价（USD / 1M tokens）。 */
  in_per_m: number;
  /** 输出 token 单价（USD / 1M tokens）。 */
  out_per_m: number;
}

/** 单个模型的成本聚合行（"成本与调用"面板表格用）。 */
export interface ModelBreakdown {
  /** 模型名（来自 RllmProviderConfig.model）。 */
  model: string;
  /** 输入 token 累计。 */
  tokens_in: number;
  /** 输出 token 累计。 */
  tokens_out: number;
  /** 该模型的 LLM 调用次数（DISTINCT llm_call_id）。 */
  call_count: number;
  /** 估算 USD 成本。 */
  cost_usd: number;
}

/** 成本汇总（面板顶部大数字 + by_model 表格数据源）。 */
export interface CostSummary {
  /** 总输入 token。 */
  tokens_in: number;
  /** 总输出 token。 */
  tokens_out: number;
  /** 估算总 USD 成本。 */
  estimated_cost_usd: number;
  /** LLM 调用总次数（DISTINCT llm_call_id）。 */
  call_count: number;
  /** 按模型分组的明细。 */
  by_model: ModelBreakdown[];
}

/** 单个工具的调用统计行。 */
export interface ToolCallStat {
  /** 工具名（如 search_kb / list_projects / (text_response)）。 */
  tool_name: string;
  /** capability 占位（当前实现返回空字符串，前端展示为 "-"）。 */
  capability: string;
  /** 成功调用次数。 */
  success_count: number;
  /** 失败调用次数。 */
  failure_count: number;
  /** 平均执行耗时（毫秒）。 */
  avg_duration_ms: number;
}

/** 成本与调用面板的 period 取值（今日/本周/本月/全部）。 */
export type CostPeriod = 'today' | 'week' | 'month' | 'all';
