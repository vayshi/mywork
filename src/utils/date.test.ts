import { describe, it, expect, vi, afterEach } from 'vitest';
import {
  daysUntil,
  dueUrgencyClass,
  formatDueDate,
  todayKey,
  isoWeekRange,
  computeStreak,
  countThisWeek,
} from '@/utils/date';

afterEach(() => {
  vi.useRealTimers();
});

/** 用「本地时区」构造系统时间，确保断言与运行机器时区无关。 */
function setLocalNow(y: number, m: number, d: number, h = 12, min = 0) {
  vi.useFakeTimers();
  vi.setSystemTime(new Date(y, m - 1, d, h, min, 0, 0));
}

describe('daysUntil', () => {
  it('returns Infinity for empty or invalid input', () => {
    expect(daysUntil('')).toBe(Number.POSITIVE_INFINITY);
    expect(daysUntil('not-a-date')).toBe(Number.POSITIVE_INFINITY);
    expect(daysUntil('2026-02-31')).toBe(Number.POSITIVE_INFINITY); // 非法日期回滚到下月
    expect(daysUntil('2026-13-01')).toBe(Number.POSITIVE_INFINITY); // 非法月份
    expect(daysUntil('2026-08-32')).toBe(Number.POSITIVE_INFINITY); // 非法日
  });

  it('computes relative days from local "today"', () => {
    setLocalNow(2026, 8, 1, 12);
    expect(daysUntil('2026-08-01')).toBe(0);
    expect(daysUntil('2026-08-05')).toBe(4);
    expect(daysUntil('2026-07-30')).toBe(-2);
  });

  it('does not drift across midnight: target today stays 0 in early morning (local-time parse)', () => {
    // 本地 00:30，目标日期仍是「今天」；若按 UTC 解析（new Date('YYYY-MM-DD')）
    // 在东八区会得到「明天」→ 误判为 1 天。
    setLocalNow(2026, 8, 1, 0, 30);
    expect(daysUntil('2026-08-01')).toBe(0);
    expect(daysUntil('2026-08-02')).toBe(1);
  });

  it('handles late-evening local time consistently', () => {
    setLocalNow(2026, 8, 1, 23, 30);
    expect(daysUntil('2026-08-01')).toBe(0);
    expect(daysUntil('2026-08-02')).toBe(1);
  });
});

describe('dueUrgencyClass', () => {
  it('classifies expired / urgent / none', () => {
    setLocalNow(2026, 8, 1, 12);
    expect(dueUrgencyClass('2026-07-31')).toBe('expired');
    expect(dueUrgencyClass('2026-08-01')).toBe('urgent');
    expect(dueUrgencyClass('2026-08-04')).toBe('urgent');
    expect(dueUrgencyClass('2026-08-05')).toBe('');
    expect(dueUrgencyClass('')).toBe('');
    expect(dueUrgencyClass('garbage')).toBe('');
  });
});

describe('formatDueDate', () => {
  it('formats labels in Chinese', () => {
    setLocalNow(2026, 8, 1, 12);
    expect(formatDueDate('')).toBe('待定');
    expect(formatDueDate('2026-07-30')).toBe('已逾期 2 天');
    expect(formatDueDate('2026-08-01')).toBe('今天截止');
    expect(formatDueDate('2026-08-02')).toBe('明天截止');
    expect(formatDueDate('2026-08-05')).toBe('4 天后截止');
  });
});

describe('todayKey', () => {
  it('returns local YYYY-MM-DD (not UTC)', () => {
    // 本地 2026-08-01 01:00（东八区该时刻 UTC 仍是 07-31）→ 必须返回 08-01
    setLocalNow(2026, 8, 1, 1, 0);
    expect(todayKey()).toBe('2026-08-01');
    expect(todayKey(new Date())).toBe('2026-08-01');
  });
});

describe('isoWeekRange', () => {
  it('returns Monday-to-Sunday week range', () => {
    // 2026-08-01 是周六，所在周为 07-27（周一）~ 08-02（周日）
    setLocalNow(2026, 8, 1, 12);
    expect(isoWeekRange()).toEqual({ start: '2026-07-27', end: '2026-08-02' });
  });
});

describe('computeStreak', () => {
  it('returns 0 for empty or broken chains', () => {
    setLocalNow(2026, 8, 1, 12); // 周六
    expect(computeStreak([])).toBe(0);
    // 只完成过两天前，链已断
    expect(computeStreak(['2026-07-30'])).toBe(0);
  });

  it('counts consecutive completed days from today', () => {
    setLocalNow(2026, 8, 1, 12);
    expect(computeStreak(['2026-08-01', '2026-07-31', '2026-07-30'])).toBe(3);
    // 今天没完成但昨天开始连续 → 链不断
    expect(computeStreak(['2026-07-31', '2026-07-30', '2026-07-29'])).toBe(3);
  });
});

describe('countThisWeek', () => {
  it('counts dates inside the current week only', () => {
    setLocalNow(2026, 8, 1, 12); // 周 07-27 ~ 08-02
    expect(countThisWeek(['2026-07-27', '2026-07-28', '2026-08-02', '2026-08-03', '2026-07-26'])).toBe(3);
  });
});
