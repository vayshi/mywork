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

      const projectResults = await Promise.all(
        projects.map(async (project) => {
          const phases = await getPhases(project.id);
          const phaseResults = await Promise.all(
            phases.map(async (phase) => {
              const mains = await getTaskMains(phase.id);
              const mainResults = await Promise.all(
                mains.map(async (main) => {
                  const subs = await getTaskSubs(main.id);
                  return subs
                    .filter((sub) => sub.status !== 'done' && sub.status !== 'cancelled')
                    .filter((sub) => {
                      if (view === 'today') return sub.due_date === todayStr;
                      if (view === 'overdue') return sub.due_date < todayStr && sub.due_date;
                      return false;
                    })
                    .map((sub) => ({ ...sub, projectTitle: project.title }));
                }),
              );
              return mainResults.flat();
            }),
          );
          return phaseResults.flat();
        }),
      );

      all.push(...projectResults.flat());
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
