---
title: Fix Dashboard Project Workspace Linkage and Seed Recent Task Data
date: 2026-07-15
artifact_contract: ce-unified-plan/v1
artifact_readiness: implementation-ready
execution: code
product_contract_source: ce-plan-bootstrap
---

# Fix Dashboard Project Workspace Linkage and Seed Recent Task Data

## Goal Capsule

工作台（Dashboard）的"项目工作区"分区无法显示项目数据。根因是 `Section.tsx` 的 `handleAddCard` 硬编码 `DEFAULT_CARD_TYPE = 'todo'`，无论分区类型如何都只创建 todo 卡片。此外数据库中仅有 1 个测试项目和少量本周到期任务，工作台联动展示效果不明显。本计划修复卡片类型匹配 bug，并注入近期测试数据使工作台有完整的联动数据展示。

## Problem Frame

### 联动验证结果

代码层面的联动链路完整：

1. `ProjectsCard` → `getProjects()` 读取 projects 表 → 点击项目 → `setDashboardFocusTarget({ module: 'projects', id })` → `ProjectsModule` 的 `useEffect` 读取 target → 跳转 detail 视图 ✅
2. `WeekCalendar` → `getDashboardWeekTasks()` 查询本周 `task_subs` → 点击任务 → `setDashboardFocusTarget({ module: 'projects', id: main_id })` → 跳转 ✅

### 发现的问题

**Bug：分区卡片类型不匹配（High）**

`src/modules/dashboard/Section.tsx` 第 20 行：

```typescript
const DEFAULT_CARD_TYPE: DashboardCardType = 'todo';
```

`handleAddCard` 始终用 `todo` 类型创建卡片。当用户在"项目工作区"分区（section_type='projects'）点击"+ 卡片"时，创建的是 todo 卡片而非 projects 卡片，导致项目列表无法显示。

**数据不足（Medium）**

当前数据库状态：
- projects: 1 个（"测试", progress 13.33%）
- task_subs with due_date: 10 条，但本周（7/13-7/19）仅 2 条到期
- dashboard_sections: "待办"(todo) + "项目工作区"(projects)
- dashboard_cards: 仅 1 张（属于"待办"分区），"项目工作区"分区有 0 张卡片

## Requirements

- **R1**: 修复 `Section.tsx` 卡片类型 bug — 根据 `section.section_type` 选择默认卡片类型
- **R2**: 为"项目工作区"分区自动创建一张 projects 卡片（如果该分区下无卡片）
- **R3**: 创建 2-3 个测试项目，含阶段、任务和子任务，子任务有本周到期的 due_date
- **R4**: 验证工作台联动：ProjectsCard 显示项目列表 → 点击跳转项目详情；WeekCalendar 显示本周任务 → 点击跳转

## Key Technical Decisions

### KTD-1: 卡片类型跟随分区类型

`DEFAULT_CARD_TYPE` 改为根据 `section.section_type` 动态决定：当 section_type 为 'projects' 时创建 projects 卡片，'todo' 时创建 todo 卡片，其他类型保持 todo 作为兜底。同时 `emptyContentFor` 已支持 projects 类型（返回 `{ project_filter: { limit: 5 } }`），无需修改。

### KTD-2: 种子数据通过 Python 脚本注入

使用 Python 脚本直接操作 SQLite 数据库（应用未运行时），插入测试项目 + 阶段 + 任务 + 子任务。种子数据包含本周（7/13-7/19）到期的子任务，使 WeekCalendar 有数据展示。

## Implementation Units

### U1. 修复卡片类型匹配 Bug

**Goal**: 让"项目工作区"分区点击"+ 卡片"时创建 projects 卡片而非 todo 卡片。

**Requirements**: R1

**Dependencies**: 无

**Files**:
- Modify: `src/modules/dashboard/Section.tsx`

**Approach**:
将 `DEFAULT_CARD_TYPE` 常量改为根据 `section.section_type` 计算的函数：

