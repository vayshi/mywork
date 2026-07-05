import { useState, useEffect, useCallback } from 'react';
import {
  getProjectProgress,
  getPhases, createPhase, deletePhase,
  getTaskMains, createTaskMain, deleteTaskMain,
  getTaskSubs, createTaskSub, toggleTaskSub, deleteTaskSub,
} from '@/services/tauri';
import { ProgressBar } from '@/components/common';
import { IconBack } from '@/components/icons';
import type { TaskPhase, TaskMain, TaskSub } from '@/types';

interface ProjectDetailProps {
  projectId: string;
  onBack: () => void;
}

export default function ProjectDetail({ projectId, onBack }: ProjectDetailProps) {
  const [phases, setPhases] = useState<(TaskPhase & { mains: (TaskMain & { subs: TaskSub[] })[] })[]>([]);
  const [progress, setProgress] = useState(0);
  const [newPhaseTitle, setNewPhaseTitle] = useState('');
  const [newMainTitles, setNewMainTitles] = useState<Record<string, string>>({});
  const [newSubForms, setNewSubForms] = useState<Record<string, { title: string; assignee: string; start: string; due: string }>>({});
  const [expandedPhases, setExpandedPhases] = useState<Set<string>>(new Set());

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

      let mainIdx = 0;
      const enriched = phaseList.map((phase) => {
        const mains = allMains[phaseList.indexOf(phase)];
        const enrichedMains = mains.map((main) => ({
          ...main,
          subs: subMap.get(main.id) || [],
        }));
        return { ...phase, mains: enrichedMains };
      });
      setPhases(enriched);

      // Auto-expand first phase on load
      if (enriched.length > 0 && expandedPhases.size === 0) {
        setExpandedPhases(new Set([enriched[0].id]));
      }
    } catch {
      // offline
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
    } catch { /* ignore */ }
  }

  async function handleDeletePhase(id: string) {
    try {
      await deletePhase(id);
      await loadData();
    } catch { /* ignore */ }
  }

  // ── Main Task CRUD ──
  async function handleAddMain(phaseId: string) {
    const title = newMainTitles[phaseId]?.trim();
    if (!title) return;
    try {
      await createTaskMain(phaseId, title);
      setNewMainTitles((prev) => ({ ...prev, [phaseId]: '' }));
      await loadData();
    } catch { /* ignore */ }
  }

  async function handleDeleteMain(id: string) {
    try {
      await deleteTaskMain(id);
      await loadData();
    } catch { /* ignore */ }
  }

  // ── Sub Task CRUD ──
  async function handleAddSub(mainId: string) {
    const form = newSubForms[mainId];
    if (!form?.title.trim()) return;
    try {
      await createTaskSub(mainId, form.title.trim(), form.assignee, form.start, form.due);
      setNewSubForms((prev) => ({ ...prev, [mainId]: { title: '', assignee: '', start: '', due: '' } }));
      await loadData();
    } catch { /* ignore */ }
  }

  async function handleToggleSub(id: string) {
    try {
      await toggleTaskSub(id);
      await loadData();
    } catch { /* ignore */ }
  }

  async function handleDeleteSub(id: string) {
    try {
      await deleteTaskSub(id);
      await loadData();
    } catch { /* ignore */ }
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

      {/* Main Content */}
      <div className="detail-content">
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
                return (
                  <div key={phase.id} className="task-phase">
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
                        <span className="phase-title">{phase.title}</span>
                        <span className="phase-badge">
                          {stats.completed}/{stats.total}
                        </span>
                      </div>

                      <button
                        className="btn-icon"
                        onClick={() => handleDeletePhase(phase.id)}
                        title="删除阶段"
                      >
                        ✕
                      </button>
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
                                  <span className="main-title">{main.title}</span>
                                  <div className="main-actions">
                                    <span className="main-progress">{calcMainProgress(main.subs)}</span>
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
                                  {main.subs.length === 0 ? (
                                    <div className="empty-subs">
                                      <p>还没有子任务</p>
                                    </div>
                                  ) : (
                                    main.subs.map((sub) => (
                                      <label key={sub.id} className={`task-sub${sub.completed ? ' done' : ''}`}>
                                        <input
                                          type="checkbox"
                                          checked={sub.completed}
                                          onChange={() => handleToggleSub(sub.id)}
                                        />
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
                                          </div>
                                        </div>
                                        <button
                                          className="btn-icon"
                                          onClick={(e) => {
                                            e.preventDefault();
                                            handleDeleteSub(sub.id);
                                          }}
                                          title="删除子任务"
                                        >
                                          ✕
                                        </button>
                                      </label>
                                    ))
                                  )}

                                  {/* Add Sub Task Form */}
                                  <div className="add-sub-form">
                                    <input
                                      className="form-input small"
                                      placeholder="子任务标题"
                                      value={newSubForms[main.id]?.title || ''}
                                      onChange={(e) =>
                                        setNewSubForms((prev) => ({
                                          ...prev,
                                          [main.id]: { ...prev[main.id], title: e.target.value, assignee: prev[main.id]?.assignee || '', start: prev[main.id]?.start || '', due: prev[main.id]?.due || '' },
                                        }))
                                      }
                                      onKeyDown={(e) => e.key === 'Enter' && handleAddSub(main.id)}
                                    />
                                    <input
                                      className="form-input small narrow"
                                      placeholder="负责人"
                                      value={newSubForms[main.id]?.assignee || ''}
                                      onChange={(e) =>
                                        setNewSubForms((prev) => ({
                                          ...prev,
                                          [main.id]: { ...prev[main.id], title: prev[main.id]?.title || '', assignee: e.target.value, start: prev[main.id]?.start || '', due: prev[main.id]?.due || '' },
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
                                          [main.id]: { ...prev[main.id], title: prev[main.id]?.title || '', assignee: prev[main.id]?.assignee || '', start: e.target.value, due: prev[main.id]?.due || '' },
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
                                          [main.id]: { ...prev[main.id], title: prev[main.id]?.title || '', assignee: prev[main.id]?.assignee || '', start: prev[main.id]?.start || '', due: e.target.value },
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
    </div>
  );
}
