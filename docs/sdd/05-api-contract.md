# 05 — API 契约（Tauri IPC）

> Personal OS v1.1.0 | 更新日期: 2026-08-02
>
> 本版对齐：**163 个命令**（`lib.rs` generate_handler 全量核对），按 15 个命令模块分组。
> 所有命令均在前端 `services/tauri.ts` 有类型安全封装。

## 1. 总览

- **传输**：Tauri v2 `invoke` / `listen`
- **命令数**：163（`lib.rs` `generate_handler!` 中注册）
- **错误约定**：所有命令返回 `Result<T, String>`，错误信息经 `redact_url_secrets` 脱敏
- **新增命令必须**：
  1. 在对应 `commands/*.rs` 模块实现
  2. 在 `lib.rs` `invoke_handler` 注册（否则前端调用报"command not found"）
  3. 在 `services/tauri.ts` 添加类型安全封装

### 命令命名前缀统计

| 前缀 | 数量 | 典型命令 |
|------|-----|----------|
| get_ | 47 | get_projects, get_dashboard_cards, get_cost_summary |
| create_ | 18 | create_project, create_sop, create_kanban_card |
| delete_ | 17 | delete_project, delete_learning, delete_sop |
| update_ | 15 | update_project, update_bookmark_notes, update_skill_category |
| mcp_ | 8 | mcp_list_servers, mcp_call_tool, mcp_set_config |
| set_ | 6 | set_setting, set_provider_config, set_sentinel_enabled |
| list_ | 5 | list_chat_messages, list_learnings, list_decisions |
| reorder_ | 4 | reorder_dashboard_sections, reorder_skill_categories |
| toggle_ | 3 | toggle_task_sub, toggle_bookmark_favorite, toggle_bookmark_archived |
| search_ | 3 | search_bookmarks, search_kb, global_search |
| wiki_ | 3 | wiki_get_index, wiki_ingest, wiki_lint |
| 其他 | 44 | move_*, trigger_dream, chat_execute, concierge_plan, 等 |

## 2. 前端调用模式

```typescript
// services/tauri.ts — 统一封装（safeInvoke 包装错误 + 类型）
export async function getProjects(): Promise<Project[]> {
  return safeInvoke<Project[]>('get_projects', {});
}

// 组件层经 useAsyncData 消费
const { data, loading, reload } = useAsyncData(getProjects, []);
```

## 3. 命令清单（按模块）

### 3.1 projects（30 命令）

| 命令 | 说明 |
|------|------|
| get_projects | 项目列表 |
| create_project / update_project / delete_project | 项目 CRUD |
| get_project_progress | 项目进度（含子任务统计） |
| get_phases / create_phase / update_phase / delete_phase | 阶段 CRUD（target_date/phase_type） |
| get_task_mains / create_task_main / update_task_main / delete_task_main | 主任务 CRUD |
| get_task_subs / create_task_sub / update_task_sub / delete_task_sub | 子任务 CRUD |
| toggle_task_sub | 完成/未完成切换（写 activity log） |
| bulk_toggle_task_subs | 批量切换完成状态 |
| move_task_sub | 移动子任务（跨主任务/排序） |
| get_kanban_cards / create_kanban_card / move_kanban_card / delete_kanban_card | 看板 CRUD + 拖拽移动 |
| get_selectable_task_subs | 可关联为卡片的子任务列表 |
| create_task_relation / get_task_relations / delete_task_relation | 子任务依赖 |
| get_gantt_data | 甘特图数据（phase/main/sub 三层） |
| get_task_activity | 子任务变更时间线（审计） |
| get_due_tasks | 到期主任务（含日粒度检查） |
| get_due_subs | 到期子任务（驱动通知） |
| get_completion_trend | 完成趋势（近 14 天） |

### 3.2 skills（19 命令）

