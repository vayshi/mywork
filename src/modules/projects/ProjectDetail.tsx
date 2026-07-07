import { useState, useEffect, useCallback } from 'react';
import {
  getProjectProgress,
  getPhases, createPhase, deletePhase, updatePhase,
  getTaskMains, createTaskMain, updateTaskMain, deleteTaskMain,
  getTaskSubs, createTaskSub, updateTaskSub, deleteTaskSub,
  bulkToggleTaskSubs, moveTaskSub,
  getTaskRelations, createTaskRelation, deleteTaskRelation, getFocusSeconds, getTaskActivity, getCompletionTrend,
} from '@/services/tauri';
import { ProgressBar } from '@/components/common';
import { IconBack } from '@/components/icons';
import { useNotify } from '@/hooks/useNotify';
import { parseTags, serializeTags, tagHue } from '@/utils/tags';
import type { TaskPhase, TaskMain, TaskSub, Priority, TaskStatus, TaskRelation, TaskActivity, CompletionTrendPoint } from '@/types';

// ── Status machine metadata (v1.2) ──
const STATUS_META: Record<TaskStatus, { label: string; icon: string }> = {
  todo: { label: '待办', icon: '○' },
  in_progress: { label: '进行中', icon: '◐' },
  done: { label: '已完成', icon: '●' },
  blocked: { label: '阻塞', icon: '⛔' },
  cancelled: { label: '已取消', icon: '✕' },
};
const STATUS_ORDER: TaskStatus[] = ['todo', 'in_progress', 'done', 'blocked', 'cancelled'];

const PRIORITY_META: Record<Priority, { label: string }> = {
  low: { label: '低' },
  normal: { label: '普通' },
  high: { label: '高' },
  urgent: { label: '紧急' },
};
const PRIORITY_ORDER: Priority[] = ['low', 'normal', 'high', 'urgent'];

const PHASE_TYPE_META: Record<TaskPhase['phase_type'], { label: string; icon: string }> = {
  phase: { label: '阶段', icon: '▤' },
  milestone: { label: '里程碑', icon: '🏁' },
  iteration: { label: '迭代', icon: '🔁' },
};

/** Humanize focus seconds as `Xh Ym` / `Ym`. */
function humanizeFocus(sec: number): string {
  const m = Math.round(sec / 60);
  if (m <= 0) return '0m';
  const h = Math.floor(m / 60);
  const mm = m % 60;
  return h > 0 ? `${h}h ${mm}m` : `${mm}m`;
}

/** Activity timeline field → 中文标签 (P1-4). */
const ACTIVITY_FIELD_LABEL: Record<string, string> = {
  status: '状态',
  priority: '优先级',
  assignee: '负责人',
  title: '标题',
  start_date: '开始日',
  due_date: '截止日',
  tags: '标签',
};
/** 美化活动值：状态/优先级用标签，标签做 JSON 解析，空值兜底。 */
function fmtActivityValue(field: string, value: string): string {
  if (field === 'status') return STATUS_META[value as TaskStatus]?.label || value || '(空)';
  if (field === 'priority') return PRIORITY_META[value as Priority]?.label || value || '(空)';
  if (field === 'tags') {
    const ts = parseTags(value);
    return ts.length ? ts.join(', ') : '(空)';
  }
  return value || '(空)';
}

/** 纯 SVG 柱状趋势图（P1-5）：近 30 天每日完成数，缺失日期补 0。零图表库，守红线。 */
function CompletionTrendChart({ data }: { data: CompletionTrendPoint[] }) {
  const map = new Map(data.map((d) => [d.date, d.count]));
  const days: { date: string; count: number; isToday: boolean }[] = [];
  const today = new Date();
  for (let i = 29; i >= 0; i--) {
    const d = new Date(today);
    d.setDate(today.getDate() - i);
    const key = d.toISOString().slice(0, 10);
    days.push({ date: key, count: map.get(key) || 0, isToday: i === 0 });
  }
  const total = days.reduce((s, d) => s + d.count, 0);
  const max = Math.max(1, ...days.map((d) => d.count));
  const W = 300, H = 76, pad = 6, baseY = H - 14, topY = 6;
  const barW = (W - pad * 2) / days.length;
  return (
    <div className="trend-chart">
      <div className="trend-head">
        <span className="trend-title">📈 完成趋势</span>
        <span className="trend-total">近 30 天完成 <b>{total}</b> 项</span>
      </div>
      <svg className="trend-svg" viewBox={`0 0 ${W} ${H}`} role="img" aria-label="每日完成任务数趋势">
        <line x1={pad} y1={baseY} x2={W - pad} y2={baseY} className="trend-baseline" />
        {days.map((d, i) => {
          const h = (d.count / max) * (baseY - topY);
          const x = pad + i * barW + barW * 0.2;
          const w = barW * 0.6;
          const y = baseY - h;
          return (
            <rect
              key={d.date}
              x={x}
              y={y}
              width={w}
              height={Math.max(h, d.count > 0 ? 2 : 0)}
              rx={1.5}
              className={d.isToday ? 'trend-bar today' : 'trend-bar'}
            >
              <title>{`${d.date}: 完成 ${d.count} 项`}</title>
            </rect>
          );
        })}
      </svg>
    </div>
  );
}

interface ProjectDetailProps {
  projectId: string;
  onBack: () => void;
}

