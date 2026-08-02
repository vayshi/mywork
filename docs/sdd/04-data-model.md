# 04 — 数据模型

> Personal OS v1.1.0 | 更新日期: 2026-08-02
>
> 本版对齐：SQLite **24 张表** + FTS5 虚拟表、settings 预置键、flowix-core 知识存储、文件系统结构。

## 1. 存储总览

| 存储 | 位置 | 用途 | 说明 |
|------|------|------|------|
| SQLite `personal-os.db` | `app_data_dir/` | 业务数据（任务/技能/书签/记忆/哨兵/对话） | WAL 模式，23 张实体表 + 1 张日志表 + 1 个 FTS5 虚拟表 |
| flowix-core 知识存储 | `app_data_dir/knowledge/` | 知识笔记（Markdown 真源 + index.db） | 与 personal-os.db **完全独立**，零冲突、零迁移 |
| 应用日志 | `app_data_dir/logs/` | 运行日志 | env_logger 输出 |
| 用户工作区 | `workspace_root`（settings 配置） | 项目任务/Skill/复盘/写作 Markdown 文件 | 路径经 fs.rs 校验 |

## 2. 设计约定

1. **主键**：一律 `TEXT` UUID（前端/后端生成），`sentinel_reports` 例外（单行 `id=1`）
2. **时间戳**：默认 `datetime('now')`（UTC）；哨兵/对话/日志相关表用 `datetime('now','localtime')`
3. **列表字段**：一律 JSON 数组字符串（如 `tags TEXT DEFAULT '[]'`），应用层序列化
4. **软关系**：`kanban_cards.source_task_id`、`pomodoro_sessions.task_sub_id`、`countdowns.source_project_id` 等为**逻辑关联**（无外键约束，值为空串表示未关联）
5. **级联删除**：仅在有 `REFERENCES ... ON DELETE CASCADE` 处生效（见 §7 ER 关系）
6. **版本迁移**：`CREATE TABLE IF NOT EXISTS` 不更新旧表 → 采用 `ensure_*_schema` + `add_column_if_missing` 容错迁移（见 §8）

## 3. 表清单（24 张 + FTS5）

| # | 表名 | 分组 | 用途 |
|---|------|------|------|
| 1 | `projects` | 项目计划 | 项目 |
| 2 | `task_phases` | 项目计划 | 阶段/里程碑/迭代 |
| 3 | `task_mains` | 项目计划 | 主任务 |
| 4 | `task_subs` | 项目计划 | 子任务（可执行单元） |
| 5 | `kanban_cards` | 项目计划 | 看板卡片 |
| 6 | `task_relations` | 项目计划 | 子任务依赖关系 |
| 7 | `task_activity_log` | 项目计划 | 子任务变更时间线（审计） |
| 8 | `skills` | 技能 | Skill |
| 9 | `skill_categories` | 技能 | Skill 分类泳道 |
| 10 | `sops` | 技能 | SOP（操作化拆解，人工/AI 生成） |
| 11 | `bookmarks` | 在线文档 | 书签（含增强字段） |
| 12 | `reviews` | 复盘 | 每日复盘索引（date 为主键） |
| 13 | `settings` | 系统 | KV 配置 |
| 14 | `dashboard_sections` | 仪表盘 | 工作台分区 |
| 15 | `dashboard_cards` | 仪表盘 | 分区内卡片（网格布局） |
| 16 | `pomodoro_sessions` | 仪表盘 | 番茄钟会话 |
| 17 | `countdowns` | 仪表盘 | 倒计时 |
| 18 | `risk_findings` | Agent/哨兵 | 哨兵风险发现 |
| 19 | `sentinel_reports` | Agent/哨兵 | AI 综合研判报告（单行） |
| 20 | `learnings` | 记忆库 | 沉淀的可复用知识 |
| 21 | `decisions` | 记忆库 | 决策记录 |
| 22 | `strategy_docs` | 记忆库 | 策略文档 |
| 23 | `chat_messages` | 对话 | 对话历史持久化 |
| 24 | `tool_calls_log` | 对话 | 工具调用 + LLM 用量日志（成本跟踪） |
| — | `kb_fts` | 检索 | FTS5 虚拟表（trigram，支持中文子串检索） |

