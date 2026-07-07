import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook, act, waitFor } from '@testing-library/react';
import { useAsyncData } from '@/hooks/useAsyncData';
import { NotifyProvider } from '@/hooks/useNotify';
import type { ReactNode } from 'react';

// Wrap hooks that depend on the NotifyContext so useNotify() resolves.
function wrapper({ children }: { children: ReactNode }) {
  return <NotifyProvider>{children}</NotifyProvider>;
}

describe('useAsyncData', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('starts in loading state with null data', async () => {
    const fetcher = vi.fn().mockResolvedValue(['a']);
    const { result } = renderHook(() => useAsyncData(fetcher, [], false), { wrapper });

    expect(result.current.loading).toBe(true);
    expect(result.current.data).toBeNull();
    await waitFor(() => expect(result.current.loading).toBe(false));
  });

  it('stores resolved data and clears loading on success', async () => {
    const fetcher = vi.fn().mockResolvedValue(42);
    const { result } = renderHook(() => useAsyncData<number>(fetcher, [], false), { wrapper });

    await waitFor(() => expect(result.current.loading).toBe(false));
    expect(result.current.data).toBe(42);
    expect(result.current.error).toBeNull();
    expect(fetcher).toHaveBeenCalledTimes(1);
  });

  it('captures errors and exposes them via state', async () => {
    const fetcher = vi.fn().mockRejectedValue(new Error('boom'));
    const { result } = renderHook(() => useAsyncData(fetcher, [], false), { wrapper });

    await waitFor(() => expect(result.current.loading).toBe(false));
    expect(result.current.error).toBe('Error: boom');
    expect(result.current.data).toBeNull();
  });

  it('reload() re-invokes the fetcher', async () => {
    const fetcher = vi.fn().mockResolvedValue('ok');
    const { result } = renderHook(() => useAsyncData(fetcher, [], false), { wrapper });

    await waitFor(() => expect(fetcher).toHaveBeenCalledTimes(1));
    await act(async () => {
      await result.current.reload();
    });
    expect(fetcher).toHaveBeenCalledTimes(2);
  });

  it('setData() applies optimistic updates without refetching', async () => {
    const fetcher = vi.fn().mockResolvedValue(1);
    const { result } = renderHook(() => useAsyncData<number>(fetcher, [], false), { wrapper });

    await waitFor(() => expect(result.current.loading).toBe(false));
    await act(async () => {
      result.current.setData((prev) => (prev as number) + 10);
    });
    expect(result.current.data).toBe(11);
    expect(fetcher).toHaveBeenCalledTimes(1);
  });

  it('setData() accepts a direct value', async () => {
    const fetcher = vi.fn().mockResolvedValue(1);
    const { result } = renderHook(() => useAsyncData<number>(fetcher, [], false), { wrapper });

    await waitFor(() => expect(result.current.loading).toBe(false));
    await act(async () => {
      result.current.setData(99);
    });
    expect(result.current.data).toBe(99);
  });
});