export default function ProjectDetail({ projectId, onBack }: ProjectDetailProps) {
  const [phases, setPhases] = useState<(TaskPhase & { mains: (TaskMain & { subs: TaskSub[] })[] })[]>([]);
  const [progress, setProgress] = useState(0);
  const [newPhaseTitle, setNewPhaseTitle] = useState('');
  const [newMainTitles, setNewMainTitles] = useState<Record<string, string>>({});
  const [newSubForms, setNewSubForms] = useState<Record<string, { title: string; assignee: string; start: string; due: string; priority: Priority; tags?: string }>>({});
  const [expandedPhases, setExpandedPhases] = useState<Set<string>>(new Set());
  const [editingPhaseId, setEditingPhaseId] = useState<string | null>(null);
  const [phaseEditDraft, setPhaseEditDraft] = useState<{ title: string; phase_type: TaskPhase['phase_type']; target_date: string }>({ title: '', phase_type: 'phase', target_date: '' });
  const [relationsCache, setRelationsCache] = useState<Record<string, TaskRelation[]>>({});
  const [depModalSubId, setDepModalSubId] = useState<string | null>(null);
  const [subTagDrafts, setSubTagDrafts] = useState<Record<string, string>>({});
  const [selectedTags, setSelectedTags] = useState<string[]>([]);
  const [statusFilter, setStatusFilter] = useState<TaskStatus[]>([]);
  const [priorityFilter, setPriorityFilter] = useState<Priority[]>([]);
  const [assigneeFilter, setAssigneeFilter] = useState<string[]>([]);
  const [keyword, setKeyword] = useState('');
  const [sortBy, setSortBy] = useState<'none' | 'priority' | 'due' | 'status'>('none');
  const [focusMap, setFocusMap] = useState<Record<string, number>>({});
  const [activityCache, setActivityCache] = useState<Record<string, TaskActivity[]>>({});
  const [activityOpenId, setActivityOpenId] = useState<string | null>(null);
  const [trend, setTrend] = useState<CompletionTrendPoint[]>([]);
  const { notify } = useNotify();

  const loadData = useCallback(async () => {
    try {
      const pPromise = getProjectProgress(projectId);
      const phaseList = await getPhases(projectId);
      const p = await pPromise;
      setProgress(p);

      // Parallelize: fetch all mains for all phases in one batch, then all subs
      const allMains = await Promise.all(
        phaseList.map((phase) => getTaskMains(phase.id)),
      );
      const allSubs = await Promise.all(
        allMains.flat().map((main) => getTaskSubs(main.id)),
      );

      // Reconstruct the tree
      const subMap = new Map<string, typeof allSubs[number]>();
      for (const subs of allSubs) {
        for (const sub of subs) {
          const arr = subMap.get(sub.main_id) || [];
          arr.push(sub);
          subMap.set(sub.main_id, arr);
        }
      }

      const enriched = phaseList.map((phase) => {
        const mains = allMains[phaseList.indexOf(phase)];
        const enrichedMains = mains.map((main) => ({
          ...main,
          subs: subMap.get(main.id) || [],
        }));
        return { ...phase, mains: enrichedMains };
      });
      setPhases(enriched);

      // Aggregate focus seconds for every subtask (for the 🍅 badge)
      const allSubIds = enriched.flatMap((ph) => ph.mains.flatMap((m) => m.subs.map((s) => s.id)));
      getFocusSeconds(allSubIds)
        .then((rows) => {
          const map: Record<string, number> = {};
          for (const r of rows) map[r.sub_id] = r.seconds;
          setFocusMap(map);
        })
        .catch(() => {
          /* focus stats are best-effort */
        });

      // Auto-expand first phase on load
      if (enriched.length > 0 && expandedPhases.size === 0) {
        setExpandedPhases(new Set([enriched[0].id]));
      }

      // Completion trend (P1-5): daily completed-task count over the last 30 days
      getCompletionTrend(projectId, 30)
        .then(setTrend)
        .catch(() => {
          /* trend chart is best-effort */
        });
    } catch (e) {
      notify(`加载项目数据失败: ${e}`);
    }
  }, [projectId, expandedPhases.size]);

  useEffect(() => {
    loadData();
  }, [loadData]);

  // ── Phase CRUD ──
  async function handleAddPhase() {
    if (!newPhaseTitle.trim()) return;
    try {
      await createPhase(projectId, newPhaseTitle.trim());
      setNewPhaseTitle('');
      await loadData();
    } catch (e) { notify(`添加阶段失败: ${e}`); }
  }

  async function handleDeletePhase(id: string) {
    try {
      await deletePhase(id);
      await loadData();
    } catch (e) { notify(`删除阶段失败: ${e}`); }
  }

  // ── Main Task CRUD ──
  async function handleAddMain(phaseId: string) {
    const title = newMainTitles[phaseId]?.trim();
    if (!title) return;
    try {
      await createTaskMain(phaseId, title);
      setNewMainTitles((prev) => ({ ...prev, [phaseId]: '' }));
      await loadData();
    } catch (e) { notify(`添加任务失败: ${e}`); }
  }

  async function handleDeleteMain(id: string) {
    try {
      await deleteTaskMain(id);
      await loadData();
    } catch (e) { notify(`删除任务失败: ${e}`); }
  }

  // ── Sub Task CRUD ──
  async function handleAddSub(mainId: string) {
    const form = newSubForms[mainId];
    if (!form?.title.trim()) return;
    try {
      const tagsStr = form.tags?.trim()
        ? serializeTags(form.tags.split(/[,，]/))
        : '[]';
      await createTaskSub(mainId, form.title.trim(), form.assignee, form.start, form.due, form.priority || 'normal', 'todo', tagsStr);
      setNewSubForms((prev) => ({ ...prev, [mainId]: { title: '', assignee: '', start: '', due: '', priority: 'normal', tags: '' } }));
      await loadData();
    } catch (e) { notify(`添加子任务失败: ${e}`); }
  }

  async function handleDeleteSub(id: string) {
    try {
      await deleteTaskSub(id);
      await loadData();
    } catch (e) { notify(`删除子任务失败: ${e}`); }
  }

  async function handleBulkToggle(mainId: string, completed: boolean) {
    try {
      await bulkToggleTaskSubs(mainId, completed);
      await loadData();
    } catch (e) { notify(`批量操作失败: ${e}`); }
  }

  async function handleMoveSub(id: string, direction: 'up' | 'down') {
    try {
      await moveTaskSub(id, direction);
      await loadData();
    } catch (e) { notify(`移动任务失败: ${e}`); }
  }

  // ── Sub task tags (P1-1) ──
  async function handleUpdateSubTags(sub: TaskSub, tags: string[]) {
    try {
      await updateTaskSub(sub.id, sub.title, sub.assignee, sub.start_date, sub.due_date, sub.priority, sub.status, serializeTags(tags));
      await loadData();
    } catch (e) { notify(`更新标签失败: ${e}`); }
  }
  async function handleAddSubTag(sub: TaskSub) {
    const draft = (subTagDrafts[sub.id] || '').trim();
    if (!draft) return;
    const cur = parseTags(sub.tags);
    if (cur.includes(draft)) {
      setSubTagDrafts((p) => ({ ...p, [sub.id]: '' }));
      return;
    }
    await handleUpdateSubTags(sub, [...cur, draft]);
    setSubTagDrafts((p) => ({ ...p, [sub.id]: '' }));
  }
  function handleRemoveSubTag(sub: TaskSub, tag: string) {
    handleUpdateSubTags(sub, parseTags(sub.tags).filter((t) => t !== tag));
  }
  function toggleTagFilter(tag: string) {
    setSelectedTags((prev) => (prev.includes(tag) ? prev.filter((t) => t !== tag) : [...prev, tag]));
  }
  function toggleStatusFilter(s: TaskStatus) {
    setStatusFilter((prev) => (prev.includes(s) ? prev.filter((x) => x !== s) : [...prev, s]));
  }
  function togglePriorityFilter(p: Priority) {
    setPriorityFilter((prev) => (prev.includes(p) ? prev.filter((x) => x !== p) : [...prev, p]));
  }
  function toggleAssigneeFilter(a: string) {
    setAssigneeFilter((prev) => (prev.includes(a) ? prev.filter((x) => x !== a) : [...prev, a]));
  }
  function clearAllFilters() {
    setSelectedTags([]);
    setStatusFilter([]);
    setPriorityFilter([]);
    setAssigneeFilter([]);
    setKeyword('');
    setSortBy('none');
  }
  async function handleToggleActivity(subId: string) {
    if (activityOpenId === subId) {
      setActivityOpenId(null);
      return;
    }
    setActivityOpenId(subId);
    if (!activityCache[subId]) {
      try {
        const acts = await getTaskActivity(subId);
        setActivityCache((prev) => ({ ...prev, [subId]: acts }));
      } catch (e) {
        notify(`加载变更历史失败: ${e}`);
      }
    }
  }

  // ── Phase edit (milestone / target date) ──
  function startEditPhase(phase: TaskPhase) {
    setEditingPhaseId(phase.id);
    setPhaseEditDraft({ title: phase.title, phase_type: phase.phase_type, target_date: phase.target_date });
  }
  async function commitPhaseEdit(phaseId: string) {
    try {
      await updatePhase(phaseId, phaseEditDraft.title.trim() || '未命名阶段', phaseEditDraft.target_date || undefined, phaseEditDraft.phase_type);
      setEditingPhaseId(null);
      await loadData();
    } catch (e) { notify(`更新阶段失败: ${e}`); }
  }

  // ── Task main priority / status ──
  async function handleCycleMainPriority(main: TaskMain) {
    const idx = PRIORITY_ORDER.indexOf(main.priority);
    const next = PRIORITY_ORDER[(idx + 1) % PRIORITY_ORDER.length];
    try {
      await updateTaskMain(main.id, main.title, main.status, next);
      await loadData();
    } catch (e) { notify(`更新优先级失败: ${e}`); }
  }
  async function handleUpdateMainStatus(main: TaskMain, status: TaskMain['status']) {
    try {
      await updateTaskMain(main.id, main.title, status, main.priority);
      await loadData();
    } catch (e) { notify(`更新状态失败: ${e}`); }
  }

  // ── Sub task priority / status ──
  async function handleUpdateSubStatus(sub: TaskSub, status: TaskStatus) {
    try {
      await updateTaskSub(sub.id, sub.title, sub.assignee, sub.start_date, sub.due_date, sub.priority, status, sub.tags);
      await loadData();
    } catch (e) { notify(`更新状态失败: ${e}`); }
  }
  async function handleCycleSubPriority(sub: TaskSub) {
    const idx = PRIORITY_ORDER.indexOf(sub.priority);
    const next = PRIORITY_ORDER[(idx + 1) % PRIORITY_ORDER.length];
    try {
      await updateTaskSub(sub.id, sub.title, sub.assignee, sub.start_date, sub.due_date, next, sub.status, sub.tags);
      await loadData();
    } catch (e) { notify(`更新优先级失败: ${e}`); }
  }

  // ── Dependencies ──
  async function openDepModal(subId: string) {
    setDepModalSubId(subId);
    try {
      const rels = await getTaskRelations(subId);
      setRelationsCache((prev) => ({ ...prev, [subId]: rels }));
    } catch (e) { notify(`加载依赖失败: ${e}`); }
  }
  function closeDepModal() { setDepModalSubId(null); }
  async function handleAddRelation(fromId: string, toId: string, relationType: TaskRelation['relation_type']) {
    try {
      await createTaskRelation(fromId, toId, relationType);
      const rels = await getTaskRelations(fromId);
      setRelationsCache((prev) => ({ ...prev, [fromId]: rels }));
    } catch (e) { notify(`添加依赖失败: ${e}`); }
  }
  async function handleDeleteRelation(fromId: string, relId: string) {
    try {
      await deleteTaskRelation(relId);
      const rels = await getTaskRelations(fromId);
      setRelationsCache((prev) => ({ ...prev, [fromId]: rels }));
    } catch (e) { notify(`删除依赖失败: ${e}`); }
  }

  // ── Toggle phase expansion ──
  function togglePhaseExpanded(phaseId: string) {
    setExpandedPhases((prev) => {
      const next = new Set(prev);
      if (next.has(phaseId)) {
        next.delete(phaseId);
      } else {
        next.add(phaseId);
      }
      return next;
    });
  }

  // ── Progress aggregation ──
  function calcMainProgress(subs: TaskSub[]): string {
    if (subs.length === 0) return '-';
    const done = subs.filter((s) => s.completed).length;
    return `${done}/${subs.length}`;
  }

  // Calculate phase statistics
  function getPhaseStats(phase: TaskPhase & { mains: (TaskMain & { subs: TaskSub[] })[] }) {
    const totalSubs = phase.mains.reduce((acc, m) => acc + m.subs.length, 0);
    const completedSubs = phase.mains.reduce((acc, m) => acc + m.subs.filter(s => s.completed).length, 0);
    return { total: totalSubs, completed: completedSubs };
  }

  // Flatten all subs for dependency picker + title lookup
  const allSubs = phases.flatMap((p) => p.mains.flatMap((m) => m.subs));
  const subTitleMap = new Map(allSubs.map((s) => [s.id, s.title]));
  const allTags = Array.from(new Set(allSubs.flatMap((s) => parseTags(s.tags)))).sort((a, b) => a.localeCompare(b));
  const allAssignees = Array.from(new Set(allSubs.map((s) => s.assignee).filter((a): a is string => !!a && a.trim() !== ''))).sort((a, b) => a.localeCompare(b));
  const activeFilterCount = selectedTags.length + statusFilter.length + priorityFilter.length + assigneeFilter.length + (keyword.trim() ? 1 : 0);

  return (
    <div className="view-section active">
      {/* Header */}
      <div className="detail-header">
        <div className="detail-header-left">
          <button className="back-btn" onClick={onBack} title="返回项目列表">
            <IconBack />
          </button>
          <div className="detail-header-info">
            <h2 className="detail-title">项目详情</h2>
            <p className="detail-subtitle">管理项目的阶段、任务和进度</p>
          </div>
        </div>

        {/* Progress Panel */}
        <div className="detail-progress-panel">
          <div className="progress-stat">
            <span className="stat-label">总进度</span>
            <span className="stat-value">{progress.toFixed(0)}%</span>
          </div>
          <ProgressBar value={progress} height={6} />
        </div>
      </div>

      {/* Completion trend (P1-5) */}
      <CompletionTrendChart data={trend} />

      {/* Main Content */}
      <div className="detail-content">
        {/* Filter / sort bar (P1-3) */}
        <div className="filter-bar">
          <div className="filter-bar-row">
            <div className="filter-search">
              <span className="filter-search-icon">🔍</span>
              <input
                className="form-input filter-search-input"
                placeholder="搜索子任务 / 负责人 / 标签…"
                value={keyword}
                onChange={(e) => setKeyword(e.target.value)}
              />
              {keyword && (
                <button type="button" className="filter-search-clear" onClick={() => setKeyword('')} title="清除搜索">×</button>
              )}
            </div>
            <div className="filter-sort">
              <label className="filter-sort-label">排序</label>
              <select
                className="form-input small narrow filter-sort-select"
                value={sortBy}
                onChange={(e) => setSortBy(e.target.value as 'none' | 'priority' | 'due' | 'status')}
              >
                <option value="none">默认</option>
                <option value="priority">优先级</option>
                <option value="due">截止日</option>
                <option value="status">状态</option>
              </select>
            </div>
            {activeFilterCount > 0 && (
              <button type="button" className="filter-clear-all" onClick={clearAllFilters}>
                清除全部 ({activeFilterCount})
              </button>
            )}
          </div>

          {allTags.length > 0 && (
            <div className="filter-group">
              <span className="filter-group-label">标签</span>
              {allTags.map((tag) => (
                <button
                  key={tag}
                  type="button"
                  className={`filter-chip tag${selectedTags.includes(tag) ? ' active' : ''}`}
                  style={{ ['--tag-h' as string]: tagHue(tag) } as React.CSSProperties}
                  onClick={() => toggleTagFilter(tag)}
                >
                  {tag}
                </button>
              ))}
            </div>
          )}

          <div className="filter-group">
            <span className="filter-group-label">状态</span>
            {STATUS_ORDER.map((s) => (
              <button
                key={s}
                type="button"
                className={`filter-chip status status-${s}${statusFilter.includes(s) ? ' active' : ''}`}
                onClick={() => toggleStatusFilter(s)}
              >
                {STATUS_META[s].icon} {STATUS_META[s].label}
              </button>
            ))}
          </div>

          <div className="filter-group">
            <span className="filter-group-label">优先级</span>
            {PRIORITY_ORDER.map((p) => (
              <button
                key={p}
                type="button"
                className={`filter-chip priority prio-${p}${priorityFilter.includes(p) ? ' active' : ''}`}
                onClick={() => togglePriorityFilter(p)}
              >
                {PRIORITY_META[p].label}
              </button>
            ))}
          </div>

          {allAssignees.length > 0 && (
            <div className="filter-group">
              <span className="filter-group-label">负责人</span>
              {allAssignees.map((a) => (
                <button
                  key={a}
                  type="button"
                  className={`filter-chip assignee${assigneeFilter.includes(a) ? ' active' : ''}`}
                  onClick={() => toggleAssigneeFilter(a)}
                >
                  👤 {a}
                </button>
              ))}
            </div>
          )}
        </div>

        {/* Left: Task Tree */}
        <div className="detail-main">
          {/* Add Phase Section */}
          <div className="add-phase-section">
            <h3 className="section-title">添加阶段</h3>
            <div className="add-phase-form">
              <input
                className="form-input"
                placeholder="输入阶段名称（如：第一阶段 - 需求分析）"
                value={newPhaseTitle}
                onChange={(e) => setNewPhaseTitle(e.target.value)}
                onKeyDown={(e) => e.key === 'Enter' && handleAddPhase()}
              />
              <button className="btn btn-primary btn-sm" onClick={handleAddPhase}>
                + 添加阶段
              </button>
            </div>
          </div>

          {/* Task Tree */}
          <div className="task-tree">
            {phases.length === 0 ? (
              <div className="empty-phases">
                <p>还没有阶段，请先添加一个阶段来开始管理任务</p>
              </div>
            ) : (
              phases.map((phase) => {
                const isExpanded = expandedPhases.has(phase.id);
                const stats = getPhaseStats(phase);
                const phasePct = stats.total === 0 ? 0 : (stats.completed / stats.total) * 100;
                return (
                  <div key={phase.id} className={`task-phase${phase.phase_type === 'iteration' ? ' phase-iteration' : ''}`}>
                    {/* Phase Header */}
                    <div className="phase-header-bar">
                      <button
                        className="phase-toggle"
                        onClick={() => togglePhaseExpanded(phase.id)}
                        title={isExpanded ? '收起' : '展开'}
                      >
                        <span className={`toggle-icon ${isExpanded ? 'expanded' : ''}`}>▶</span>
                      </button>

                      <div className="phase-header-info">
                        {editingPhaseId === phase.id ? (
                          <div className="phase-edit-inline">
                            <input
                              className="form-input small"
                              value={phaseEditDraft.title}
                              onChange={(e) => setPhaseEditDraft((d) => ({ ...d, title: e.target.value }))}
                              onKeyDown={(e) => e.key === 'Enter' && commitPhaseEdit(phase.id)}
                              autoFocus
                            />
                            <select
                              className="form-input small narrow"
                              value={phaseEditDraft.phase_type}
                              onChange={(e) => setPhaseEditDraft((d) => ({ ...d, phase_type: e.target.value as TaskPhase['phase_type'] }))}
                            >
                              <option value="phase">阶段</option>
                              <option value="milestone">里程碑</option>
                              <option value="iteration">迭代</option>
                            </select>
                            <input
                              type="date"
                              className="form-input small narrow"
                              value={phaseEditDraft.target_date}
                              onChange={(e) => setPhaseEditDraft((d) => ({ ...d, target_date: e.target.value }))}
                            />
                            <button className="btn btn-xs btn-primary" onClick={() => commitPhaseEdit(phase.id)}>保存</button>
                            <button className="btn btn-xs btn-secondary" onClick={() => setEditingPhaseId(null)}>取消</button>
                          </div>
                        ) : (
                          <>
                            <span className={`phase-type-badge type-${phase.phase_type}`}>
                              {PHASE_TYPE_META[phase.phase_type].icon} {PHASE_TYPE_META[phase.phase_type].label}
                            </span>
                            <span className="phase-title">{phase.title}</span>
                            {phase.target_date && (
                              <span className="phase-target-date">📅 {phase.target_date}</span>
                            )}
                            <span className="phase-badge">
                              {stats.completed}/{stats.total}
                            </span>
                            {stats.total > 0 && (
                              <div className="phase-mini-progress" title={`${phasePct.toFixed(0)}%`}>
                                <div
                                  className="phase-mini-fill"
                                  style={{ width: `${phasePct}%` }}
                                />
                              </div>
                            )}
                          </>
                        )}
                      </div>

                      <div className="phase-header-actions">
                        <button
                          className="btn-icon"
                          onClick={() => startEditPhase(phase)}
                          title="编辑阶段（类型 / 目标日期）"
                        >
                          ✎
                        </button>
                        <button
                          className="btn-icon"
                          onClick={() => handleDeletePhase(phase.id)}
                          title="删除阶段"
                        >
                          ✕
                        </button>
                      </div>
                    </div>

                    {/* Phase Content */}
                    {isExpanded && (
                      <div className="phase-content">
                        {/* Main Tasks */}
                        <div className="main-tasks-list">
                          {phase.mains.length === 0 ? (
                            <div className="empty-mains">
                              <p>此阶段还没有主任务</p>
                            </div>
                          ) : (
                            phase.mains.map((main) => (
                              <div key={main.id} className="task-main">
                                <div className="main-header">
                                  <div className="main-title-row">
                                    <button
                                      className={`priority-dot ${main.priority}`}
                                      title={`优先级：${PRIORITY_META[main.priority].label}（点击切换）`}
                                      onClick={() => handleCycleMainPriority(main)}
                                    />
                                    <span className="main-title">{main.title}</span>
                                    <select
                                      className={`status-select status-${main.status}`}
                                      value={main.status}
                                      onChange={(e) => handleUpdateMainStatus(main, e.target.value as TaskMain['status'])}
                                      title="主任务状态"
                                    >
                                      <option value="pending">待办</option>
                                      <option value="in_progress">进行中</option>
                                      <option value="completed">已完成</option>
                                    </select>
                                  </div>
                                  <div className="main-actions">
                                    <span className="main-progress">{calcMainProgress(main.subs)}</span>
                                    {main.subs.length > 0 && (
                                      <div className="bulk-actions">
                                        <button
                                          className="btn btn-xs btn-secondary"
                                          onClick={() => handleBulkToggle(main.id, true)}
                                          title="全部完成"
                                        >
                                          ✓ 全部完成
                                        </button>
                                        <button
                                          className="btn btn-xs btn-secondary"
                                          onClick={() => handleBulkToggle(main.id, false)}
                                          title="全部取消"
                                        >
                                          ○ 全部取消
                                        </button>
                                      </div>
                                    )}
                                    <button
                                      className="btn-icon"
                                      onClick={() => handleDeleteMain(main.id)}
                                      title="删除主任务"
                                    >
                                      ✕
                                    </button>
                                  </div>
                                </div>

                                {/* Sub Tasks */}
                                <div className="task-sub-list">
                                  {(() => {
                                    const kw = keyword.trim().toLowerCase();
                                    const visibleSubs = main.subs
                                      .filter((sub) => {
                                        if (statusFilter.length && !statusFilter.includes(sub.status)) return false;
                                        if (priorityFilter.length && !priorityFilter.includes(sub.priority)) return false;
                                        if (assigneeFilter.length && !assigneeFilter.includes(sub.assignee)) return false;
                                        if (selectedTags.length && !parseTags(sub.tags).some((t) => selectedTags.includes(t))) return false;
                                        if (kw) {
                                          const hay = `${sub.title} ${sub.assignee} ${parseTags(sub.tags).join(' ')}`.toLowerCase();
                                          if (!hay.includes(kw)) return false;
                                        }
                                        return true;
                                      })
                                      .sort((a, b) => {
                                        if (sortBy === 'priority') return PRIORITY_ORDER.indexOf(b.priority) - PRIORITY_ORDER.indexOf(a.priority);
                                        if (sortBy === 'due') return (a.due_date || '9999-12-31').localeCompare(b.due_date || '9999-12-31');
                                        if (sortBy === 'status') return STATUS_ORDER.indexOf(a.status) - STATUS_ORDER.indexOf(b.status);
                                        return 0;
                                      });
                                    const filtered = activeFilterCount > 0;
                                    return visibleSubs.length === 0 ? (
                                      <div className="empty-subs">
                                        <p>{filtered ? '没有匹配筛选条件的子任务' : '还没有子任务'}</p>
                                      </div>
                                    ) : (
                                      visibleSubs.map((sub) => {
                                      const rels = relationsCache[sub.id] || [];
                                      return (
                                      <div key={sub.id} className="task-sub-wrap">
                                      <div
                                        className={`task-sub status-row status-${sub.status}${sub.status === 'done' ? ' done' : ''}${sub.status === 'cancelled' ? ' cancelled' : ''}`}
                                      >
                                        <button
                                          className={`priority-dot ${sub.priority}`}
                                          title={`优先级：${PRIORITY_META[sub.priority].label}（点击切换）`}
                                          onClick={() => handleCycleSubPriority(sub)}
                                        />
                                        <select
                                          className={`status-select sub-status status-${sub.status}`}
                                          value={sub.status}
                                          onChange={(e) => handleUpdateSubStatus(sub, e.target.value as TaskStatus)}
                                          title="子任务状态"
                                        >
                                          {STATUS_ORDER.map((s) => (
                                            <option key={s} value={s}>
                                              {STATUS_META[s].icon} {STATUS_META[s].label}
                                            </option>
                                          ))}
                                        </select>
                                        <div className="sub-info">
                                          <span className="sub-title">{sub.title}</span>
                                          <div className="sub-meta">
                                            {sub.assignee && (
                                              <span className="meta-item">
                                                <span className="meta-icon">👤</span>
                                                {sub.assignee}
                                              </span>
                                            )}
                                            {(sub.start_date || sub.due_date) && (
                                              <span className="meta-item">
                                                <span className="meta-icon">📅</span>
                                                {sub.start_date || '—'} ~ {sub.due_date || '—'}
                                              </span>
                                            )}
                                            {(focusMap[sub.id] ?? 0) > 0 && (
                                              <span className="meta-item" title="累计专注时长">
                                                <span className="meta-icon">🍅</span>
                                                {humanizeFocus(focusMap[sub.id])}
                                              </span>
                                            )}
                                            {rels.length > 0 && (
                                              <span className="dep-badges">
                                                {rels.map((r) => (
                                                  <span
                                                    key={r.id}
                                                    className={`dep-badge rel-${r.relation_type}`}
                                                    title={r.relation_type}
                                                  >
                                                    {r.relation_type === 'blocks' ? '⛓ 阻塞' : r.relation_type === 'blocked_by' ? '🔒 被阻塞' : '🔗 关联'}
                                                    {subTitleMap.get(r.to_id) ? ` · ${subTitleMap.get(r.to_id)}` : ''}
                                                  </span>
                                                ))}
                                              </span>
                                            )}
                                          </div>
                                          <div className="sub-tags">
                                            {parseTags(sub.tags).map((tag) => (
                                              <span
                                                key={tag}
                                                className="tag tag-colored"
                                                style={{ ['--tag-h' as string]: tagHue(tag) } as React.CSSProperties}
                                              >
                                                {tag}
                                                <button
                                                  type="button"
                                                  className="tag-remove"
                                                  onClick={() => handleRemoveSubTag(sub, tag)}
                                                  title="移除标签"
                                                >×</button>
                                              </span>
                                            ))}
                                            <input
                                              className="tag-input"
                                              placeholder="+ 标签"
                                              value={subTagDrafts[sub.id] || ''}
                                              onChange={(e) => setSubTagDrafts((p) => ({ ...p, [sub.id]: e.target.value }))}
                                              onKeyDown={(e) => {
                                                if (e.key === 'Enter') { e.preventDefault(); handleAddSubTag(sub); }
                                              }}
                                            />
                                          </div>
                                        </div>
                                        <button
                                          className="btn-icon dep-btn"
                                          onClick={() => openDepModal(sub.id)}
                                          title="依赖关系"
                                        >
                                          🔗
                                        </button>
                                        <button
                                          className="btn-icon"
                                          onClick={() => handleToggleActivity(sub.id)}
                                          title="变更历史"
                                          style={activityOpenId === sub.id ? { color: 'var(--accent)' } : undefined}
                                        >
                                          🕓
                                        </button>
                                        <button
                                          className="btn-icon"
                                          onClick={() => handleDeleteSub(sub.id)}
                                          title="删除子任务"
                                        >
                                          ✕
                                        </button>
                                        <div className="sub-reorder">
                                          <button
                                            className="btn-icon"
                                            onClick={() => handleMoveSub(sub.id, 'up')}
                                            title="上移"
                                          >
                                            ↑
                                          </button>
                                          <button
                                            className="btn-icon"
                                            onClick={() => handleMoveSub(sub.id, 'down')}
                                            title="下移"
                                          >
                                            ↓
                                          </button>
                                        </div>
                                      </div>
                                      {activityOpenId === sub.id && (() => {
                                        const acts = activityCache[sub.id] || [];
                                        return (
                                          <div className="activity-panel">
                                            <div className="activity-head">🕓 变更时间线</div>
                                            {acts.length === 0 ? (
                                              <div className="activity-empty">暂无变更记录</div>
                                            ) : (
                                              <ul className="activity-list">
                                                {acts.map((a) => (
                                                  <li key={a.id} className="activity-item">
                                                    <span className="activity-date">{a.changed_at}</span>
                                                    <span className="activity-field">{ACTIVITY_FIELD_LABEL[a.field] || a.field}</span>
                                                    <span className="activity-change">
                                                      {fmtActivityValue(a.field, a.old_value)}
                                                      <span className="activity-arrow">→</span>
                                                      {fmtActivityValue(a.field, a.new_value)}
                                                    </span>
                                                  </li>
                                                ))}
                                              </ul>
                                            )}
                                          </div>
                                        );
                                      })()}
                                      </div>
                                      );
                                    })
                                  );
                                  })()}

                                  {/* Add Sub Task Form */}
                                  <div className="add-sub-form">
                                    <input
                                      className="form-input small"
                                      placeholder="子任务标题"
                                      value={newSubForms[main.id]?.title || ''}
                                      onChange={(e) =>
                                        setNewSubForms((prev) => ({
                                          ...prev,
                                          [main.id]: { title: e.target.value, assignee: prev[main.id]?.assignee || '', start: prev[main.id]?.start || '', due: prev[main.id]?.due || '', priority: prev[main.id]?.priority || 'normal' },
                                        }))
                                      }
                                      onKeyDown={(e) => e.key === 'Enter' && handleAddSub(main.id)}
                                    />
                                    <select
                                      className="form-input small narrow"
                                      value={newSubForms[main.id]?.priority || 'normal'}
                                      onChange={(e) =>
                                        setNewSubForms((prev) => ({
                                          ...prev,
                                          [main.id]: { title: prev[main.id]?.title || '', assignee: prev[main.id]?.assignee || '', start: prev[main.id]?.start || '', due: prev[main.id]?.due || '', priority: e.target.value as Priority },
                                        }))
                                      }
                                      title="优先级"
                                    >
                                      <option value="low">低</option>
                                      <option value="normal">普通</option>
                                      <option value="high">高</option>
                                      <option value="urgent">紧急</option>
                                    </select>
                                    <input
                                      className="form-input small narrow"
                                      placeholder="负责人"
                                      value={newSubForms[main.id]?.assignee || ''}
                                      onChange={(e) =>
                                        setNewSubForms((prev) => ({
                                          ...prev,
                                          [main.id]: { title: prev[main.id]?.title || '', assignee: e.target.value, start: prev[main.id]?.start || '', due: prev[main.id]?.due || '', priority: prev[main.id]?.priority || 'normal' },
                                        }))
                                      }
                                    />
                                    <input
                                      className="form-input small narrow"
                                      placeholder="起"
                                      type="date"
                                      value={newSubForms[main.id]?.start || ''}
                                      onChange={(e) =>
                                        setNewSubForms((prev) => ({
                                          ...prev,
                                          [main.id]: { title: prev[main.id]?.title || '', assignee: prev[main.id]?.assignee || '', start: e.target.value, due: prev[main.id]?.due || '', priority: prev[main.id]?.priority || 'normal' },
                                        }))
                                      }
                                    />
                                    <input
                                      className="form-input small narrow"
                                      placeholder="止"
                                      type="date"
                                      value={newSubForms[main.id]?.due || ''}
                                      onChange={(e) =>
                                        setNewSubForms((prev) => ({
                                          ...prev,
                                          [main.id]: { title: prev[main.id]?.title || '', assignee: prev[main.id]?.assignee || '', start: prev[main.id]?.start || '', due: e.target.value, priority: prev[main.id]?.priority || 'normal' },
                                        }))
                                      }
                                    />
                                    <input
                                      className="form-input small narrow"
                                      placeholder="标签(逗号分隔)"
                                      value={newSubForms[main.id]?.tags || ''}
                                      onChange={(e) =>
                                        setNewSubForms((prev) => ({
                                          ...prev,
                                          [main.id]: { title: prev[main.id]?.title || '', assignee: prev[main.id]?.assignee || '', start: prev[main.id]?.start || '', due: prev[main.id]?.due || '', priority: prev[main.id]?.priority || 'normal', tags: e.target.value },
                                        }))
                                      }
                                    />
                                    <button className="btn btn-primary btn-xs" onClick={() => handleAddSub(main.id)}>
                                      添加
                                    </button>
                                  </div>
                                </div>
                              </div>
                            ))
                          )}

                          {/* Add Main Task Form */}
                          <div className="add-main-form">
                            <input
                              className="form-input"
                              placeholder="+ 新建主任务..."
                              value={newMainTitles[phase.id] || ''}
                              onChange={(e) => setNewMainTitles((prev) => ({ ...prev, [phase.id]: e.target.value }))}
                              onKeyDown={(e) => e.key === 'Enter' && handleAddMain(phase.id)}
                            />
                            <button className="btn btn-secondary btn-sm" onClick={() => handleAddMain(phase.id)}>
                              添加
                            </button>
                          </div>
                        </div>
                      </div>
                    )}
                  </div>
                );
              })
            )}
          </div>
        </div>

        {/* Right: Sidebar */}
        <div className="detail-sidebar">
          <div className="sidebar-panel">
            <h4 className="sidebar-title">统计信息</h4>
            <div className="stat-row">
              <span className="stat-name">总阶段数</span>
              <span className="stat-num">{phases.length}</span>
            </div>
            <div className="stat-row">
              <span className="stat-name">总主任务数</span>
              <span className="stat-num">{phases.reduce((acc, p) => acc + p.mains.length, 0)}</span>
            </div>
            <div className="stat-row">
              <span className="stat-name">总子任务数</span>
              <span className="stat-num">{phases.reduce((acc, p) => acc + p.mains.reduce((m, main) => m + main.subs.length, 0), 0)}</span>
            </div>
            <div className="stat-row">
              <span className="stat-name">已完成</span>
              <span className="stat-num">{phases.reduce((acc, p) => acc + p.mains.reduce((m, main) => m + main.subs.filter(s => s.completed).length, 0), 0)}</span>
            </div>
          </div>

          <div className="sidebar-panel">
            <h4 className="sidebar-title">阶段进度</h4>
            <div className="phase-progress-list">
              {phases.map((phase) => {
                const stats = getPhaseStats(phase);
                const phasePercent = stats.total === 0 ? 0 : (stats.completed / stats.total) * 100;
                return (
                  <div key={phase.id} className="phase-progress-item">
                    <div className="phase-progress-header">
                      <span className="phase-name">{phase.title}</span>
                      <span className="phase-percent">{phasePercent.toFixed(0)}%</span>
                    </div>
                    <ProgressBar value={phasePercent} height={4} />
                  </div>
                );
              })}
            </div>
          </div>
        </div>
      </div>

      {depModalSubId && (
        <DependencyModal
          allSubs={allSubs}
          currentSubId={depModalSubId}
          relations={relationsCache[depModalSubId] || []}
          onAdd={handleAddRelation}
          onDelete={handleDeleteRelation}
          onClose={closeDepModal}
        />
      )}
    </div>
  );
}

