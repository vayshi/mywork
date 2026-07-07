import { useMemo } from 'react';
import { getGanttData } from '@/services/tauri';
import { useAsyncData } from '@/hooks/useAsyncData';
import type { TaskPhase, TaskSub, TaskStatus, Priority } from '@/types';

interface GanttChartProps {
  projectId: string;
}

const DAY_W = 24; // px per day on the timeline track
const ROW_H = 38; // px per row
const HEADER_H = 44; // px for the date axis header
const LABEL_W = 200; // px for the sticky left label column

const STATUS_CLASS: Record<TaskStatus, string> = {
  todo: 'g-status-todo',
  in_progress: 'g-status-progress',
  done: 'g-status-done',
  blocked: 'g-status-blocked',
  cancelled: 'g-status-cancelled',
};

const PRIORITY_CLASS: Record<Priority, string> = {
  low: 'g-prio-low',
  normal: 'g-prio-normal',
  high: 'g-prio-high',
  urgent: 'g-prio-urgent',
};

function parseDate(s: string): Date | null {
  if (!s || !/^\d{4}-\d{2}-\d{2}/.test(s)) return null;
  const d = new Date(`${s}T00:00:00`);
  return Number.isNaN(d.getTime()) ? null : d;
}

function dayDiff(a: Date, b: Date): number {
  return Math.round((b.getTime() - a.getTime()) / 86_400_000);
}

function addDays(d: Date, n: number): Date {
  const r = new Date(d);
  r.setDate(r.getDate() + n);
  return r;
}

function fmtMD(d: Date): string {
  return `${d.getMonth() + 1}/${d.getDate()}`;
}

function fmtMonth(d: Date): string {
  return `${d.getFullYear()}.${String(d.getMonth() + 1).padStart(2, '0')}`;
}

function phaseLabel(t: string): string {
  return t === 'milestone' ? '里程碑' : t === 'iteration' ? '迭代' : '阶段';
}