## 4. Schema 明细

### 4.1 项目计划（7 表）

**projects** — 项目
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| id | TEXT PK | | uuid |
| title | TEXT NOT NULL | | 标题 |
| description | TEXT | '' | 描述 |
| owner | TEXT | '' | 负责人 |
| due_date | TEXT | '' | 截止日期 |
| progress | REAL | 0.0 | 进度 0~1 |
| tags | TEXT | '[]' | JSON 数组（迁移补充） |
| created_at | TEXT | datetime('now') | |
| updated_at | TEXT | datetime('now') | |

**task_phases** — 阶段
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| id | TEXT PK | | uuid |
| project_id | TEXT NOT NULL | | FK → projects(id) ON DELETE CASCADE |
| title | TEXT NOT NULL | | 阶段标题 |
| target_date | TEXT | '' | 目标日期（迁移补充） |
| phase_type | TEXT | 'phase' | phase \| milestone \| iteration |
| sort_order | INTEGER | 0 | 排序 |
| created_at | TEXT | datetime('now') | |

**task_mains** — 主任务
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| id | TEXT PK | | uuid |
| phase_id | TEXT NOT NULL | | FK → task_phases(id) ON DELETE CASCADE |
| title | TEXT NOT NULL | | |
| status | TEXT | 'pending' | pending \| ... |
| priority | TEXT | 'normal' | low \| normal \| high \| urgent（迁移补充） |
| sort_order | INTEGER | 0 | |

**task_subs** — 子任务（可执行单元）
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| id | TEXT PK | | uuid |
| main_id | TEXT NOT NULL | | FK → task_mains(id) ON DELETE CASCADE |
| title | TEXT NOT NULL | | |
| assignee | TEXT | '' | 负责人 |
| start_date | TEXT | '' | |
| due_date | TEXT | '' | 到期（驱动通知/甘特） |
| completed | INTEGER | 0 | 旧版布尔完成标记（保留兼容） |
| status | TEXT | 'todo' | todo \| in_progress \| done \| blocked \| cancelled（迁移补充） |
| priority | TEXT | 'normal' | low \| normal \| high \| urgent（迁移补充） |
| tags | TEXT | '[]' | JSON 数组（迁移补充） |
| sort_order | INTEGER | 0 | |

**kanban_cards** — 看板卡片
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| id | TEXT PK | | uuid |
| project_id | TEXT | | FK → projects(id) ON DELETE CASCADE |
| column_type | TEXT NOT NULL | 'todo' | 泳道（todo/doing/done 等） |
| title | TEXT NOT NULL | | |
| tags | TEXT | '[]' | |
| source_task_id | TEXT | '' | 逻辑关联 task_subs.id |
| sort_order | INTEGER | 0 | |

**task_relations** — 子任务依赖
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| id | TEXT PK | | uuid |
| from_id | TEXT NOT NULL | | FK → task_subs(id) ON DELETE CASCADE |
| to_id | TEXT NOT NULL | | FK → task_subs(id) ON DELETE CASCADE |
| relation_type | TEXT NOT NULL | | blocks \| blocked_by \| relates_to |
| | | | **UNIQUE(from_id, to_id, relation_type)** |

**task_activity_log** — 变更时间线（审计）
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| id | TEXT PK | | uuid |
| task_id | TEXT NOT NULL | | FK → task_subs(id) ON DELETE CASCADE |
| field | TEXT NOT NULL | | 变更字段名 |
| old_value | TEXT | NULL | 旧值 |
| new_value | TEXT | NULL | 新值 |
| changed_at | TEXT | datetime('now') | |
| actor | TEXT | 'user' | user \| agent（Agent 代执行时落 'agent'，迁移补充） |

### 4.2 技能（3 表）

**skills** — Skill
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| id | TEXT PK | | uuid |
| title | TEXT NOT NULL | | |
| excerpt | TEXT | '' | 摘要 |
| tags | TEXT | '[]' | |
| file_path | TEXT | '' | 对应 Markdown 文件 |
| category | TEXT | '_uncategorized' | 泳道 id（迁移补充） |
| sort_order | INTEGER | 0 | 迁移补充 |
| soul | TEXT | NULL | 人格描述（DeepTutor SKILL.md 规范，U3 补充） |
| capabilities | TEXT | NULL | capability 白名单 JSON（`["chat","research"]`） |
| allowed_tools | TEXT | NULL | 工具名白名单 JSON（`["search_kb_notes"]`） |
| updated_at | TEXT | datetime('now') | |

