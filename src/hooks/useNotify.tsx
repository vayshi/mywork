import { useState, useCallback, createContext, useContext } from 'react';
import type { ReactNode } from 'react';

export interface Notification {
  id: string;
  message: string;
  type: 'info' | 'success' | 'error';
}

interface NotifyContextType {
  notify: (message: string, type?: Notification['type']) => void;
  notifications: Notification[];
}

const NotifyContext = createContext<NotifyContextType>({
  notify: () => {},
  notifications: [],
});

let idCounter = 0;

export function NotifyProvider({ children }: { children: ReactNode }) {
  const [notifications, setNotifications] = useState<Notification[]>([]);

  const notify = useCallback((message: string, type: Notification['type'] = 'error') => {
    const id = `n-${++idCounter}`;
    setNotifications((prev) => [...prev, { id, message, type }]);
    setTimeout(() => {
      setNotifications((prev) => prev.filter((n) => n.id !== id));
    }, 4000);
  }, []);

  return (
    <NotifyContext.Provider value={{ notify, notifications }}>
      {children}
      {/* Toast container */}
      <div className="toast-container">
        {notifications.map((n) => (
          <div key={n.id} className={`toast toast-${n.type}`}>
            {n.type === 'error' && '❌ '}
            {n.type === 'success' && '✅ '}
            {n.type === 'info' && 'ℹ️ '}
            {n.message}
          </div>
        ))}
      </div>
    </NotifyContext.Provider>
  );
}

export function useNotify() {
  return useContext(NotifyContext);
}
