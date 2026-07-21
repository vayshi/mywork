import { useState, useRef, useEffect, useCallback } from 'react';

/**
 * 自动消失的提示消息 Hook。
 *
 * 替换 SettingsModule 等组件中散落的 `setTimeout(() => setMsg(''), N)` 反模式：
 * - 每次 `setMessage` 自动安排清除定时器；
 * - 新消息会重置前一个定时器（不会提前清掉新消息）；
 * - 组件卸载时统一清理，避免「卸载后仍 setState」的 React 警告与内存泄漏。
 *
 * @param timeout 自动清除毫秒数，默认 3000。
 * @returns [message, setMessage] —— 与 useState 类似，但 message 会在 timeout 后自动清空。
 */
export function useTimedMessage(
  timeout = 3000,
): [string, (msg: string) => void] {
  const [message, setMessage] = useState('');
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const clearTimer = useCallback(() => {
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
  }, []);

  const set = useCallback(
    (msg: string) => {
      clearTimer();
      setMessage(msg);
      if (msg) {
        timerRef.current = setTimeout(() => {
          setMessage('');
          timerRef.current = null;
        }, timeout);
      }
    },
    [clearTimer, timeout],
  );

  // 卸载时清理挂起的定时器
  useEffect(() => clearTimer, [clearTimer]);

  return [message, set];
}
