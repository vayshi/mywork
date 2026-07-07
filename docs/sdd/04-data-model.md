# 04 — 数据模型

> Personal OS v1.1.0 | 更新日期: 2025-07-05

## 1. SQLite 数据库

数据库文件: `{app_data_dir}/personal-os.db`
引擎: SQLite (via rusqlite 0.32 bundled)
外键: `PRAGMA foreign_keys = ON`

## 2. 表结构

### 2.1 `projects` — 项目

| 列 | 类型 | 约束 | 说明 |
|----|------|------|------|
| id | TEXT | PRIMARY KEY | UUID v4 |
| title | TEXT | NOT NULL | 项目标题 |
| description | TEXT | DEFAULT '' | 项目描述 |
| owner | TEXT | DEFAULT '' | 负责人 |
| due_date | TEXT | DEFAULT '' | 截止日期 |
| progress | REAL | DEFAULT 0.0 | 进度百分比 (0-100) |
| created_at | TEXT | DEFAULT datetime('now') | 创建时间 |
| updated_at | TEXT | DEFAULT datetime('now') | 更新时间 |

### 2.2 `task_phases` — 任务阶段 (Level 1)

| 列 | 类型 | 约束 | 说明 |
|----|------|------|------|
| id | TEXT | PRIMARY KEY | UUID v4 |
| project_id | TEXT | NOT NULL, FK → projects(id) ON DELETE CASCADE | 所属项目 |
| title | TEXT | NOT NULL | 阶段标题 |
| target_date | TEXT | DEFAULT '' | 目标日期（里程碑语义） |
| phase_type | TEXT | DEFAULT 'phase' | phase / milestone / iteration |
| sort_order | INTEGER | DEFAULT 0 | 排序序号 |
| created_at | TEXT | DEFAULT datetime('now') | 创建时间 |

### 2.3 `task_mains` — 主任务 (Level 2)

| 列 | 类型 | 约束 | 说明 |
|----|------|------|------|
| id | TEXT | PRIMARY KEY | UUID v4 |
| phase_id | TEXT | NOT NULL, FK → task_phases(id) ON DELETE CASCADE | 所属阶段 |
| title | TEXT | NOT NULL | 任务标题 |
| status | TEXT | DEFAULT 'pending' | 状态: pending / in_progress / completed |
| priority | TEXT | DEFAULT 'normal' | 优先级: low / normal / high / urgent |
| sort_order | INTEGER | DEFAULT 0 | 排序序号 |

### 2.4 `task_subs` — 子任务 (Level 3)

| 列 | 类型 | 约束 | 说明 |
|----|------|------|------|
| id | TEXT | PRIMARY KEY | UUID v4 |
| main_id | TEXT | NOT NULL, FK → task_mains(id) ON DELETE CASCADE | 所属主任务 |
| title | TEXT | NOT NULL | 子任务标题 |
| assignee | TEXT | DEFAULT '' | 负责人 |
| start_date | TEXT | DEFAULT '' | 开始日期 |
| due_date | TEXT | DEFAULT '' | 截止日期 |
| completed | INTEGER | DEFAULT 0 | 完成状态 (0=未完成, 1=已完成) —— **派生字段**，事实来源为 `status` |
| status | TEXT | DEFAULT 'todo' | 状态机: todo / in_progress / done / blocked / cancelled |
| priority | TEXT | DEFAULT 'normal' | 优先级: low / normal / high / urgent |
| tags | TEXT | DEFAULT '[]' | 标签 (JSON 数组字符串) |
| sort_order | INTEGER | DEFAULT 0 | 排序序号 |

> **状态机说明**（v1.2）：`status` 为子任务唯一事实来源。`completed` 保留以兼容旧查询，`toggle_task_sub` 同时维护两者。进度聚合改用 `status='done'` 计算（见 §5）。

### 2.5 `kanban_cards` — 看板卡片

| 列 | 类型 | 约束 | 说明 |
|----|------|------|------|
| id | TEXT | PRIMARY KEY | UUID v4 |
| project_id | TEXT | FK → projects(id) ON DELETE CASCADE | 所属项目 |
| column_type | TEXT | NOT NULL DEFAULT 'todo' | 列: todo / in_progress / done |
| title | TEXT | NOT NULL | 卡片标题 |
| tags | TEXT | DEFAULT '[]' | 标签 (JSON 数组字符串) |
| source_task_id | TEXT | DEFAULT '' | 关联 task_subs.id（'' = 独立卡片）。拖拽看板卡会联动更新对应 task_subs.status |
| sort_order | INTEGER | DEFAULT 0 | 排序序号 |

