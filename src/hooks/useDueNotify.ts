import { useEffect, useRef } from 'react';
import { sendNotification, isPermissionGranted, requestPermission } from '@tauri-apps/plugin-notification';
import { getDueTasks } from '@/services/tauri';
import { logger } from '@/utils/logger';
import { todayKey } from '@/utils/date';
import type { DueTask } from '@/types';

const CHECK_INTERVAL_MS = 5 * 60 * 1000; // 5 分钟轮询一次

/**
 * P2-1 全局到期桌面通知。
 *
 * 挂载在 App 根，应用运行期间每 5 分钟轮询一次 `getDueTasks`，
 * 对「今日到期 / 逾期」且未完成的任务弹系统通知。
 *
 * 去重策略：key = `${taskId}@${today}` 存入 ref Set，
 * 同一天同一条任务只弹一次；跨天（仍逾期且未完成）次日会再提醒一次，
 * 符合「每天上班该看到逾期」的预期。应用重启会重新评估（合理）。
 */
export function useDueNotify() {
  const notified = useRef<Set<string>>(new Set());

  useEffect(() => {
    let cancelled = false;
    let timer: ReturnType<typeof setInterval> | undefined;

    const check = async () => {
      try {
        const tasks: DueTask[] = await getDueTasks();
        const today = todayKey();
        for (const t of tasks) {
          const due = (t.due_date || '').slice(0, 10);
          if (!due) continue;
          const key = `${t.id}@${today}`;
          if (notified.current.has(key)) continue;
          notified.current.add(key);

          const overdueDays = Math.max(
            0,
            Math.round((Date.parse(today) - Date.parse(due)) / 86400000),
          );
          const isOverdue = due < today;
          const title = isOverdue
            ? `已逾期 ${overdueDays} 天 · ${t.project_name}`
            : `今日到期 · ${t.project_name}`;
          await sendNotification({ title, body: t.title });
        }
      } catch (e) {
        // 权限未授予 or 插件不可用 → 静默忽略，不阻塞应用
        logger.warn('[useDueNotify] skipped:', e);
      }
    };

    (async () => {
      let granted = false;
      try {
        granted = await isPermissionGranted();
        if (!granted) {
          const res = await requestPermission();
          granted = res === 'granted';
        }
      } catch {
        granted = false;
      }
      if (!granted || cancelled) return;
      await check();
      if (cancelled) return;
      timer = setInterval(check, CHECK_INTERVAL_MS);
    })();

    return () => {
      cancelled = true;
      if (timer) clearInterval(timer);
    };
  }, []);
}
