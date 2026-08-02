import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook, act, waitFor } from '@testing-library/react';
import { useChat } from '@/hooks/useChat';

// Mock @tauri-apps/api/event
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(() => Promise.resolve(() => {})),
}));

// Mock @tauri-apps/api/core
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(() => Promise.resolve()),
}));

/**
 * Deferred Promise：允许测试精确控制历史加载完成的时机。
 * U4 R9 引入初始 isRunning=true 守卫后，需要在 promise pending
 * 时断言守卫生效，再手动 resolve 释放守卫。
 */
interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (reason?: unknown) => void;
}
function createDeferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

// Mock @/services/tauri：提供 chatExecute / listChatMessages / clearChatMessages
// listChatMessages 默认返回一个 pending 的 deferred，便于测试守卫
let historyDeferred: Deferred<unknown[]> | null = null;
const listChatMessagesMock = vi.fn(() => {
  historyDeferred = createDeferred<unknown[]>();
  return historyDeferred.promise;
});
const clearChatMessagesMock = vi.fn(() => Promise.resolve());
vi.mock('@/services/tauri', () => ({
  chatExecute: vi.fn(() => Promise.resolve()),
  listChatMessages: () => listChatMessagesMock(),
  clearChatMessages: () => clearChatMessagesMock(),
}));

/** 等待 useChat 初始历史加载完成（isRunning 从 true 变为 false）。 */
async function waitForHistoryLoaded(
  result: { current: { isRunning: boolean } },
): Promise<void> {
  await waitFor(() => expect(result.current.isRunning).toBe(false));
}

describe('useChat', () => {
  beforeEach(() => {
    localStorage.clear();
    // 模拟 Tauri 运行环境，使 isTauri() 返回 true 走历史加载分支
    (window as unknown as { __TAURI_INTERNALS__: unknown }).__TAURI_INTERNALS__ = {};
    listChatMessagesMock.mockReset();
    historyDeferred = null;
    // 默认 mock：返回 pending deferred（测试可手动 resolve）
    listChatMessagesMock.mockImplementation(() => {
      historyDeferred = createDeferred<unknown[]>();
      return historyDeferred.promise;
    });
    clearChatMessagesMock.mockReset();
    clearChatMessagesMock.mockResolvedValue(undefined);
  });

  it('should start with isRunning=true during history load, then false', async () => {
    const { result } = renderHook(() => useChat());
    // 历史加载 promise 仍 pending：isRunning 守卫应处于 true
    expect(result.current.isRunning).toBe(true);
    // 释放 pending promise，让加载完成
    await act(async () => {
      historyDeferred?.resolve([]);
    });
    await waitForHistoryLoaded(result);
    expect(result.current.isRunning).toBe(false);
    expect(result.current.messages).toEqual([]);
  });

  it('should block sendMessage while history is loading', async () => {
    const { result } = renderHook(() => useChat());
    // 历史加载未完成时调用 sendMessage 应被守卫拦截
    expect(result.current.isRunning).toBe(true);
    await act(async () => {
      await result.current.sendMessage('hello');
    });
    // 守卫拦截：不会追加任何消息
    expect(result.current.messages.length).toBe(0);
    // 释放 pending promise 避免影响后续测试
    await act(async () => {
      historyDeferred?.resolve([]);
    });
  });

  it('should add user and assistant messages on send', async () => {
    const { result } = renderHook(() => useChat());
    // 先释放历史加载守卫
    await act(async () => {
      historyDeferred?.resolve([]);
    });
    await waitForHistoryLoaded(result);

    await act(async () => {
      await result.current.sendMessage('hello');
    });

    expect(result.current.messages.length).toBe(2);
    expect(result.current.messages[0].role).toBe('user');
    expect(result.current.messages[0].content).toBe('hello');
    expect(result.current.messages[1].role).toBe('assistant');
  });

  it('should not send empty messages', async () => {
    const { result } = renderHook(() => useChat());
    await act(async () => {
      historyDeferred?.resolve([]);
    });
    await waitForHistoryLoaded(result);

    await act(async () => {
      await result.current.sendMessage('');
    });

    expect(result.current.messages.length).toBe(0);
  });

  it('should not send whitespace-only messages', async () => {
    const { result } = renderHook(() => useChat());
    await act(async () => {
      historyDeferred?.resolve([]);
    });
    await waitForHistoryLoaded(result);

    await act(async () => {
      await result.current.sendMessage('   ');
    });

    expect(result.current.messages.length).toBe(0);
  });

  it('should clear messages', async () => {
    const { result } = renderHook(() => useChat());
    await act(async () => {
      historyDeferred?.resolve([]);
    });
    await waitForHistoryLoaded(result);

    await act(async () => {
      await result.current.sendMessage('test');
    });

    expect(result.current.messages.length).toBe(2);

    act(() => {
      result.current.clearMessages();
    });

    expect(result.current.messages.length).toBe(0);
  });

  it('should generate unique message ids', async () => {
    const { result } = renderHook(() => useChat());
    await act(async () => {
      historyDeferred?.resolve([]);
    });
    await waitForHistoryLoaded(result);

    await act(async () => {
      await result.current.sendMessage('first');
    });

    await act(async () => {
      await result.current.sendMessage('second');
    });

    const ids = result.current.messages.map((m) => m.id);
    const uniqueIds = new Set(ids);
    expect(uniqueIds.size).toBe(ids.length);
  });

  it('should set isRunning to false after send completes', async () => {
    const { result } = renderHook(() => useChat());
    await act(async () => {
      historyDeferred?.resolve([]);
    });
    await waitForHistoryLoaded(result);

    await act(async () => {
      await result.current.sendMessage('test');
    });

    expect(result.current.isRunning).toBe(false);
  });

  it('should handle send error gracefully', async () => {
    // 错误路径会触发 logger.error 向 stderr 打印「预期内」的失败日志，
    // 这里静默掉 console.error 以保持测试输出干净（测试本身断言失败被优雅处理）。
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
    try {
      const { chatExecute } = await import('@/services/tauri');
      vi.mocked(chatExecute).mockRejectedValueOnce(new Error('network error'));

      const { result } = renderHook(() => useChat());
      await act(async () => {
        historyDeferred?.resolve([]);
      });
      await waitForHistoryLoaded(result);

      await act(async () => {
        await result.current.sendMessage('test');
      });

      expect(result.current.messages.length).toBe(2);
      expect(result.current.messages[1].role).toBe('assistant');
      expect(result.current.isRunning).toBe(false);
    } finally {
      consoleError.mockRestore();
    }
  });
});