| 命令 | 说明 |
|------|------|
| get_skills | Skill 列表（含泳道分组） |
| upsert_skill | 新增/更新 Skill |
| scan_skills_directory | 扫描 skills_root 目录入库 |
| translate_skill_excerpts | 翻译 Skill 摘要（AI） |
| get_skill_categories / create_skill_category / update_skill_category / delete_skill_category | 分类泳道 CRUD |
| move_skill_category | 移动泳道排序 |
| reorder_skill_categories | 泳道重排 |
| reorder_skills_in_category | 泳道内 Skill 重排 |
| debug_skills_state | 调试：泳道/Skill 状态 |
| get_sops / get_sop / create_sop / update_sop / delete_sop | SOP CRUD |
| generate_sop_from_skill | AI 逆向生成 SOP |

### 3.3 bookmarks（13 命令）

| 命令 | 说明 |
|------|------|
| get_bookmarks / get_bookmark | 列表/详情 |
| get_archived_bookmarks / get_favorite_bookmarks | 归档/收藏过滤 |
| create_bookmark / delete_bookmark / update_bookmark | 基础 CRUD |
| update_bookmark_notes | 更新笔记 |
| toggle_bookmark_favorite / toggle_bookmark_archived | 收藏/归档切换 |
| search_bookmarks | 搜索（title/url/tags/notes） |
| ai_tag_bookmark | AI 自动打标签 |
| ai_summarize_bookmark | AI 摘要 |
| open_external_url | 系统浏览器打开（经 shell 校验 URL） |

### 3.4 dashboard（20 命令）

| 命令 | 说明 |
|------|------|
| get_dashboard_sections / create_dashboard_section / update_dashboard_section / delete_dashboard_section | 分区 CRUD |
| reorder_dashboard_sections | 分区重排 |
| get_dashboard_cards / create_dashboard_card / update_dashboard_card / delete_dashboard_card | 卡片 CRUD |
| reorder_dashboard_cards | 卡片重排 |
| complete_pomodoro | 番茄钟完成（落库） |
| get_pomodoro_stats / get_pomodoro_today / get_focus_seconds | 番茄钟统计 |
| get_countdowns / create_countdown / update_countdown / delete_countdown | 倒计时 CRUD |
| get_dashboard_week_tasks | 周任务（周历视图） |
| get_project_recent_subs | 项目最近子任务 |

### 3.5 memory（15 命令）

| 命令 | 说明 |
|------|------|
| list_learnings / get_learning / create_learning / update_learning / delete_learning | 知识沉淀 CRUD |
| list_decisions / get_decision / create_decision / update_decision / delete_decision | 决策 CRUD |
| list_strategy_docs / get_strategy_doc / create_strategy_doc / update_strategy_doc / delete_strategy_doc | 策略文档 CRUD |

### 3.6 reviews（3 命令）

| 命令 | 说明 |
|------|------|
| get_reviews | 复盘列表 |
| upsert_review | 保存复盘（date 主键） |
| generate_daily_review | AI 生成今日复盘草稿 |

### 3.7 system（16 命令）

| 命令 | 说明 |
|------|------|
| get_setting / set_setting | 通用 KV 读写 |
| get_context | 应用上下文（工作区根目录等） |
| git_status / git_commit_push | Git 状态 / 提交推送 |
| list_ai_providers | Provider 预设列表 |
| get_provider_config / set_provider_config | LLM Provider 配置（**Key 不下发**） |
| test_provider_connection | 测试 LLM 连通性 |
| get_feishu_config / set_feishu_config | 飞书配置 |
| test_feishu_connection | 测试飞书连通性 |
| get_log_file_path | 日志文件路径 |
| get_cost_summary | 成本汇总（DISTINCT llm_call_id） |
| get_tool_call_stats | 工具调用统计 |
| get_model_pricing_config / set_model_pricing_config | 模型单价配置 |

### 3.8 chat（3 命令）

