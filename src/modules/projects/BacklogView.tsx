import { useMemo } from 'react';
import { getGanttData } from '@/services/tauri';
import { useAsyncData } from '@/hooks/useAsyncData';
import type { TaskPhase, TaskSub, TaskStatus, Priority } from '@/types';

interface BacklogViewProps {
  projectId: string;
}

const PRIORITY_ORDER: Priority[] = ['low', 'normal', 'high', 'urgent'];
const STATUS_LABEL: Record<TaskStatus, string> = {
  todo: '待办',
  in_progress: '进行中',
  done: '已完成',
  blocked: '阻塞',
  cancelled: '已取消',
};
const PRIORITY_LABEL: Record<Priority, string> = {
  low: '低',
  normal: '普通',
  high: '高',
  urgent: '紧急',
};
const PHASE_TYPE_LABEL: Record<string, string> = {
  phase: '阶段',
  milestone: '里程碑',
  iteration: '迭代',
};

/**
 * P1-6 — Backlog view.
 * Reuses get_gantt_data (zero new IPC): flattens subtasks across the project,
 * drops done/cancelled, groups by phase and sorts each group by priority
 * (urgent first, then due date). Iteration phases are visually flagged.
 */
export default function BacklogView({ projectId }: BacklogViewProps) {
  const { data, loading } = useAsyncData(
    () => getGanttData(projectId),
    [projectId],
    true,
    { phases: [], mains: [], subs: [], relations: [] },
  );

  const groups = useMemo(() => {
    const phases: TaskPhase[] = data?.phases ?? [];
    const subs: TaskSub[] = data?.subs ?? [];
    const mains: { id: string; phase_id: string }[] = data?.mains ?? [];
    const mainToPhase = new Map<string, string>();
    mains.forEach((m) => mainToPhase.set(m.id, m.phase_id));

    const open = subs.filter((s) => s.status !== 'done' && s.status !== 'cancelled');
    const sorted = [...open].sort((a, b) => {
      const pa = PRIORITY_ORDER.indexOf(a.priority);
      const pb = PRIORITY_ORDER.indexOf(b.priority);
      if (pb !== pa) return pb - pa; // urgent first
      const da = a.due_date || '9999-12-31';
      const db = b.due_date || '9999-12-31';
      return da.localeCompare(db); // earlier due first, empty last
    });

    return phases
      .map((phase) => ({
        phase,
        items: sorted.filter((s) => mainToPhase.get(s.main_id) === phase.id),
      }))
      .filter((g) => g.items.length > 0);
  }, [data]);

  const total = groups.reduce((n, g) => n + g.items.length, 0);

  if (!projectId) {
    return (
      <div className="backlog-empty">
        📂 请先在「项目列表」选择一个项目，再查看它的 Backlog。
      </div>
    );
  }
  if (loading) {
    return <div className="backlog-loading">加载中…</div>;
  }

  return (
    <div className="backlog-view">
      <div className="backlog-head">
        <span className="backlog-title">📋 Backlog</span>
        <span className="backlog-count">
          未完成 <b>{total}</b> 项 · 按优先级排序
        </span>
      </div>

      {total === 0 ? (
        <div className="backlog-empty">🎉 没有未完成的任务，全部清空！</div>
      ) : (
        groups.map((g) => (
          <section
            key={g.phase.id}
            className={`backlog-group${g.phase.phase_type === 'iteration' ? ' group-iteration' : ''}`}
          >
            <header className="backlog-group-head">
              <span className={`phase-type-badge type-${g.phase.phase_type}`}>
                {PHASE_TYPE_LABEL[g.phase.phase_type] ?? '阶段'}
              </span>
              <span className="backlog-group-title">{g.phase.title}</span>
              <span className="backlog-group-count">{g.items.length}</span>
            </header>
            <ul className="backlog-list">
              {g.items.map((s: TaskSub) => (
                <li key={s.id} className="backlog-item">
                  <span
                    className={`bl-prio prio-${s.priority}`}
                    title={`优先级：${PRIORITY_LABEL[s.priority]}`}
                  />
                  <span className="bl-title">{s.title}</span>
                  <span className={`bl-status status-${s.status}`}>
                    {STATUS_LABEL[s.status]}
                  </span>
                  {s.assignee && <span className="bl-assignee">@{s.assignee}</span>}
                  {s.due_date && <span className="bl-due">📅 {s.due_date}</span>}
                </li>
              ))}
            </ul>
          </section>
        ))
      )}
    </div>
  );
}