**skill_categories** — 分类泳道
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| id | TEXT PK | | uuid；内置 `_uncategorized`（未分类，sort_order=9999） |
| name | TEXT NOT NULL | | 分类名 |
| color | TEXT | '' | 泳道颜色 |
| sort_order | INTEGER | 0 | |
| created_at | TEXT | datetime('now') | |

**sops** — SOP
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| id | TEXT PK | | uuid |
| skill_id | TEXT | NULL | FK → skills(id) **ON DELETE SET NULL** |
| title | TEXT NOT NULL | | |
| content | TEXT | '' | SOP 正文 |
| source | TEXT | 'manual' | manual \| ai_decomposed（AI 逆向生成） |
| sort_order | INTEGER | 0 | |
| created_at | TEXT | datetime('now') | |
| updated_at | TEXT | datetime('now') | |

### 4.3 在线文档（1 表）

**bookmarks** — 书签（参考 linkding / Karakeep 数据模型）
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| id | TEXT PK | | uuid |
| category | TEXT | '' | 分类 |
| title | TEXT NOT NULL | | |
| url | TEXT NOT NULL | | |
| sort_order | INTEGER | 0 | |
| description | TEXT | '' | 描述（迁移补充） |
| tags | TEXT | '[]' | JSON 数组（迁移补充） |
| notes | TEXT | '' | 个人笔记（迁移补充） |
| ai_summary | TEXT | '' | AI 摘要（迁移补充） |
| favorite | INTEGER | 0 | 收藏（迁移补充） |
| archived | INTEGER | 0 | 归档（迁移补充） |
| created_at | TEXT | '' | 迁移补充；已有行回填 datetime('now') |
| updated_at | TEXT | '' | 同上 |

### 4.4 复盘（1 表）

**reviews**
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| date | TEXT PK | | 日期（YYYY-MM-DD） |
| file_path | TEXT | '' | 复盘 Markdown 文件路径 |
| template_used | TEXT | '' | 使用的模板 |

### 4.5 系统设置（1 表）

**settings** — KV
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| key | TEXT PK | | |
| value | TEXT NOT NULL | | |

**预置键（init_database 时 INSERT OR IGNORE）：**

| key | 初始值 | 说明 |
|-----|--------|------|
| workspace_root | '' | 工作区根目录 |
| skills_root | '' | Skill 目录 |
| review_root | '' | 复盘目录 |
| writing_root | '' | 写作目录 |
| mcp_servers_config | '[]' | MCP Server 配置列表 |
| feishu_app_config | `{"app_id":null,"app_secret":null,"encrypt_key":null,"verification_token":null}` | 飞书应用配置 |
| dream_enabled | 'false' | Dream 记忆整合开关 |
| dream_interval_hours | '6' | Dream 运行间隔（小时） |
| dream_last_seq | '0' | Dream 上次处理的消息 seq |
| dream_last_run_at | 'null' | Dream 上次运行时间 |

**运行时键（命令层写入，无预置）：**

| key | 说明 |
|-----|------|
| ai_provider_config | LLM Provider 配置（base_url / api_key / model），**Key 永不下发前端** |
| sentinel_enabled | 哨兵总开关（内存态 + 持久化双重） |

### 4.6 仪表盘（4 表）

**dashboard_sections** — 工作台分区
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| id | TEXT PK | | uuid |
| title | TEXT NOT NULL | | 分区标题 |
| section_type | TEXT NOT NULL | 'memo' | memo \| todo \| projects \| notes |
| sort_order | INTEGER | 0 | |
| collapsed | INTEGER | 0 | 折叠状态 |
| is_fixed | INTEGER | 0 | 固定分区（迁移补充，「项目工作区」用） |
| created_at | TEXT | datetime('now') | |

