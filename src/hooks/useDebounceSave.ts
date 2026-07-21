import { useState, useRef, useCallback, useEffect, useMemo } from 'react';
import { useNotify } from './useNotify';
import { logger } from '../utils/logger';

/** 保存状态指示器。 */
export type SaveState = 'idle' | 'saving' | 'saved';

const DEBOUNCE_MS = 1500;
const SAVED_DISPLAY_MS = 2500;

/**
 * Debounce 自动保存 Hook：封装「草稿变更 -> 延迟保存 -> 状态反馈」通用流程。
 *
 * 设计目标：消除 MemoryModule / SkillsModule 中重复的 scheduleXxxSave 样板。
 * 每个 CRUD 实体类型（learnings / decisions / strategy_docs / skills）调用此 Hook
 * 即可获得独立的 saveState + debounce 定时器管理，无需手动维护 ref 与 timer。
 *
 * @param saveFn 实际执行保存的异步函数（接收当前草稿）
 * @returns { saveState, schedule, flush, cancel }
 *   - saveState: 当前保存状态（idle / saving / saved）
 *   - schedule: 调度一次延迟保存（草稿变更时调用）
 *   - flush: 立即执行待保存的草稿（切换选中项 / 卸载前调用）
 *   - cancel: 取消待保存的定时器（不执行保存）
 */
export function useDebounceSave<T>(
  saveFn: (draft: T) => Promise<void>,
): {
  saveState: SaveState;
  schedule: (draft: T) => void;
  flush: () => void;
  cancel: () => void;
} {
  const [saveState, setSaveState] = useState<SaveState>('idle');
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const savedClearRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const pendingDraftRef = useRef<T | null>(null);
  const saveFnRef = useRef(saveFn);
  const mountedRef = useRef(true);
  // 同步镜像 saveState, 供 schedule/flush 内 no-op guard 读取最新值,
  // 避免连续键入时 setState('saving') 重复触发不必要重渲染。
  const saveStateRef = useRef<SaveState>('idle');
  const { notify } = useNotify();

  // 保持 saveFn 引用最新，避免 useCallback 依赖重建
  useEffect(() => {
    saveFnRef.current = saveFn;
  }, [saveFn]);

  // 同步 saveState 到 ref, 供 setState 前的 no-op guard 读取
  useEffect(() => {
    saveStateRef.current = saveState;
  }, [saveState]);

  /** 清理「已保存」状态回退定时器。 */
  const clearSavedTimer = useCallback(() => {
    if (savedClearRef.current) {
      clearTimeout(savedClearRef.current);
      savedClearRef.current = null;
    }
  }, []);

  /** 若当前非 saving 态则切换到 saving, 同时更新 ref 避免重复 setState。 */
  const markSaving = useCallback(() => {
    if (saveStateRef.current !== 'saving') {
      setSaveState('saving');
      saveStateRef.current = 'saving';
    }
  }, []);

  /** 统一处理 saveFn 的 then/catch: 状态机 saving -> saved/idle + 失败提示。 */
  const handleSaveResult = useCallback(
    (promise: Promise<void>) => {
      promise
        .then(() => {
          if (!mountedRef.current) return;
          setSaveState('saved');
          saveStateRef.current = 'saved';
          clearSavedTimer();
          savedClearRef.current = setTimeout(() => {
            if (mountedRef.current) {
              setSaveState('idle');
              saveStateRef.current = 'idle';
            }
          }, SAVED_DISPLAY_MS);
        })
        .catch((e) => {
          if (!mountedRef.current) return;
          logger.error('[useDebounceSave] save failed:', e);
          notify(`保存失败: ${e}`);
          setSaveState('idle');
          saveStateRef.current = 'idle';
        });
    },
    [clearSavedTimer, notify],
  );

  /** 取消待保存的 debounce 定时器。 */
  const cancel = useCallback(() => {
    if (timerRef.current) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    pendingDraftRef.current = null;
  }, []);

  /** 立即执行待保存的草稿（跳过 debounce 等待）。 */
  const flush = useCallback(() => {
    if (!timerRef.current || pendingDraftRef.current === null) return;
    clearTimeout(timerRef.current);
    timerRef.current = null;
    const draft = pendingDraftRef.current;
    pendingDraftRef.current = null;
    markSaving();
    handleSaveResult(saveFnRef.current(draft));
  }, [handleSaveResult, markSaving]);

  /** 调度一次延迟保存（草稿变更时调用）。 */
  const schedule = useCallback(
    (draft: T) => {
      pendingDraftRef.current = draft;
      markSaving();
      if (timerRef.current) clearTimeout(timerRef.current);
      timerRef.current = setTimeout(() => {
        timerRef.current = null;
        const d = pendingDraftRef.current;
        pendingDraftRef.current = null;
        if (d === null) return;
        handleSaveResult(saveFnRef.current(d));
      }, DEBOUNCE_MS);
    },
    [handleSaveResult, markSaving],
  );

  // 卸载时清理所有定时器并标记已卸载，防止异步回调 setState
  useEffect(() => {
    return () => {
      mountedRef.current = false;
      if (timerRef.current) clearTimeout(timerRef.current);
      if (savedClearRef.current) clearTimeout(savedClearRef.current);
    };
  }, []);

  // 使用 useMemo 稳定返回引用，避免消费方 useEffect 因对象引用变化导致死循环
  return useMemo(() => ({ saveState, schedule, flush, cancel }), [saveState, schedule, flush, cancel]);
}
