import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { renderHook } from '@testing-library/react';
import { useDueNotify } from '@/hooks/useDueNotify';
import type { DueTask } from '@/types';

const sendNotification = vi.fn();
const isPermissionGranted = vi.fn();
const requestPermission = vi.fn();
const getDueTasks = vi.fn();

vi.mock('@tauri-apps/plugin-notification', () => ({
  sendNotification: (...args: unknown[]) => sendNotification(...args),
  isPermissionGranted: () => isPermissionGranted(),
  requestPermission: () => requestPermission(),
}));

vi.mock('@/services/tauri', () => ({
  getDueTasks: () => getDueTasks(),
}));

const CHECK_INTERVAL_MS = 5 * 60 * 1000;

/** 让出微任务队列，冲刷全部 promise 链（fake timers 下可用）。 */
function flushMicrotasks(): Promise<void> {
  return new Promise((resolve) => queueMicrotask(resolve));
}

/** 用本地时区构造系统时间并开启 fake timers，保证断言与机器时区无关。 */
function setLocalNow(y: number, m: number, d: number, h = 12, min = 0) {
  vi.useFakeTimers();
  vi.setSystemTime(new Date(y, m - 1, d, h, min, 0, 0));
}

function dueTask(overrides: Partial<DueTask> = {}): DueTask {
  return {
    id: 't1',
    title: '提交报告',
    due_date: '2026-08-01',
    status: 'todo',
    priority: 'p1',
    project_name: '项目A',
    ...overrides,
  };
}

describe('useDueNotify', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    isPermissionGranted.mockResolvedValue(true);
    requestPermission.mockResolvedValue('granted');
    getDueTasks.mockResolvedValue([]);
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('弹出通知：今日到期任务标题为「今日到期」', async () => {
    setLocalNow(2026, 8, 1, 12);
    getDueTasks.mockResolvedValue([dueTask({ id: 't1', title: '提交报告', due_date: '2026-08-01' })]);

    renderHook(() => useDueNotify());
    await flushMicrotasks();

    expect(sendNotification).toHaveBeenCalledTimes(1);
    expect(sendNotification).toHaveBeenCalledWith(
      expect.objectContaining({ title: expect.stringContaining('今日到期'), body: '提交报告' }),
    );
  });

  it('回归 D1：早间时段（本地 01:00）昨日逾期任务必须标记「已逾期」，而非「今日到期」', async () => {
    // 本地 2026-08-01 01:00：东八区此刻 UTC 仍是 07-31。
    // 修复前 `new Date().toISOString().slice(0,10)` 得到 '2026-07-31'，
    // 与 due_date='2026-07-31' 相等 → 被误判为「今日到期」（且 overdueDays=0）。
    // 修复后使用本地 todayKey()='2026-08-01' → due < today → 「已逾期 1 天」。
    setLocalNow(2026, 8, 1, 1, 0);
    getDueTasks.mockResolvedValue([dueTask({ id: 't1', due_date: '2026-07-31' })]);

    renderHook(() => useDueNotify());
    await flushMicrotasks();

    expect(sendNotification).toHaveBeenCalledTimes(1);
    const arg = sendNotification.mock.calls[0][0] as { title: string };
    expect(arg.title).toContain('已逾期');
    expect(arg.title).not.toContain('今日到期');
    expect(arg.title).toContain('已逾期 1 天');
  });

  it('同一天同一任务只通知一次（跨轮询去重）', async () => {
    setLocalNow(2026, 8, 1, 12);
    getDueTasks.mockResolvedValue([dueTask({ id: 't1', due_date: '2026-08-01' })]);

    renderHook(() => useDueNotify());
    await flushMicrotasks();
    expect(sendNotification).toHaveBeenCalledTimes(1);

    // 推进一个轮询周期：getDueTasks 再次返回同一条任务 → 不应重复通知
    await vi.advanceTimersByTimeAsync(CHECK_INTERVAL_MS);
    await flushMicrotasks();

    expect(getDueTasks).toHaveBeenCalledTimes(2);
    expect(sendNotification).toHaveBeenCalledTimes(1);
  });

  it('权限被拒绝时不发通知', async () => {
    setLocalNow(2026, 8, 1, 12);
    isPermissionGranted.mockResolvedValue(false);
    requestPermission.mockResolvedValue('denied');
    getDueTasks.mockResolvedValue([dueTask()]);

    renderHook(() => useDueNotify());
    await flushMicrotasks();

    expect(sendNotification).not.toHaveBeenCalled();
  });
});