**dashboard_cards** — 分区卡片
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| id | TEXT PK | | uuid |
| section_id | TEXT NOT NULL | | FK → dashboard_sections(id) ON DELETE CASCADE |
| card_type | TEXT NOT NULL | 'memo' | 卡片类型 |
| content | TEXT | '{}' | JSON：`{ text?, items?, file_refs?, project_filter? }` |
| source_task_id | TEXT | '' | 关联 task_subs.id（todo 卡片可选） |
| gcol | INTEGER | 1 | grid 列宽 |
| grow | INTEGER | 1 | grid 行高 |
| sort_order | INTEGER | 0 | |
| source_project_id | TEXT | '' | 绑定项目（「项目节点」卡片，迁移补充） |
| created_at | TEXT | datetime('now') | |

**pomodoro_sessions** — 番茄钟会话
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| id | TEXT PK | | uuid |
| activity | TEXT | 'focus' | 活动名（focus/break 等） |
| task_sub_id | TEXT | '' | 逻辑关联 task_subs.id |
| started_at | TEXT NOT NULL | | 开始时间 |
| duration_sec | INTEGER NOT NULL | | 时长（秒） |

**countdowns** — 倒计时
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| id | TEXT PK | | uuid |
| title | TEXT NOT NULL | | |
| target_date | TEXT NOT NULL | | 目标日期 |
| source_project_id | TEXT | '' | 逻辑关联 projects.id |
| sort_order | INTEGER | 0 | |

### 4.7 Agent / 哨兵（2 表）

**risk_findings** — 哨兵风险发现
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| id | TEXT PK | | uuid |
| project_id | TEXT NOT NULL | | 所属项目 |
| project_title | TEXT | '' | 项目标题快照 |
| risk_type | TEXT NOT NULL | | 风险类型 |
| severity | TEXT NOT NULL | | 严重级别 |
| title | TEXT NOT NULL | | 风险标题 |
| detail | TEXT | '' | 详情 |
| task_id | TEXT | '' | 关联 task_subs.id |
| created_at | TEXT | datetime('now','localtime') | |
| dismissed | INTEGER | 0 | 已忽略 |

**sentinel_reports** — AI 综合研判报告（单行）
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| id | INTEGER PK | | **CHECK (id = 1)**，整体替换 |
| summary | TEXT | '' | 报告摘要 |
| briefs_json | TEXT | '[]' | 简报列表 JSON |
| created_at | TEXT | datetime('now','localtime') | |

### 4.8 记忆库（3 表）

**learnings** — 可复用知识
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| id | TEXT PK | | uuid |
| title | TEXT NOT NULL | | |
| content | TEXT | '' | |
| source_file | TEXT | '' | 来源文件 |
| tags | TEXT | '[]' | JSON 数组 |
| created_at | TEXT | datetime('now') | |
| updated_at | TEXT | datetime('now') | |

**decisions** — 决策记录
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| id | TEXT PK | | uuid |
| title | TEXT NOT NULL | | |
| rationale | TEXT | '' | 决策理由 |
| alternatives | TEXT | '[]' | JSON 数组：被考虑的备选方案 |
| source_file | TEXT | '' | |
| status | TEXT | 'active' | active \| superseded \| archived |
| created_at | TEXT | datetime('now') | |
| updated_at | TEXT | datetime('now') | |

**strategy_docs** — 策略文档
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| id | TEXT PK | | uuid |
| title | TEXT NOT NULL | | |
| content | TEXT | '' | |
| category | TEXT | '_uncategorized' | |
| source_file | TEXT | '' | |
| created_at | TEXT | datetime('now') | |
| updated_at | TEXT | datetime('now') | |

### 4.9 对话（2 表）

**chat_messages** — 对话历史
| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| id | TEXT PK | | uuid |
| role | TEXT NOT NULL | | user \| assistant \| tool |
| content | TEXT | '' | |
| tool_calls | TEXT | '[]' | JSON 数组（assistant 消息的工具调用） |
| tool_call_id | TEXT | '' | tool 消息关联的 tool_call id |
| tool_name | TEXT | '' | tool 消息对应工具名（Gemini functionResponse.name，迁移补充） |
| seq | INTEGER NOT NULL | 0 | 单调递增序列号（避免同时间戳排序不确定，迁移补充） |
| created_at | TEXT | datetime('now','localtime') | |