| 命令 | 说明 |
|------|------|
| chat_execute | 发送对话（流式响应走 chat-stream 事件） |
| list_chat_messages | 历史消息 |
| clear_chat_messages | 清空历史（+ emit chat-clear） |

### 3.9 concierge（2 命令）

| 命令 | 说明 |
|------|------|
| concierge_plan | 自然语言 → 结构化计划 |
| create_project_from_plan | 计划 → 项目落库（tasks 递归创建） |

### 3.10 knowledge / wiki（8 命令）

| 命令 | 说明 |
|------|------|
| wiki_get_index | Wiki 索引树 |
| wiki_ingest | 导入（流式进度 wiki-ingest-stream） |
| wiki_lint | 链接完整性检查 |
| rebuild_kb_index | 重建 FTS 索引（kb_fts） |
| search_kb | FTS 全文检索 |
| create_knowledge_note / read_knowledge_note / update_knowledge_note / delete_knowledge_note | flowix-core 笔记 CRUD |
| rebuild_knowledge_index | flowix 索引重建 |
| search_knowledge | flowix 笔记检索 |

### 3.11 fs（6 命令）

| 命令 | 说明 |
|------|------|
| read_directory_tree | 目录树（含配额限制） |
| read_text_file | 读文本文件 |
| write_text_file | 写文本文件 |
| create_directory | 建目录 |
| delete_file | 删文件 |
| rename_file | 重命名/移动 |

### 3.12 agent/sentinel（11 命令）

| 命令 | 说明 |
|------|------|
| get_health_scores | 项目健康度评分（气压表，本地规则） |
| get_risk_findings | 风险发现列表 |
| dismiss_finding | 忽略风险 |
| rescan_sentinel | 手动触发扫描 |
| get_sentinel_enabled / set_sentinel_enabled | 哨兵开关 |
| get_sentinel_report | AI 综合研判报告（单行） |
| apply_sentinel_suggestion | 采纳建议（落库） |
| trigger_dream | 手动触发记忆整合 |
| get_dream_status / get_dream_config / set_dream_config | Dream 状态/配置 |

### 3.13 mcp（8 命令）

| 命令 | 说明 |
|------|------|
| mcp_list_servers | Server 列表 |
| mcp_start_server / mcp_stop_server | 启停（stdio/SSE/HTTP） |
| mcp_get_tools | 工具清单 |
| mcp_call_tool | 调用工具 |
| mcp_get_config / mcp_set_config | 配置读写 |
| mcp_remove_server | 移除 Server |

### 3.14 search（1 命令）

| 命令 | 说明 |
|------|------|
| global_search | 全局搜索（Cmd+K，跨 projects/tasks/notes/skills） |

### 3.15 其他（`onboarding`/预留，若存在）

> 注意：**`get_heatmap_records` / `upsert_heatmap_record` 在 Rust 端未注册**
> （前端 `services/tauri.ts` 有封装但后端无实现，调用必失败）。如需保留请在
> `commands/*.rs` 实现并注册，否则删除前端封装。

## 4. 核心类型定义

