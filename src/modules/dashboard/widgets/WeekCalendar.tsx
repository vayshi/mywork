import { useMemo } from 'react';
import type { WeekTaskItem } from '@/types';
import { getDashboardWeekTasks } from '@/services/tauri';
import { useAsyncData } from '@/hooks/useAsyncData';
import { useAppStore } from '@/stores/appStore';

/** Day-of-week short labels, Monday-first. */
const DOW_LABELS = ['一', '二', '三', '四', '五', '六', '日'];

/** Build the 7-day window for the current ISO week (Mon–Sun). */
function currentWeekDates(): Date[] {
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  const dow = (today.getDay() + 6) % 7; // 0 = Monday
  const monday = new Date(today);
  monday.setDate(today.getDate() - dow);
  const days: Date[] = [];
  for (let i = 0; i < 7; i++) {
    const d = new Date(monday);
    d.setDate(monday.getDate() + i);
    days.push(d);
  }
  return days;
}

/** Format a Date as YYYY-MM-DD (local). */
function ymd(d: Date): string {
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${y}-${m}-${day}`;
}

/**
 * Week Calendar widget — aggregates task_subs whose due_date falls in the
 * current ISO week. Clicking a task jumps to ProjectsModule.
 */
export default function WeekCalendar() {
  const projectDeletedSignal = useAppStore((s) => s.projectDeletedSignal);
  const { data: tasks, loading } = useAsyncData<WeekTaskItem[]>(
    () => getDashboardWeekTasks(),
    [projectDeletedSignal],
    false,
    [],
  );
  const setActiveModule = useAppStore((s) => s.setActiveModule);
  const setDashboardFocusTarget = useAppStore((s) => s.setDashboardFocusTarget);

  const week = useMemo(() => currentWeekDates(), []);
  const todayStr = ymd(new Date());

  // Bucket tasks by their due_date (YYYY-MM-DD prefix).
  const byDate = useMemo(() => {
    const map: Record<string, WeekTaskItem[]> = {};
    for (const t of tasks) {
      const key = t.due_date.slice(0, 10);
      (map[key] ??= []).push(t);
    }
    return map;
  }, [tasks]);

  const handleJump = (item: WeekTaskItem) => {
    setActiveModule('projects');
    setDashboardFocusTarget({ module: 'projects', id: item.main_id });
  };

  return (
    <div className="dash-widget">
      <div className="dash-widget-title">
        <span>本周任务</span>
        <span style={{ fontSize: 10, opacity: 0.6 }}>{tasks.length}</span>
      </div>
      <div className="dash-widget-body">
        {loading && <div className="dash-card-empty">加载中...</div>}
        {!loading && tasks.length === 0 && (
          <div className="weekcal-empty">本周无到期任务</div>
        )}

        <div className="weekcal-grid">
          {week.map((d, i) => {
            const key = ymd(d);
            const dayTasks = byDate[key] ?? [];
            const allDone = dayTasks.length > 0 && dayTasks.every((t) => t.completed);
            return (
              <div key={key} className={`weekcal-day${key === todayStr ? ' today' : ''}`}>
                <div className="weekcal-dow">{DOW_LABELS[i]}</div>
                <div className="weekcal-date">{d.getDate()}</div>
                {dayTasks.length > 0 ? (
                  <div
                    className={`weekcal-task-dot${allDone ? ' done' : ''}`}
                    title={`${dayTasks.length} 项任务`}
                  />
                ) : (
                  <span style={{ height: 6 }} />
                )}
              </div>
            );
          })}
        </div>

        {tasks.length > 0 && (
          <div className="weekcal-tasks">
            {tasks.slice(0, 6).map((t) => (
              <div
                key={t.id}
                className={`weekcal-task${t.completed ? ' done' : ''}`}
                onClick={() => handleJump(t)}
                title="点击跳转到项目"
              >
                {t.due_date.slice(5, 10)} · {t.title}
              </div>
            ))}
            {tasks.length > 6 && (
              <div className="weekcal-empty">还有 {tasks.length - 6} 项...</div>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
