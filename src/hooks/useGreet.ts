import { useEffect, useState } from 'react';
import { greet } from '@/services/tauri';

/**
 * Simple hook that calls the greet command on mount
 * to verify the Tauri IPC link is working.
 */
export function useGreet(name: string) {
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    greet(name)
      .then(setMessage)
      .catch((e: unknown) => setError(String(e)));
  }, [name]);

  return { message, error };
}