```typescript
// ── 项目 ──
interface Project { id: string; title: string; description: string; owner: string;
  due_date: string; progress: number; tags: string[]; created_at: string; updated_at: string; }
interface Phase { id: string; project_id: string; title: string; target_date: string;
  phase_type: 'phase'|'milestone'|'iteration'; sort_order: number; }
interface TaskMain { id: string; phase_id: string; title: string; status: string;
  priority: 'low'|'normal'|'high'|'urgent'; sort_order: number; }
interface TaskSub { id: string; main_id: string; title: string; assignee: string;
  start_date: string; due_date: string; completed: number; status: string;
  priority: string; tags: string[]; sort_order: number; }
interface KanbanCard { id: string; project_id: string; column_type: string;
  title: string; tags: string[]; source_task_id: string; sort_order: number; }
interface TaskRelation { id: string; from_id: string; to_id: string;
  relation_type: 'blocks'|'blocked_by'|'relates_to'; }

// ── 技能 ──
interface Skill { id: string; title: string; excerpt: string; tags: string[];
  file_path: string; category: string; sort_order: number; updated_at: string; }
interface SkillCategory { id: string; name: string; color: string; sort_order: number; }
interface Sop { id: string; skill_id: string|null; title: string; content: string;
  source: 'manual'|'ai_decomposed'; sort_order: number; }

// ── 在线文档 ──
interface Bookmark { id: string; category: string; title: string; url: string;
  sort_order: number; description: string; tags: string[]; notes: string;
  ai_summary: string; favorite: number; archived: number; created_at: string; updated_at: string; }

// ── 仪表盘 ──
interface DashboardSection { id: string; title: string;
  section_type: 'memo'|'todo'|'projects'|'notes'; sort_order: number;
  collapsed: number; is_fixed: number; }
interface DashboardCard { id: string; section_id: string; card_type: string;
  content: Record<string, unknown>; source_task_id: string; gcol: number;
  grow: number; sort_order: number; source_project_id: string; }
interface PomodoroSession { id: string; activity: string; task_sub_id: string;
  started_at: string; duration_sec: number; }
interface Countdown { id: string; title: string; target_date: string;
  source_project_id: string; sort_order: number; }

// ── 记忆库 ──
interface Learning { id: string; title: string; content: string; source_file: string;
  tags: string[]; created_at: string; updated_at: string; }
interface Decision { id: string; title: string; rationale: string;
  alternatives: string[]; source_file: string;
  status: 'active'|'superseded'|'archived'; }
interface StrategyDoc { id: string; title: string; content: string;
  category: string; source_file: string; }

// ── 哨兵 ──
interface RiskFinding { id: string; project_id: string; project_title: string;
  risk_type: string; severity: string; title: string; detail: string;
  task_id: string; created_at: string; dismissed: number; }
interface SentinelReport { id: number; summary: string; briefs_json: string; created_at: string; }

// ── 对话 ──
interface ChatMessage { id: string; role: 'user'|'assistant'|'tool'; content: string;
  tool_calls: string; tool_call_id: string; tool_name: string; seq: number; created_at: string; }
interface ToolCallLog { id: string; llm_call_id: string; iteration: number;
  tool_name: string; arguments: string; result: string; success: number;
  duration_ms: number; tokens_in: number; tokens_out: number; model: string;
  estimated: number; created_at: string; }

// ── 复盘 ──
interface Review { date: string; file_path: string; template_used: string; }
```

## 5. 事件契约

| 事件名 | 方向 | 载荷 | 前端订阅 |
|--------|------|------|----------|
| `chat-stream` | 后端→前端 | String（文本行） | Chat 组件 |
| `chat-clear` | 后端→前端 | () | Chat 组件（/clear 后清空界面） |
| `sentinel-findings` | 后端→前端 | RiskFinding[] | 哨兵状态条 |
| `sentinel-report` | 后端→前端 | SentinelReport | 哨兵面板 |
| `wiki-ingest-stream` | 后端→前端 | String（进度行） | Wiki 导入面板 |

## 6. Chat 斜杠命令（chat_execute 内部解析）

| 命令 | 行为 |
|------|------|
| `/help` | 列出可用命令 |
| `/status` | 当前上下文状态 |
| `/clear` | 清空对话历史（+ emit chat-clear） |
| `/decompose` | 任务拆解（AI 工具调用） |
| `/analyze` | 项目分析（AI 工具调用） |

## 7. 版本与兼容

- 命令名稳定：`get_*` / `create_*` / `update_*` / `delete_*` 前缀为 CRUD 约定
- 字段扩展向后兼容：SQLite 迁移只加列不删列；前端类型允许 `string[]` 与 `TEXT '[]'` 互转
- 新增命令必须同步更新本文档 §3 清单，否则视为文档漂移
