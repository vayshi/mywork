import { useState, useEffect, useRef, useCallback } from 'react';
import { completePomodoro, getPomodoroStats, getSelectableTaskSubs } from '@/services/tauri';
import type { SelectableSub } from '@/types';
import { useNotify } from '@/hooks/useNotify';

/** Default focus duration (minutes). */
const FOCUS_MINUTES = 25;

/** Format a seconds count as MM:SS. */
function format(sec: number): string {
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
}

/** ISO-ish local timestamp used as `started_at` when persisting a session. */
function localTimestamp(): string {
  const d = new Date();
  const y = d.getFullYear();
  const mo = String(d.getMonth() + 1).padStart(2, '0');
  const da = String(d.getDate()).padStart(2, '0');
  const h = String(d.getHours()).padStart(2, '0');
  const mi = String(d.getMinutes()).padStart(2, '0');
  const s = String(d.getSeconds()).padStart(2, '0');
  return `${y}-${mo}-${da}T${h}:${mi}:${s}`;
}

/**
 * Pomodoro widget — runs a 25-minute focus timer.
 * On completion the session is persisted via `complete_pomodoro`.
 * Today's totals are loaded from `get_pomodoro_stats`.
 * Optionally links the session to a project subtask via `task_sub_id`.
 */
export default function Pomodoro() {
  const [remaining, setRemaining] = useState(FOCUS_MINUTES * 60);
  const [running, setRunning] = useState(false);
  const [done, setDone] = useState(false);
  const [stats, setStats] = useState<[number, number]>([0, 0]);
  const startedAtRef = useRef<string>('');
  const intervalRef = useRef<ReturnType<typeof setInterval> | null>(null);
  const { notify } = useNotify();

  // Linked task picker state
  const [subs, setSubs] = useState<SelectableSub[]>([]);
  const [selectedSubId, setSelectedSubId] = useState<string | null>(null);
  const selectedSubIdRef = useRef<string | null>(null);
  const [pickerOpen, setPickerOpen] = useState(false);
  const [query, setQuery] = useState('');
  const pickerRef = useRef<HTMLDivElement>(null);

  /** Fetch today's pomodoro totals (sessions, seconds). */
  const refreshStats = useCallback(async () => {
    try {
      const s = await getPomodoroStats();
      setStats(s);
    } catch {
      /* ignore stats failures */
    }
  }, []);

  /** Load subtasks that can be linked to a session. */
  useEffect(() => {
    getSelectableTaskSubs()
      .then(setSubs)
      .catch(() => {
        /* link picker simply stays empty on failure */
      });
  }, []);

  /** Close the picker when clicking outside of it. */
  useEffect(() => {
    if (!pickerOpen) return;
    const onDown = (e: MouseEvent) => {
      if (pickerRef.current && !pickerRef.current.contains(e.target as Node)) {
        setPickerOpen(false);
      }
    };
    document.addEventListener('mousedown', onDown);
    return () => document.removeEventListener('mousedown', onDown);
  }, [pickerOpen]);

  useEffect(() => {
    refreshStats();
  }, [refreshStats]);

  /** Clear any running interval; called on unmount and on stop. */
  const clearTick = () => {
    if (intervalRef.current) {
      clearInterval(intervalRef.current);
      intervalRef.current = null;
    }
  };

  /** Persist a finished session and refresh the stats display. */
  const finalizeSession = useCallback(
    async (elapsedSec: number) => {
      try {
        await completePomodoro('focus', selectedSubIdRef.current, startedAtRef.current, elapsedSec);
        notify('番茄会话已记录', 'success');
      } catch (e) {
        notify(`保存会话失败: ${e}`);
      }
      await refreshStats();
    },
    [notify, refreshStats],
  );

  useEffect(() => {
    if (!running) {
      clearTick();
      return;
    }
    // 计时器仅做纯 state 递减，副作用（结束流程）由独立 useEffect 监听 remaining===0 触发
    intervalRef.current = setInterval(() => {
      setRemaining((prev) => Math.max(0, prev - 1));
    }, 1000);
    return clearTick;
  }, [running]);

  // 监听倒计时归零，触发结束流程（避免在 setState updater 内执行副作用）
  useEffect(() => {
    if (remaining !== 0 || !running) return;
    setRunning(false);
    setDone(true);
    void finalizeSession(FOCUS_MINUTES * 60);
  }, [remaining, running, finalizeSession]);

  const handleStart = () => {
    if (running) return;
    if (done) {
      setDone(false);
      setRemaining(FOCUS_MINUTES * 60);
    }
    startedAtRef.current = localTimestamp();
    setRunning(true);
  };

  const handlePause = () => setRunning(false);

  const handleReset = () => {
    setRunning(false);
    setDone(false);
    setRemaining(FOCUS_MINUTES * 60);
    startedAtRef.current = '';
  };

  const selectSub = (id: string) => {
    setSelectedSubId(id);
    selectedSubIdRef.current = id;
    setPickerOpen(false);
    setQuery('');
  };

  const clearSub = () => {
    setSelectedSubId(null);
    selectedSubIdRef.current = null;
  };

  const filtered = (() => {
    const q = query.trim().toLowerCase();
    if (!q) return subs;
    return subs.filter((s) =>
      `${s.project_title} ${s.phase_title} ${s.main_title} ${s.title}`.toLowerCase().includes(q),
    );
  })();

  const selectedSub = subs.find((s) => s.id === selectedSubId) || null;
  const totalMin = Math.floor(stats[1] / 60);
  const stateClass = done ? 'done' : running ? 'running' : '';

  return (
    <div className="dash-widget">
      <div className="dash-widget-title">
        <span>Pomodoro</span>
        <span style={{ fontSize: 10, opacity: 0.6 }}>25min</span>
      </div>

      <div className="dash-widget-body">
        <div className="pomodoro-timer">
          <div className={`pomodoro-clock ${stateClass}`}>{format(remaining)}</div>
          <div className="pomodoro-controls">
            {!running ? (
              <button className="primary" onClick={handleStart}>
                {done ? '再来一轮' : '开始'}
              </button>
            ) : (
              <button className="primary" onClick={handlePause}>暂停</button>
            )}
            <button onClick={handleReset} disabled={remaining === FOCUS_MINUTES * 60 && !running}>
              重置
            </button>
          </div>
        </div>

        <div className="pomodoro-stats">
          <span>今日 {stats[0]} 轮</span>
          <span>合计 {totalMin} 分钟</span>
        </div>

        {/* Linked task */}
        <div className="pomodoro-task-link">
          {selectedSub ? (
            <span className="task-link-on">
              🎯 {selectedSub.title}
              <button className="link-clear" onClick={clearSub} title="取消关联" aria-label="取消关联">
                ×
              </button>
            </span>
          ) : (
            <span className="task-link-off" onClick={() => setPickerOpen((o) => !o)}>
              关联任务（可选）
            </span>
          )}

          {pickerOpen && (
            <div className="task-picker" ref={pickerRef}>
              <input
                className="task-picker-search"
                autoFocus
                placeholder="搜索 项目 / 阶段 / 任务…"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
              />
              <div className="task-picker-list">
                {filtered.length === 0 ? (
                  <div className="task-picker-empty">无匹配任务</div>
                ) : (
                  filtered.slice(0, 60).map((s) => (
                    <button key={s.id} className="task-picker-item" onClick={() => selectSub(s.id)}>
                      <span className="task-picker-title">{s.title}</span>
                      <span className="task-picker-path">
                        {s.project_title} › {s.phase_title} › {s.main_title}
                      </span>
                    </button>
                  ))
                )}
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
