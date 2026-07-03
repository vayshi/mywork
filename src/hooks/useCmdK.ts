import { useEffect, useCallback } from 'react';

/**
 * Hook that listens for Cmd+K / Ctrl+K to toggle a callback.
 */
export function useCmdK(onOpen: () => void) {
  const handler = useCallback(
    (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key === 'k') {
        e.preventDefault();
        onOpen();
      }
    },
    [onOpen],
  );

  useEffect(() => {
    document.addEventListener('keydown', handler);
    return () => document.removeEventListener('keydown', handler);
  }, [handler]);
}
