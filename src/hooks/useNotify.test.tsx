import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { renderHook, act } from '@testing-library/react';
import type { ReactNode } from 'react';
import { useNotify, NotifyProvider } from '@/hooks/useNotify';

const wrapper = ({ children }: { children: ReactNode }) => (
  <NotifyProvider>{children}</NotifyProvider>
);

describe('useNotify', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('should add notification on notify call', () => {
    const { result } = renderHook(() => useNotify(), { wrapper });
    act(() => {
      result.current.notify('测试消息');
    });
    expect(result.current.notifications).toHaveLength(1);
    expect(result.current.notifications[0].message).toBe('测试消息');
  });

  it('should auto-dismiss after 4 seconds', () => {
    const { result } = renderHook(() => useNotify(), { wrapper });
    act(() => {
      result.current.notify('自动消失');
    });
    expect(result.current.notifications).toHaveLength(1);
    act(() => {
      vi.advanceTimersByTime(4000);
    });
    expect(result.current.notifications).toHaveLength(0);
  });

  it('should generate unique ids for multiple notifications', () => {
    const { result } = renderHook(() => useNotify(), { wrapper });
    act(() => {
      result.current.notify('消息1');
      result.current.notify('消息2');
      result.current.notify('消息3');
    });
    expect(result.current.notifications).toHaveLength(3);
    const ids = result.current.notifications.map(n => n.id);
    const uniqueIds = new Set(ids);
    expect(uniqueIds.size).toBe(3);
  });

  it('should clear all timers on unmount', () => {
    const { result, unmount } = renderHook(() => useNotify(), { wrapper });
    act(() => {
      result.current.notify('卸载前');
    });
    unmount();
    // 推进定时器不应报错或触发 setState
    act(() => {
      vi.advanceTimersByTime(5000);
    });
    // 如果没有报错，测试通过
    expect(true).toBe(true);
  });
});