export default function GanttChart({ projectId }: GanttChartProps) {
  const { data, loading } = useAsyncData(
    () => getGanttData(projectId),
    [projectId],
    true,
    { phases: [], mains: [], subs: [], relations: [] },
  );

  const model = useMemo(() => {
    const phases = data?.phases ?? [];
    const mains = data?.mains ?? [];
    const subs = data?.subs ?? [];
    const relations = data?.relations ?? [];

    const mainToPhase = new Map<string, string>();
    mains.forEach((m) => mainToPhase.set(m.id, m.phase_id));

    type Row =
      | { kind: 'phase'; phase: TaskPhase }
      | { kind: 'sub'; sub: TaskSub };
    const rows: Row[] = [];
    phases.forEach((phase) => {
      rows.push({ kind: 'phase', phase });
      subs
        .filter((s) => mainToPhase.get(s.main_id) === phase.id)
        .sort((a, b) => a.sort_order - b.sort_order)
        .forEach((s) => rows.push({ kind: 'sub', sub: s }));
    });

    const today = new Date();
    today.setHours(0, 0, 0, 0);
    const dates: Date[] = [];
    subs.forEach((s) => {
      const st = parseDate(s.start_date);
      const due = parseDate(s.due_date);
      if (st) dates.push(st);
      if (due) dates.push(due);
    });
    phases.forEach((p) => {
      const t = parseDate(p.target_date);
      if (t) dates.push(t);
    });

    let rangeStart: Date;
    let rangeEnd: Date;
    if (dates.length) {
      const min = new Date(Math.min(...dates.map((d) => d.getTime())));
      const max = new Date(Math.max(...dates.map((d) => d.getTime())));
      rangeStart = addDays(min, -4);
      rangeEnd = addDays(max, 10);
    } else {
      rangeStart = addDays(today, -14);
      rangeEnd = addDays(today, 45);
    }
    const totalDays = dayDiff(rangeStart, rangeEnd) + 1;
    const trackW = totalDays * DAY_W;
    const xOf = (d: Date) => dayDiff(rangeStart, d) * DAY_W;
    const todayX = xOf(today);

    const subRowIndex = new Map<string, number>();
    rows.forEach((r, i) => {
      if (r.kind === 'sub') subRowIndex.set(r.sub.id, i);
    });

    return { rows, rangeStart, totalDays, trackW, xOf, todayX, relations, subRowIndex };
  }, [data]);

  if (!projectId) {
    return (
      <div className="view-section active">
        <div className="empty-state">
          <p>请先在项目列表中进入一个项目，查看其甘特图</p>
        </div>
      </div>
    );
  }

  if (loading && (!data || !data.subs.length)) {
    return (
      <div className="view-section active">
        <div className="empty-state">
          <div className="empty-icon">⏳</div>
          <p className="empty-title">加载甘特图…</p>
        </div>
      </div>
    );
  }

  const { rows, rangeStart, totalDays, trackW, xOf, todayX, relations, subRowIndex } = model;

  const weekTicks: { x: number; label: string }[] = [];
  for (let i = 0; i < totalDays; i += 7) {
    weekTicks.push({ x: i * DAY_W, label: fmtMD(addDays(rangeStart, i)) });
  }
  const monthTicks: { x: number; label: string }[] = [];
  let lastMonth = -1;
  for (let i = 0; i <= totalDays; i++) {
    const d = addDays(rangeStart, i);
    if (d.getMonth() !== lastMonth) {
      monthTicks.push({ x: i * DAY_W, label: fmtMonth(d) });
      lastMonth = d.getMonth();
    }
  }

  const bodyH = rows.length * ROW_H;
  const overlayH = HEADER_H + bodyH;

  const arrows = relations
    .filter((r) => subRowIndex.has(r.from_id) && subRowIndex.has(r.to_id))
    .map((r) => {
      const fromRow = subRowIndex.get(r.from_id)!;
      const toRow = subRowIndex.get(r.to_id)!;
      const fromSub = (rows[fromRow] as { sub: TaskSub }).sub;
      const toSub = (rows[toRow] as { sub: TaskSub }).sub;
      const fromDue = parseDate(fromSub.due_date) ?? parseDate(fromSub.start_date) ?? rangeStart;
      const toStart = parseDate(toSub.start_date) ?? parseDate(toSub.due_date) ?? rangeStart;
      const x1 = xOf(fromDue) + DAY_W;
      const y1 = HEADER_H + fromRow * ROW_H + ROW_H / 2;
      const x2 = xOf(toStart);
      const y2 = HEADER_H + toRow * ROW_H + ROW_H / 2;
      return {
        d: `M ${x1} ${y1} C ${x1 + 26} ${y1}, ${x2 - 26} ${y2}, ${x2} ${y2}`,
        blocked: r.relation_type === 'blocked_by' || r.relation_type === 'blocks',
      };
    });

  const innerW = LABEL_W + trackW;

  return (
    <div className="view-section active">
      <div className="gantt-wrap">
        <div className="gantt-inner" style={{ width: innerW }}>
          {/* ── Header ── */}
          <div className="gantt-header-row">
            <div className="gantt-corner" style={{ width: LABEL_W }}>任务 / 阶段</div>
            <div className="gantt-timeline-head" style={{ width: trackW, height: HEADER_H }}>
              <div className="gantt-months">
                {monthTicks.map((m, i) => (
                  <span key={`m${i}`} className="gantt-month" style={{ left: m.x }}>{m.label}</span>
                ))}
              </div>
              <div className="gantt-weeks">
                {weekTicks.map((w, i) => (
                  <span key={`w${i}`} className="gantt-week" style={{ left: w.x }}>{w.label}</span>
                ))}
              </div>
            </div>
          </div>

          {/* ── Body ── */}
          <div className="gantt-body" style={{ position: 'relative', height: bodyH }}>
            {rows.map((row) => (
              <div key={row.kind === 'phase' ? `ph-${row.phase.id}` : `sb-${row.sub.id}`} className="gantt-row" style={{ height: ROW_H }}>
                <div className={`gantt-label ${row.kind}`} style={{ width: LABEL_W }}>
                  {row.kind === 'phase' ? (
                    <span className={`gantt-phase-badge ${row.phase.phase_type}`}>{phaseLabel(row.phase.phase_type)}</span>
                  ) : null}
                  <span className="gantt-label-text">{row.kind === 'phase' ? row.phase.title : row.sub.title}</span>
                </div>
                <div className="gantt-track" style={{ width: trackW }}>
                  {row.kind === 'phase'
                    ? <PhaseMarker phase={row.phase} xOf={xOf} />
                    : <SubBar sub={row.sub} xOf={xOf} />}
                </div>
              </div>
            ))}

            {/* Overlay: today line + dependency arrows, spanning the track area */}
            <div className="gantt-overlay" style={{ left: LABEL_W, width: trackW, height: overlayH }}>
              <div className="gantt-today" style={{ left: todayX, height: overlayH }}>
                <span className="gantt-today-flag">今天</span>
              </div>
              <svg className="gantt-arrows" width={trackW} height={overlayH}>
                {arrows.map((a, i) => (
                  <path key={`a${i}`} className={`gantt-arrow${a.blocked ? ' blocked' : ''}`} d={a.d} fill="none" />
                ))}
              </svg>
            </div>
          </div>
        </div>
      </div>

      <div className="gantt-legend">
        <span className="gantt-legend-item"><i className="dot g-prio-low" />低</span>
        <span className="gantt-legend-item"><i className="dot g-prio-normal" />中</span>
        <span className="gantt-legend-item"><i className="dot g-prio-high" />高</span>
        <span className="gantt-legend-item"><i className="dot g-prio-urgent" />紧急</span>
        <span className="gantt-legend-sep" />
        <span className="gantt-legend-item"><i className="bar g-status-todo" />待办</span>
        <span className="gantt-legend-item"><i className="bar g-status-progress" />进行中</span>
        <span className="gantt-legend-item"><i className="bar g-status-done" />已完成</span>
        <span className="gantt-legend-item"><i className="bar g-status-blocked" />阻塞</span>
        <span className="gantt-legend-item"><i className="bar g-status-cancelled" />已取消</span>
      </div>
    </div>
  );
}

function PhaseMarker({ phase, xOf }: { phase: TaskPhase; xOf: (d: Date) => number }) {
  const t = parseDate(phase.target_date);
  if (!t) return null;
  const x = xOf(t);
  return (
    <div className={`gantt-milestone ${phase.phase_type}`} style={{ left: x }}>
      <span className="gantt-diamond" />
      <span className="gantt-milestone-date">{fmtMD(t)}</span>
    </div>
  );
}

function SubBar({ sub, xOf }: { sub: TaskSub; xOf: (d: Date) => number }) {
  const st = parseDate(sub.start_date);
  const due = parseDate(sub.due_date);
  if (!st && !due) {
    return <span className="gantt-no-date">无日期</span>;
  }
  const start = st ?? due!;
  const end = due ?? st!;
  const left = xOf(start);
  const width = Math.max(DAY_W * 0.6, (dayDiff(start, end) + 1) * DAY_W);
  return (
    <div
      className={`gantt-bar ${STATUS_CLASS[sub.status]} ${PRIORITY_CLASS[sub.priority]}`}
      style={{ left, width }}
      title={`${sub.title} · ${fmtMD(start)} → ${fmtMD(end)}`}
    >
      <span className="gantt-bar-text">{sub.title}</span>
    </div>
  );
}
