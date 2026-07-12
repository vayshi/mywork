// ── 日期工具函数（共享） ──────────────────────────────
// 统一处理截止日期的天数计算、紧急度判断与中文标签格式化。

/** 计算距目标日期的天数（负数表示已过，空或无效日期返回 Infinity）。 */
export function daysUntil(target: string): number {
  if (!target) return Number.POSITIVE_INFINITY;
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  const t = new Date(target.slice(0, 10));
  if (Number.isNaN(t.getTime())) return Number.POSITIVE_INFINITY;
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
