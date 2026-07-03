import { useState, useEffect } from 'react';
import { getProjects, getPhases, getTaskMains, getTaskSubs } from '@/services/tauri';
import type { TaskSub } from '@/types';

interface TimeViewsProps {
  view: 'today' | 'overdue';
}

export default function TimeViews({ view }: TimeViewsProps) {
  const [items, setItems] = useState<(TaskSub & { projectTitle?: string })[]>([]);

  useEffect(() => {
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
              if (view === 'today' && sub.due_date === todayStr && !sub.completed) {
                all.push({ ...sub, projectTitle: project.title });
              } else if (view === 'overdue' && sub.due_date < todayStr && sub.due_date && !sub.completed) {
                all.push({ ...sub, projectTitle: project.title });
              }
            }
          }
        }
      }
    } catch { /* ignore */ }

    setItems(all);
  }

  const headerTitle = view === 'today' ? '今日待办' : '已逾期任务';

  return (
    <div className="view-section active">
      <h3 className="time-view-title">{headerTitle}</h3>
      {items.length === 0 ? (
        <div className="empty-state">
          <p>{view === 'today' ? '今天没有待办任务 🎉' : '没有逾期任务 🎉'}</p>
        </div>
      ) : (
        <div className="time-task-list">
          {items.map((item) => (
            <div key={item.id} className={`time-task-item${view === 'overdue' ? ' overdue' : ''}`}>
              <div className="time-task-info">
                <span className="time-task-title">{item.title}</span>
                <span className="time-task-meta">
                  {item.projectTitle && `所属: ${item.projectTitle}`}
                  {item.assignee && ` · 👤 ${item.assignee}`}
                </span>
              </div>
              <span className="time-task-date num">{item.due_date}</span>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
