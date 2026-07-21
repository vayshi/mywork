import { useState, useEffect, useCallback, useRef } from 'react';
import { useNotify } from './useNotify';

interface AsyncState<T> {
  data: T;
  loading: boolean;
  error: string | null;
}

/**
 * Generic async data hook — replaces the repetitive
 * useState + useEffect + try/catch { /* ignore *‍/ } pattern
 * that appears in 7 modules.
 *
 * @param fetcher  async function returning data
 * @param deps     dependency array (like useEffect deps)
 * @param showError whether to call useNotify() on errors
 * @param fallback safe default value returned when fetcher fails or hasn't loaded yet
 */
export function useAsyncData<T>(
  fetcher: () => Promise<T>,
  deps: unknown[] = [],
  showError = false,
  fallback?: T,
) {
  const [state, setState] = useState<AsyncState<T>>({
    data: (fallback ?? null) as unknown as T,
    loading: true,
    error: null,
  });
  const fetcherRef = useRef(fetcher);
  fetcherRef.current = fetcher;
  const { notify } = useNotify();
  // 每次请求递增 runId，旧请求 resolve 时若 runId 不匹配则丢弃结果。
  // 修复单一 cancelledRef 布尔守卫竞态：deps 变化时 cleanup 置 true 后新一轮立即置 false，
  // 导致上一轮未 resolve 的 fetch 用旧数据覆盖新数据。
  const runIdRef = useRef(0);

  const execute = useCallback(async () => {
    const myRunId = ++runIdRef.current;
    setState((s) => ({ ...s, loading: true, error: null }));
    try {
      const result = await fetcherRef.current();
      // 仅当本次请求仍是最新一轮时才写入状态
      if (runIdRef.current === myRunId) {
        setState({ data: result, loading: false, error: null });
      }
    } catch (e) {
      if (runIdRef.current === myRunId) {
        const msg = String(e);
        setState((s) => ({ ...s, loading: false, error: msg }));
        if (showError) notify(msg);
      }
    }
  // eslint-disable-next-line react-hooks/exhaustive-deps -- deps is a user-provided array parameter; fetcherRef prevents stale closures
  }, deps);

  useEffect(() => {
    execute();
    return () => {
      // 卸载/依赖变更时使当前 runId 失效，丢弃未 resolve 的请求
      runIdRef.current += 1;
    };
  }, [execute]);

  return {
    ...state,
    reload: execute,
    /** Direct setter for optimistic updates after CUD operations */
    setData: useCallback(
      (updater: T | ((prev: T) => T)) =>
        setState((s) => ({
          ...s,
          data: typeof updater === 'function' ? (updater as (prev: T) => T)(s.data) : updater,
        })),
      [],
    ),
  };
}
