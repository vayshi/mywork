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
    } catch {
      // offline
    }
  }, [projectId]);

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

  // ── Progress aggregation ──
  function calcMainProgress(subs: TaskSub[]): string {
    if (subs.length === 0) return '-';
    const done = subs.filter((s) => s.completed).length;
    return `${done}/${subs.length}`;
  }

  return (
    <div className="view-section active">
      {/* Header */}
      <div className="project-detail-header">
        <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
          <button className="back-btn" onClick={onBack}>
            <IconBack />
          </button>
          <h2 className="detail-title">项目详情</h2>
        </div>
        <div style={{ width: 150 }}>
          <div className="num" style={{ fontSize: 12, fontFamily: 'var(--font-mono)', display: 'flex', justifyContent: 'space-between' }}>
            <span>总进度</span>
            <span>{progress.toFixed(0)}%</span>
          </div>
          <ProgressBar value={progress} height={8} />
        </div>
      </div>

      {/* Add Phase */}
      <div className="inline-add-row">
        <input
          className="inline-input"
          placeholder="新建阶段（如：1 - 项目启用）"
          value={newPhaseTitle}
          onChange={(e) => setNewPhaseTitle(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && handleAddPhase()}
        />
        <button className="btn btn-primary btn-sm" onClick={handleAddPhase}>+ 添加阶段</button>
      </div>

      {/* Task Tree */}
      <div className="task-tree">
        {phases.map((phase) => (
          <div key={phase.id} className="task-phase">
            <div className="phase-header">
              <span className="phase-title">{phase.title}</span>
              <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
                <span className="phase-progress">
                  {phase.mains.reduce((acc, m) => acc + m.subs.filter(s => s.completed).length, 0)}/
                  {phase.mains.reduce((acc, m) => acc + m.subs.length, 0)}
                </span>
                <button className="btn-icon" onClick={() => handleDeletePhase(phase.id)} title="删除阶段">✕</button>
              </div>
            </div>

            {/* Main Tasks */}
            {phase.mains.map((main) => (
              <div key={main.id} className="task-main">
                <div className="main-header">
                  <span className="main-title">{main.title}</span>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                    <span className="main-progress">{calcMainProgress(main.subs)}</span>
                    <button className="btn-icon" onClick={() => handleDeleteMain(main.id)} title="删除主任务">✕</button>
                  </div>
                </div>

                {/* Sub Tasks */}
                <div className="task-sub-list">
                  {main.subs.map((sub) => (
                    <label key={sub.id} className={`task-sub${sub.completed ? ' done' : ''}`}>
                      <input
                        type="checkbox"
                        checked={sub.completed}
                        onChange={() => handleToggleSub(sub.id)}
                      />
                      <div className="sub-info">
                        <span className="sub-title">{sub.title}</span>
                        <span className="sub-meta">
                          <span>👤 {sub.assignee || '未指派'}</span>
                          <span>📅 {sub.start_date || '—'} ~ {sub.due_date || '—'}</span>
                        </span>
                      </div>
                      <button className="btn-icon" onClick={() => handleDeleteSub(sub.id)} title="删除子任务">✕</button>
                    </label>
                  ))}

                  {/* Add Sub Task inline */}
                  <div className="inline-sub-form">
                    <input
                      className="inline-input small"
                      placeholder="子任务标题"
                      value={newSubForms[main.id]?.title || ''}
                      onChange={(e) =>
                        setNewSubForms((prev) => ({
                          ...prev,
                          [main.id]: { ...prev[main.id], title: e.target.value, assignee: prev[main.id]?.assignee || '', start: prev[main.id]?.start || '', due: prev[main.id]?.due || '' },
                        }))
                      }
                    />
                    <input
                      className="inline-input small narrow"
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
                      className="inline-input small narrow"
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
                      className="inline-input small narrow"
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
                    <button className="btn btn-primary btn-xs" onClick={() => handleAddSub(main.id)}>添加</button>
                  </div>
                </div>
              </div>
            ))}

            {/* Add Main Task inline */}
            <div className="inline-add-row" style={{ marginTop: 8, paddingLeft: 24 }}>
              <input
                className="inline-input"
                placeholder="新建主任务..."
                value={newMainTitles[phase.id] || ''}
                onChange={(e) => setNewMainTitles((prev) => ({ ...prev, [phase.id]: e.target.value }))}
                onKeyDown={(e) => e.key === 'Enter' && handleAddMain(phase.id)}
              />
              <button className="btn btn-secondary btn-sm" onClick={() => handleAddMain(phase.id)}>+ 添加</button>
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