### 2.6 `task_relations` — 任务依赖关系（v1.2 新增）

| 列 | 类型 | 约束 | 说明 |
|----|------|------|------|
| id | TEXT | PRIMARY KEY | UUID v4 |
| from_id | TEXT | NOT NULL, FK → task_subs(id) ON DELETE CASCADE | 依赖源任务 |
| to_id | TEXT | NOT NULL, FK → task_subs(id) ON DELETE CASCADE | 依赖目标任务 |
| relation_type | TEXT | NOT NULL | blocks / blocked_by / relates_to |

> 唯一约束 `(from_id, to_id, relation_type)`。`blocked_by` 为 `blocks` 的反向冗余（写入时成对维护）。删除子任务级联清关系。写入前做环检测（A blocks B 且 B 间接依赖 A 则拒绝）。

### 2.6 `skills` — Skill 元数据

| 列 | 类型 | 约束 | 说明 |
|----|------|------|------|
| id | TEXT | PRIMARY KEY | 文件相对路径转换的 ID |
| title | TEXT | NOT NULL | Skill 标题 (来自 Frontmatter) |
| excerpt | TEXT | DEFAULT '' | 摘要 (来自 Frontmatter) |
| tags | TEXT | DEFAULT '[]' | 标签 (JSON 数组字符串) |
| file_path | TEXT | DEFAULT '' | 文件绝对路径 |
| updated_at | TEXT | DEFAULT datetime('now') | 更新时间 |

### 2.7 `bookmarks` — 书签

| 列 | 类型 | 约束 | 说明 |
|----|------|------|------|
| id | TEXT | PRIMARY KEY | UUID v4 |
| category | TEXT | DEFAULT '' | 分类 |
| title | TEXT | NOT NULL | 书签标题 |
| url | TEXT | NOT NULL | URL |
| sort_order | INTEGER | DEFAULT 0 | 排序序号 |

### 2.8 `reviews` — 复盘记录

| 列 | 类型 | 约束 | 说明 |
|----|------|------|------|
| date | TEXT | PRIMARY KEY | 日期 (YYYY-MM-DD) |
| file_path | TEXT | DEFAULT '' | 文件路径 |
| template_used | TEXT | DEFAULT '' | 使用的模板名 |

### 2.9 `settings` — KV 配置存储

| 列 | 类型 | 约束 | 说明 |
|----|------|------|------|
| key | TEXT | PRIMARY KEY | 配置键 |
| value | TEXT | NOT NULL | 配置值 |

**预置键**:

| Key | 默认值 | 说明 |
|-----|--------|------|
| workspace_root | '' | 工作区根目录 |
| skills_root | '' | Skill 目录 |
| review_root | '' | 复盘目录 |

## 3. ER 关系图

```
projects (1) ──< task_phases (N)
    │                  │
    │                  └──< task_mains (N)
    │                           │
    │                           └──< task_subs (N)
    │                                  │
    │                                  └──< task_relations (N)  ← from_id/to_id 均指向 task_subs
    │
    └──< kanban_cards (N)   ← source_task_id 可选关联 task_subs

skills        (独立)
bookmarks     (独立)
reviews       (独立)
settings      (独立)
```

## 4. 文件系统数据

### 4.1 文件格式

- **写作室**: `.md` / `.txt` 文件
- **复盘**: `YYYY-MM/YYYY-MM-DD.md`
- **Skills**: `.md` 文件（带 YAML Frontmatter）

### 4.2 Frontmatter 格式

```yaml
---
title: Skill 标题
excerpt: 摘要描述
tags: tag1, tag2, tag3
---

正文内容...
```

### 4.3 双向链接

使用 `[[页面名]]` 语法，`find_backlinks` 命令递归搜索工作区内所有 `.md` 文件中的引用。

## 5. 进度汇总逻辑

```
项目进度 = (status='done' 的子任务数 / 总子任务数) × 100

SQL (v1.2 改用 status 而非 completed):
SELECT
  COALESCE(SUM(CASE WHEN ts.status='done' THEN 1 ELSE 0 END), 0),
  COUNT(ts.id)
FROM task_subs ts
JOIN task_mains tm ON ts.main_id = tm.id
JOIN task_phases tp ON tm.phase_id = tp.id
WHERE tp.project_id = ?
```

当 `total = 0` 时，进度为 `0.0`。汇总后自动更新 `projects.progress` 字段。
