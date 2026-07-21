import { useState, useRef, useCallback, useEffect } from 'react';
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
  const { notify } = useNotify();

  // 保持 saveFn 引用最新，避免 useCallback 依赖重建
  useEffect(() => {
    saveFnRef.current = saveFn;
  }, [saveFn]);

  /** 清理「已保存」状态回退定时器。 */
  const clearSavedTimer = useCallback(() => {
    if (savedClearRef.current) {
      clearTimeout(savedClearRef.current);
      savedClearRef.current = null;
    }
  }, []);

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
    setSaveState('saving');
    saveFnRef
      .current(draft)
      .then(() => {
        setSaveState('saved');
        clearSavedTimer();
        savedClearRef.current = setTimeout(() => setSaveState('idle'), SAVED_DISPLAY_MS);
      })
      .catch((e) => {
        logger.error('[useDebounceSave] flush failed:', e);
        notify(`保存失败: ${e}`);
        setSaveState('idle');
      });
  }, [clearSavedTimer, notify]);

  /** 调度一次延迟保存（草稿变更时调用）。 */
  const schedule = useCallback(
    (draft: T) => {
      pendingDraftRef.current = draft;
      setSaveState('saving');
      if (timerRef.current) clearTimeout(timerRef.current);
      timerRef.current = setTimeout(() => {
        timerRef.current = null;
        const d = pendingDraftRef.current;
        pendingDraftRef.current = null;
        if (d === null) return;
        saveFnRef
          .current(d)
          .then(() => {
            setSaveState('saved');
            clearSavedTimer();
            savedClearRef.current = setTimeout(() => setSaveState('idle'), SAVED_DISPLAY_MS);
          })
          .catch((e) => {
            logger.error('[useDebounceSave] save failed:', e);
            notify(`保存失败: ${e}`);
            setSaveState('idle');
          });
      }, DEBOUNCE_MS);
    },
    [clearSavedTimer, notify],
  );

  // 卸载时清理所有定时器
  useEffect(() => {
    return () => {
      if (timerRef.current) clearTimeout(timerRef.current);
      if (savedClearRef.current) clearTimeout(savedClearRef.current);
    };
  }, []);

  return { saveState, schedule, flush, cancel };
}
