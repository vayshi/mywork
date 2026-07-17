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
  const cancelledRef = useRef(false);
  const fetcherRef = useRef(fetcher);
  fetcherRef.current = fetcher;
  const { notify } = useNotify();

  const execute = useCallback(async () => {
    cancelledRef.current = false;
    setState((s) => ({ ...s, loading: true, error: null }));
    try {
      const result = await fetcherRef.current();
      if (!cancelledRef.current) {
        setState({ data: result, loading: false, error: null });
      }
    } catch (e) {
      if (!cancelledRef.current) {
        const msg = String(e);
        setState((s) => ({ ...s, loading: false, error: msg }));
        if (showError) notify(msg);
      }
    }
  // eslint-disable-next-line react-hooks/exhaustive-deps -- deps is a user-provided array parameter; fetcherRef prevents stale closures
  }, deps);

  useEffect(() => {
    cancelledRef.current = false;
    execute();
    return () => {
      cancelledRef.current = true;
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
