import { useState } from 'react';
import type { Countdown as CountdownT, Project } from '@/types';
import {
  getCountdowns,
  createCountdown,
  deleteCountdown,
  getProjects,
} from '@/services/tauri';
import { useAsyncData } from '@/hooks/useAsyncData';
import { useNotify } from '@/hooks/useNotify';

/** Whole days between today (local) and a YYYY-MM-DD string. */
function daysUntil(target: string): number {
  if (!target) return Number.POSITIVE_INFINITY;
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  const t = new Date(target.slice(0, 10));
  if (Number.isNaN(t.getTime())) return Number.POSITIVE_INFINITY;
  return Math.round((t.getTime() - today.getTime()) / 86_400_000);
}

/** Class modifier based on the days remaining. */
function urgencyClass(days: number): string {
  if (days < 0) return 'expired';
  if (days <= 3) return 'urgent';
  return '';
}

/**
 * Countdown widget — lists upcoming deadlines.
 * Supports optional binding to a project's due_date via `source_project_id`.
 */
export default function Countdown() {
  const { data: items, setData } = useAsyncData<CountdownT[]>(
    () => getCountdowns(),
    [],
    false,
    [],
  );
  const { data: projects } = useAsyncData<Project[]>(
    () => getProjects(),
    [],
    false,
    [],
  );
  const [newTitle, setNewTitle] = useState('');
  const [newDate, setNewDate] = useState('');
  const [newProjectId, setNewProjectId] = useState('');
  const { notify } = useNotify();

  const handleAdd = async () => {
    const title = newTitle.trim();
    if (!title || !newDate) return;
    try {
      const created = await createCountdown(title, newDate, newProjectId || undefined);
      setData((prev) => [...prev, created]);
      setNewTitle('');
      setNewDate('');
      setNewProjectId('');
    } catch (e) {
      notify(`添加失败: ${e}`);
    }
  };

  const handleDelete = async (id: string) => {
    try {
      await deleteCountdown(id);
      setData((prev) => prev.filter((c) => c.id !== id));
    } catch (e) {
      notify(`删除失败: ${e}`);
    }
  };

  /** Pick a project's due_date when the user selects the project binding. */
  const handleProjectSelect = (pid: string) => {
    setNewProjectId(pid);
    if (!pid) return;
    const proj = projects.find((p) => p.id === pid);
    if (proj?.due_date) setNewDate(proj.due_date.slice(0, 10));
  };

  return (
    <div className="dash-widget">
      <div className="dash-widget-title">
        <span>倒计时</span>
        <span style={{ fontSize: 10, opacity: 0.6 }}>{items.length}</span>
      </div>

      <div className="dash-widget-body">
        {items.length === 0 && (
          <div className="dash-card-empty">暂无倒计时</div>
        )}

        <div className="countdown-list">
          {items.map((c) => {
            const days = daysUntil(c.target_date);
            const cls = urgencyClass(days);
            return (
              <div key={c.id} className={`countdown-item ${cls}`}>
                <div className="countdown-info">
                  <div className="countdown-title">{c.title}</div>
                  <div className="countdown-date">{c.target_date.slice(0, 10)}</div>
                </div>
                <div className="countdown-days">
                  {days < 0 ? `+${Math.abs(days)}d` : `${days}d`}
                </div>
                <button
                  className="countdown-delete"
                  onClick={() => handleDelete(c.id)}
                  title="删除"
                >
                  ×
                </button>
              </div>
            );
          })}
        </div>

        <div className="countdown-add">
          <input
            placeholder="标题"
            value={newTitle}
            onChange={(e) => setNewTitle(e.target.value)}
          />
          <input
            type="date"
            value={newDate}
            onChange={(e) => setNewDate(e.target.value)}
          />
          <select value={newProjectId} onChange={(e) => handleProjectSelect(e.target.value)}>
            <option value="">不关联项目</option>
            {projects.map((p) => (
              <option key={p.id} value={p.id}>{p.title}</option>
            ))}
          </select>
          <div className="countdown-row">
            <button className="todo-add-btn" style={{ flex: 1 }} onClick={handleAdd}>
              + 添加
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}
