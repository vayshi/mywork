import { useState, useEffect } from 'react';

type NetworkStatus = 'online' | 'offline' | 'checking';

/**
 * Hook that tracks browser online/offline status.
 * In Tauri, this reflects the OS network state.
 */
export function useNetworkStatus(): { status: NetworkStatus; isOnline: boolean } {
  const [status, setStatus] = useState<NetworkStatus>(
    navigator.onLine ? 'online' : 'offline',
  );

  useEffect(() => {
    function handleOnline() {
      setStatus('online');
    }
    function handleOffline() {
      setStatus('offline');
    }

    window.addEventListener('online', handleOnline);
    window.addEventListener('offline', handleOffline);

    return () => {
      window.removeEventListener('online', handleOnline);
      window.removeEventListener('offline', handleOffline);
    };
  }, []);

  return {
    status,
    isOnline: status === 'online',
  };
}
