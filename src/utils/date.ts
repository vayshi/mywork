// ── 日期工具函数（共享） ──────────────────────────────
// 统一处理截止日期的天数计算、紧急度判断与中文标签格式化。

/** 计算距目标日期的天数（负数表示已过，空或无效日期返回 Infinity）。 */
export function daysUntil(target: string): number {
  if (!target) return Number.POSITIVE_INFINITY;
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  // 按本地时区解析 YYYY-MM-DD，避免 `new Date('YYYY-MM-DD')` 的 UTC 语义在
  // 非零时区把「今天」误判为「明天/昨天」（跨午夜偏差 ±1 天）。
  const parts = target.slice(0, 10).split('-').map(Number);
  if (parts.length !== 3 || parts.some((n) => !Number.isFinite(n))) {
    return Number.POSITIVE_INFINITY;
  }
  const [y, m, d] = parts;
  if (m < 1 || m > 12 || d < 1 || d > 31) return Number.POSITIVE_INFINITY;
  const t = new Date(y, m - 1, d);
  // 拒绝 2026-02-31 这类会滚动到下月的非法日期
  if (t.getFullYear() !== y || t.getMonth() !== m - 1 || t.getDate() !== d) {
    return Number.POSITIVE_INFINITY;
  }
  return Math.round((t.getTime() - today.getTime()) / 86_400_000);
}

/** 根据截止日期返回紧急度 class 名（'expired' / 'urgent' / ''）。 */
export function dueUrgencyClass(target: string): string {
  if (!target) return '';
  const days = daysUntil(target);
  if (!Number.isFinite(days)) return '';
  if (days < 0) return 'expired';
  if (days <= 3) return 'urgent';
  return '';
}

/** 格式化截止日期为中文标签（逾期/今天/明天/X 天后/短日期）。 */
export function formatDueDate(dateStr: string): string {
  if (!dateStr) return '待定';
  const days = daysUntil(dateStr);
  if (!Number.isFinite(days)) return dateStr;
  if (days < 0) return `已逾期 ${Math.abs(days)} 天`;
  if (days === 0) return '今天截止';
  if (days === 1) return '明天截止';
  if (days <= 7) return `${days} 天后截止`;
  try {
    const date = new Date(dateStr);
    return date.toLocaleDateString('zh-CN', { month: 'short', day: 'numeric' });
  } catch {
    return dateStr;
  }
}

/** 当前日期键 YYYY-MM-DD（可传参考时间）。 */
export function todayKey(d: Date = new Date()): string {
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${y}-${m}-${day}`;
}

/** 本周区间（周一至周日），返回 YYYY-MM-DD 字符串。 */
export function isoWeekRange(ref: Date = new Date()): { start: string; end: string } {
  const d = new Date(ref);
  d.setHours(0, 0, 0, 0);
  const day = d.getDay(); // 0=周日, 1=周一 …
  const diffToMon = day === 0 ? -6 : 1 - day;
  const mon = new Date(d);
  mon.setDate(d.getDate() + diffToMon);
  const sun = new Date(mon);
  sun.setDate(mon.getDate() + 6);
  return { start: todayKey(mon), end: todayKey(sun) };
}

/**
 * 连续完成天数：从今天（或昨天，若今天尚未完成但昨天完成则链未断）向前回溯，
 * 统计连续的已完成日期数。无连续则归零。
 */
export function computeStreak(dates: string[]): number {
  const set = new Set(dates);
  if (set.size === 0) return 0;
  const today = new Date();
  const todayK = todayKey(today);
  const yest = new Date(today);
  yest.setDate(today.getDate() - 1);
  const yestK = todayKey(yest);
  if (!set.has(todayK) && !set.has(yestK)) return 0;
  const cursor = new Date(set.has(todayK) ? today : yest);
  let count = 0;
  while (set.has(todayKey(cursor))) {
    count++;
    cursor.setDate(cursor.getDate() - 1);
  }
  return count;
}

/** 落在当前周（周一至周日）的已完成日期数量。 */
export function countThisWeek(dates: string[]): number {
  const { start, end } = isoWeekRange();
  return dates.filter((d) => d >= start && d <= end).length;
}
