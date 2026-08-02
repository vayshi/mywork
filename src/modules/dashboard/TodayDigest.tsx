import { useEffect, useState } from 'react';
import { getDueTasks, getReviews, listLearnings } from '@/services/tauri';
import { useAppStore } from '@/stores/appStore';
import type { DueTask, Review, Learning } from '@/types';

function todayStr(): string {
  return new Date().toISOString().slice(0, 10);
}

/**
 * 今日聚合（创意 2 · 跨模块「收件箱」）。
 * 聚合三类待处理信号：逾期/临期任务、今日复盘是否撰写、AI 沉淀的学习是否过目。
 * 复用现有 IPC（get_due_tasks / get_reviews / list_learnings），零新后端命令。
 */
export default function TodayDigest() {
  const [due, setDue] = useState<DueTask[]>([]);
  const [reviews, setReviews] = useState<Review[]>([]);
  const [learnings, setLearnings] = useState<Learning[]>([]);
  const setActiveModule = useAppStore((s) => s.setActiveModule);

  useEffect(() => {
    getDueTasks().then(setDue).catch(() => setDue([]));
    getReviews().then(setReviews).catch(() => setReviews([]));
    listLearnings().then(setLearnings).catch(() => setLearnings([]));
  }, []);

  const t = todayStr();
  const overdue = due.filter((d) => d.due_date < t).length;
  const dueToday = due.filter((d) => d.due_date === t).length;
  const reviewDone = reviews.some((r) => r.date === t);
  const aiLearnings = learnings.filter((l) => l.source_file === 'dream').length;

  const items = [
    {
      key: 'tasks',
      label: '待处理任务',
      value: `${due.length} 项`,
      detail: `${overdue} 逾期 · ${dueToday} 今日`,
      alert: overdue > 0,
      onClick: () => setActiveModule('projects'),
    },
    {
      key: 'review',
      label: '今日复盘',
      value: reviewDone ? '已写 ✓' : '待写',
      detail: reviewDone ? '继续保持节奏' : '花 5 分钟回顾一下',
      alert: !reviewDone,
      onClick: () => setActiveModule('review'),
    },
    {
      key: 'learn',
      label: '学习沉淀',
      value: `${aiLearnings} 条`,
      detail: 'AI 沉淀待你过目',
      alert: aiLearnings > 0,
      onClick: () => setActiveModule('memory'),
    },
  ];

  return (
    <section className="db-digest" aria-label="今日聚合">
      <div className="db-digest-title">今日一眼</div>
      <div className="db-digest-grid">
        {items.map((it) => (
          <button
            key={it.key}
            type="button"
            className={`db-digest-card${it.alert ? ' is-alert' : ''}`}
            onClick={it.onClick}
          >
            <span className="db-digest-label">{it.label}</span>
            <span className="db-digest-value">{it.value}</span>
            <span className="db-digest-detail">{it.detail}</span>
          </button>
        ))}
      </div>
    </section>
  );
}