// ── Dependency Editor Modal ────────────────────────────
function DependencyModal({
  allSubs,
  currentSubId,
  relations,
  onAdd,
  onDelete,
  onClose,
}: {
  allSubs: TaskSub[];
  currentSubId: string;
  relations: TaskRelation[];
  onAdd: (fromId: string, toId: string, type: TaskRelation['relation_type']) => void;
  onDelete: (fromId: string, relId: string) => void;
  onClose: () => void;
}) {
  const [targetId, setTargetId] = useState('');
  const [relType, setRelType] = useState<TaskRelation['relation_type']>('blocks');
  const titleMap = new Map(allSubs.map((s) => [s.id, s.title]));
  const current = titleMap.get(currentSubId) || '当前任务';
  const candidates = allSubs.filter((s) => s.id !== currentSubId);

  return (
    <div className="modal-overlay" onClick={onClose}>
      <div className="modal-card dep-modal" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h3>依赖关系 · {current}</h3>
          <button className="btn-icon" onClick={onClose} title="关闭">✕</button>
        </div>
        <div className="modal-body">
          <h4 className="dep-section-title">当前依赖</h4>
          {relations.length === 0 ? (
            <p className="dep-empty">暂无依赖关系</p>
          ) : (
            <ul className="dep-list">
              {relations.map((r) => (
                <li key={r.id} className={`dep-item rel-${r.relation_type}`}>
                  <span className="dep-item-label">
                    {r.relation_type === 'blocks' ? '⛓ 阻塞' : r.relation_type === 'blocked_by' ? '🔒 被阻塞' : '🔗 关联'}
                    {' '}{titleMap.get(r.to_id) || r.to_id}
                  </span>
                  <button className="btn-icon" onClick={() => onDelete(currentSubId, r.id)} title="删除依赖">✕</button>
                </li>
              ))}
            </ul>
          )}

          <h4 className="dep-section-title">添加依赖</h4>
          <div className="dep-add-form">
            <select
              className="form-input"
              value={relType}
              onChange={(e) => setRelType(e.target.value as TaskRelation['relation_type'])}
            >
              <option value="blocks">阻塞（此任务阻塞对方）</option>
              <option value="blocked_by">被阻塞（依赖对方完成）</option>
              <option value="relates_to">关联</option>
            </select>
            <select
              className="form-input"
              value={targetId}
              onChange={(e) => setTargetId(e.target.value)}
            >
              <option value="">选择目标子任务…</option>
              {candidates.map((s) => (
                <option key={s.id} value={s.id}>{s.title}</option>
              ))}
            </select>
            <button
              className="btn btn-primary btn-sm"
              disabled={!targetId}
              onClick={() => { if (targetId) { onAdd(currentSubId, targetId, relType); setTargetId(''); } }}
            >
              添加
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
