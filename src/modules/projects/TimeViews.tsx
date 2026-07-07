import { useState, useEffect } from 'react';
import { getProjects, getPhases, getTaskMains, getTaskSubs } from '@/services/tauri';
import { useNotify } from '@/hooks/useNotify';
import type { TaskSub, TaskStatus } from '@/types';

interface TimeViewsProps {
  view: 'today' | 'overdue';
}

const STATUS_FILTERS: { id: 'all' | TaskStatus; label: string }[] = [
  { id: 'all', label: '全部' },
  { id: 'todo', label: '待办' },
  { id: 'in_progress', label: '进行中' },
  { id: 'blocked', label: '阻塞' },
];

const STATUS_LABEL: Record<TaskStatus, string> = {
  todo: '待办',
  in_progress: '进行中',
  done: '已完成',
  blocked: '阻塞',
  cancelled: '已取消',
};

export default function TimeViews({ view }: TimeViewsProps) {
  const [items, setItems] = useState<(TaskSub & { projectTitle?: string })[]>([]);
  const [statusFilter, setStatusFilter] = useState<'all' | TaskStatus>('all');
  const { notify } = useNotify();

  useEffect(() => {
    setStatusFilter('all');
    loadData();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [view]);

  async function loadData() {
    const todayStr = new Date().toISOString().slice(0, 10);
    const all: (TaskSub & { projectTitle?: string })[] = [];

    try {
      const projects = await getProjects();

      for (const project of projects) {
        const phases = await getPhases(project.id);
        for (const phase of phases) {
          const mains = await getTaskMains(phase.id);
          for (const main of mains) {
            const subs = await getTaskSubs(main.id);
            for (const sub of subs) {
              // 已完成/已取消不计入时间视图（按 status 而非 completed 过滤）
              const finished = sub.status === 'done' || sub.status === 'cancelled';
              if (finished) continue;
              if (view === 'today' && sub.due_date === todayStr) {
                all.push({ ...sub, projectTitle: project.title });
              } else if (view === 'overdue' && sub.due_date < todayStr && sub.due_date) {
                all.push({ ...sub, projectTitle: project.title });
              }
            }
          }
        }
      }
    } catch (e) { notify(`加载时间视图失败: ${e}`); }

    setItems(all);
  }

  const headerTitle = view === 'today' ? '今日待办' : '已逾期任务';

  const visible = statusFilter === 'all'
    ? items
    : items.filter((i) => i.status === statusFilter);

  return (
    <div className="view-section active">
      <h3 className="time-view-title">
        <span>{view === 'today' ? '·' : '!'}</span>
        {headerTitle}
      </h3>

      <div className="time-filter-bar">
        {STATUS_FILTERS.map((f) => (
          <button
            key={f.id}
            className={`time-filter-chip${statusFilter === f.id ? ' active' : ''}`}
            onClick={() => setStatusFilter(f.id)}
          >
            {f.label}
          </button>
        ))}
      </div>

      {visible.length === 0 ? (
        <div className="empty-state">
          <div className="empty-icon">🎉</div>
          <p className="empty-title">
            {items.length === 0
              ? (view === 'today' ? '今天没有待办任务' : '没有逾期任务')
              : '当前筛选下没有任务'}
          </p>
          <p className="empty-desc">
            {items.length === 0
              ? (view === 'today' ? '保持节奏，享受高效的一天' : '所有任务都在掌控之中')
              : '换个状态筛选试试'}
          </p>
        </div>
      ) : (
        <div className="time-task-list">
          {visible.map((item) => (
            <div key={item.id} className={`time-task-item${view === 'overdue' ? ' overdue' : ''}`}>
              <div className="time-task-info">
                <span className="time-task-title">{item.title}</span>
                <span className="time-task-meta">
                  {item.projectTitle && `所属: ${item.projectTitle}`}
                  {item.assignee && ` · 👤 ${item.assignee}`}
                </span>
              </div>
              <span className="time-task-date num">
                <span className={`time-status-pill ${item.status}`}>{STATUS_LABEL[item.status]}</span>
                <span className={`time-task-pill ${view === 'today' ? 'today' : 'late'}`}>
                  {view === 'today' ? '今日' : '逾期'}
                </span>
                {item.due_date}
              </span>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
