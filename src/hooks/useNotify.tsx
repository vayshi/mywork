import { useState, useCallback, createContext, useContext, useRef, useEffect } from 'react';
import type { ReactNode } from 'react';

interface Notification {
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

export function NotifyProvider({ children }: { children: ReactNode }) {
  const [notifications, setNotifications] = useState<Notification[]>([]);
  // 通知 ID 计数器迁移为实例级 ref，避免模块级可变状态在多实例/HMR 下冲突
  const idCounterRef = useRef(0);
  // setTimeout 定时器集合，用于卸载时清理，避免卸载后仍执行 setState
  const timersRef = useRef<Set<ReturnType<typeof setTimeout>>>(new Set());

  const notify = useCallback((message: string, type: Notification['type'] = 'info') => {
    idCounterRef.current += 1;
    const id = `n-${idCounterRef.current}`;
    setNotifications((prev) => [...prev, { id, message, type }]);
    const timer = setTimeout(() => {
      setNotifications((prev) => prev.filter((n) => n.id !== id));
      timersRef.current.delete(timer);
    }, 4000);
    timersRef.current.add(timer);
  }, []);

  // 卸载时清理所有未触发的定时器，避免组件卸载后仍执行 setState
  useEffect(() => {
    return () => {
      timersRef.current.forEach(clearTimeout);
      timersRef.current.clear();
    };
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