**tool_calls_log** — 工具调用 + 用量日志（U4 成本跟踪）
> 一行 = 一次工具调用；同一轮 LLM 调用产生的多个 tool_call 共享同一 `llm_call_id`，
> tokens_in/tokens_out/estimated 复制到每个 tool_call 行；纯文本响应记 `tool_name='(text_response)'`。

| 列 | 类型 | 默认 | 说明 |
|----|------|------|------|
| id | TEXT PK | | uuid |
| llm_call_id | TEXT | '' | 同一轮 LLM 调用标识（uuid，多 tool_call 共享） |
| iteration | INTEGER NOT NULL | 0 | Agent Loop 第几次迭代 |
| tool_name | TEXT NOT NULL | | 工具名（纯文本响应 `'(text_response)'`） |
| arguments | TEXT | '' | 工具入参 JSON |
| result | TEXT | '' | 工具返回 JSON（**截断 500 字符**） |
| success | INTEGER NOT NULL | 0 | 1=成功，0=失败 |
| duration_ms | INTEGER NOT NULL | 0 | 工具执行耗时（毫秒） |
| tokens_in | INTEGER NOT NULL | 0 | 本次 LLM 调用输入 token（共享） |
| tokens_out | INTEGER NOT NULL | 0 | 本次 LLM 调用输出 token（共享） |
| model | TEXT | '' | 模型名 |
| estimated | INTEGER NOT NULL | 0 | 1=本地估算，0=真实返回 |
| created_at | TEXT | datetime('now','localtime') | |

> 成本统计：U5 查询用 `DISTINCT llm_call_id` 去重 LLM 用量，避免重复计算。

### 4.10 FTS5 虚拟表

**kb_fts** — 本地全文检索
```sql
CREATE VIRTUAL TABLE kb_fts USING fts5(
    source_type,  -- 'project' | 'task' | 'note' | 'skill' | 'learning' | 'decision' | 'strategy'
    source_id,    -- 对应表主键
    title,        -- 标题/名称
    body,         -- 可检索正文
    project_id,   -- 按项目过滤（可空）
    tokenize='trigram'  -- 三元组分词：支持中文/CJK 子串检索（unicode61 不切分中文）
);
```
> FTS 内容由各写路径（项目/任务/笔记/Skill/记忆）同步维护，`rebuild_kb_index` 可全量重建。

## 5. 索引清单

| 索引 | 表 | 用途 |
|------|-----|------|
| idx_skills_category | skills | 按泳道过滤 |
| idx_skill_categories_sort | skill_categories | 排序 |
| idx_sops_skill_id | sops | 按 Skill 查 SOP |
| idx_task_subs_main_id | task_subs | 按主任务查子任务 |
| idx_task_subs_due_date | task_subs | 到期任务（通知/甘特） |
| idx_task_subs_completed | task_subs | 完成过滤 |
| idx_task_mains_phase_id | task_mains | 按阶段查主任务 |
| idx_task_phases_project_id | task_phases | 按项目查阶段 |
| idx_kanban_cards_project_id | kanban_cards | 按项目查看板 |
| idx_task_relations_from_id / to_id | task_relations | 依赖查询 |
| idx_bookmarks_category | bookmarks | 按分类过滤 |
| idx_dashboard_cards_section_id | dashboard_cards | 按分区查卡片 |
| idx_pomodoro_sessions_started_at / task_sub_id | pomodoro_sessions | 时间线/任务统计 |
| idx_countdowns_source_project_id | countdowns | 项目倒计时 |
| idx_chat_messages_created / seq | chat_messages | 对话历史 |
| idx_learnings_created | learnings | 时间线 |
| idx_decisions_status | decisions | 状态过滤 |
| idx_strategy_docs_category | strategy_docs | 分类过滤 |
| idx_tool_calls_log_created / tool_name / model / llm_call_id | tool_calls_log | 用量统计/去重 |

## 6. 文件系统结构