```typescript
function defaultCardType(sectionType: string): DashboardCardType {
  if (sectionType === 'projects') return 'projects';
  return 'todo';
}
```

在 `handleAddCard` 中使用 `defaultCardType(section.section_type)` 替代硬编码的 `DEFAULT_CARD_TYPE`。

**Patterns to follow**: 项目现有模式 — Section.tsx 中 `emptyContentFor` 函数已按 section_type 分发。

**Test scenarios**:
- 在 section_type='projects' 的分区点击"+ 卡片" → 创建 card_type='projects' 的卡片
- 在 section_type='todo' 的分区点击"+ 卡片" → 创建 card_type='todo' 的卡片（行为不变）
- 新建的 projects 卡片应显示项目列表（调用 `getProjects()`）

**Verification**: 启动应用，在"项目工作区"分区点击"+ 卡片"，看到项目列表卡片。

### U2. 注入测试种子数据

**Goal**: 创建测试项目 + 阶段 + 任务 + 子任务，子任务有本周到期 due_date，使工作台联动有数据展示。

**Requirements**: R3

**Dependencies**: 无（可独立执行）

**Files**:
- Create: `scripts/seed_test_data.py`

**Approach**:
Python 脚本直接操作 SQLite 数据库（在应用停止时执行），插入：

1. **项目 2**： "Personal OS v2.0 迭代"（owner: Vay, due_date: 2026-09-30, progress: 25）
2. **项目 3**： "技术博客写作计划"（owner: Vay, due_date: 2026-08-31, progress: 10）

每个项目包含 2 个阶段、每阶段 2 个主任务、每主任务 2-3 个子任务。子任务的 due_date 分布在本周（7/14-7/19）和下周（7/20-7/26），使 WeekCalendar 有丰富展示。

种子数据使用 UUID 生成 ID，时间戳用 `datetime('now')` 格式。脚本幂等：先清除测试数据再插入（通过项目标题匹配）。

**Patterns to follow**: 现有 `scripts/check_db.py` 的数据库连接模式。

**Test scenarios**:
- 运行脚本后，projects 表新增 2 个项目
- task_subs 表新增约 20 个子任务，其中 5-6 个 due_date 在本周
- WeekCalendar 组件能查询到本周到期任务

**Verification**: 运行 `python scripts/seed_test_data.py`，输出插入统计。启动应用，WeekCalendar 显示本周 5+ 任务，ProjectsCard 显示 3 个项目。

### U3. 验证工作台完整联动

**Goal**: 启动应用，验证工作台 → 项目模块的完整联动链路。

**Requirements**: R2, R4

**Dependencies**: U1, U2

**Files**: 无代码修改（验证步骤）

**Approach**:
1. 停止应用 → 运行种子脚本 → 重新构建 → 启动
2. 在工作台"项目工作区"分区点击"+ 卡片" → 看到 projects 卡片显示 3 个项目
3. 点击 ProjectsCard 中的项目 → 跳转到项目详情
4. 查看 WeekCalendar → 显示本周 5+ 任务 → 点击任务 → 跳转项目详情
5. 读取日志文件确认无 error 日志

**Verification**: 工作台展示完整联动数据，日志无错误。

## Verification Contract

1. `cargo clippy --lib --all-targets -- -D warnings` 零警告（无 Rust 改动，应直接通过）
2. `npx tsc --noEmit` 零错误
3. `npx vitest run` 全部通过
4. `npm run build` 构建成功
5. 种子脚本执行成功，数据库有 3 个项目、本周 5+ 到期任务
6. 应用启动后工作台"项目工作区"分区可添加 projects 卡片并显示项目列表

## Definition of Done

- [x] Section.tsx 卡片类型跟随分区类型
- [x] 种子脚本创建测试项目和近期任务
- [x] 全部门槛验证通过
- [x] 应用启动后工作台有联动数据展示
