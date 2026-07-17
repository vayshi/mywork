import { useState, useEffect } from 'react';
import { getDueSubs } from '@/services/tauri';
import { useNotify } from '@/hooks/useNotify';
import type { DueSub, TaskStatus } from '@/types';
import { STATUS_LABELS } from './constants';

interface TimeViewsProps {
  view: 'today' | 'overdue';
}

const STATUS_FILTERS: { id: 'all' | TaskStatus; label: string }[] = [
  { id: 'all', label: '全部' },
  { id: 'todo', label: '待办' },
  { id: 'in_progress', label: '进行中' },
  { id: 'blocked', label: '阻塞' },
];

export default function TimeViews({ view }: TimeViewsProps) {
  const [items, setItems] = useState<DueSub[]>([]);
  const [statusFilter, setStatusFilter] = useState<'all' | TaskStatus>('all');
  const { notify } = useNotify();

  useEffect(() => {
    setStatusFilter('all');
    let cancelled = false;
    (async () => {
      try {
        const subs = await getDueSubs(view);
        if (!cancelled) setItems(subs);
      } catch (e) {
        if (!cancelled) notify(`加载失败: ${e}`);
      }
    })();
    return () => { cancelled = true; };
  }, [view, notify]);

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
                <span className={`time-status-pill ${item.status}`}>{STATUS_LABELS[item.status as TaskStatus]}</span>
                <span className={`time-task-pill ${view === 'today' ? 'today' : 'late'}`}>
                  {view === 'today' ? '今日' : '逾期'}
                </span>
                {item.dueDate}
              </span>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