```
{workspace_root}/
├── skills/                    # skills_root：Skill Markdown（每个 Skill 一个目录/文件）
├── reviews/                   # review_root：每日复盘（YYYY-MM-DD.md + 模板）
├── writing/                   # writing_root：写作室内容
└── ...                        # 其余由用户组织

{app_data_dir}/
├── personal-os.db             # SQLite 业务库（24 表）
├── knowledge/                 # flowix-core 知识库（Markdown 真源）
│   ├── **/*.md                #   笔记文件（内容真源）
│   ├── .history/              #   历史/回收站
│   └── index.db               #   可重建的索引（与业务库完全独立）
└── logs/                      # env_logger 运行日志
```

## 7. ER 关系与级联规则

```
projects ──< task_phases ──< task_mains ──< task_subs ──< task_activity_log
    │            │               │             │  └────── task_relations (from/to)
    │            │               │             └────── (逻辑) kanban_cards.source_task_id
    │            │               │             └────── (逻辑) pomodoro_sessions.task_sub_id
    │            │               └────────────── (逻辑) risk_findings.task_id
    │            └────────────── (逻辑) kanban_cards.project_id ←── 无 FK 约束，软关联
    └──────────── (逻辑) countdowns.source_project_id ──┐
    └──────────── (逻辑) risk_findings.project_id ──────┴── 软关联（无外键）

skills ──< sops (ON DELETE SET NULL)
skill_categories ──(逻辑) skills.category

dashboard_sections ──< dashboard_cards (ON DELETE CASCADE)
```

**级联规则汇总：**
- `projects → task_phases → task_mains → task_subs → task_relations / task_activity_log`：**ON DELETE CASCADE**（整链删除）
- `kanban_cards.project_id` → `projects`：**软关联**（值为空串可脱离项目）
- `sops.skill_id` → `skills`：**ON DELETE SET NULL**
- `dashboard_sections → dashboard_cards`：**ON DELETE CASCADE**

## 8. 迁移策略

`CREATE TABLE IF NOT EXISTS` 不会为旧表补新列 → 采用**容错迁移**模式：

```
init_database()
  ├── execute_batch(基础 24 表 + 预置 settings + 索引)
  ├── ensure_skills_schema()      # skills: category/sort_order/soul/capabilities/allowed_tools
  ├── ensure_projects_schema()    # projects.tags; task_phases.target_date/phase_type;
  │                               # task_mains.priority; task_subs.status/priority/tags;
  │                               # bookmarks 增强字段(10 列)+时间戳回填;
  │                               # task_activity_log 建表 + actor; completed→status 回填
  ├── ensure_dashboard_schema()   # dashboard_sections.is_fixed; dashboard_cards.source_project_id
  ├── ensure_memory_schema()      # 占位（三表已在基础建表创建）
  ├── ensure_sops_schema()        # sops 表 + 索引
  ├── ensure_chat_messages_schema() # chat_messages.tool_name/seq + 索引
  └── 插入内置泳道 '_uncategorized'
```

辅助函数 `add_column_if_missing(conn, table, column, definition)`：PRAGMA table_info 检查后
ALTER TABLE ADD COLUMN，幂等安全。所有 `ensure_*` 均为 `pub`，命令层可兜底调用。

## 9. 访问模式

```rust
// 同步读 KV（供非命令上下文复用：fs 路径校验、chat 工作区定位）
pub fn get_setting_sync(conn: &Connection, key: &str) -> Result<String, rusqlite::Error>

// 通用查询映射（封装 prepare/query_map/filter_map/collect 样板）
pub fn query_rows<T, P>(conn: &Connection, sql: &str, params: P, mapper: ...) -> Result<Vec<T>, String>

// 写命令成功后标记哨兵（零 LLM 依赖）
app_state.mark_sentinel_dirty();   // 哨兵关闭时直接跳过，零后台开销
```

## 10. 与 flowix-core 知识库的关系

| 维度 | personal-os.db | flowix-core (`knowledge/`) |
|------|----------------|----------------------------|
| 定位 | 业务关系数据 | 知识笔记内容 |
| 真源 | SQLite | **Markdown 文件**（index.db 可重建） |
| 迁移 | ensure_* 容错迁移 | 零迁移（文件即真源） |
| 互操作 | 无依赖 | 无依赖（完全独立） |

> 知识笔记命令（KB 系）走 `knowledge_core` → flowix-core `MemoFile`；
> 业务表（任务/Skill/记忆）走 rusqlite。两者通过 `kb_fts` 的 source_type 索引语义隔离。
