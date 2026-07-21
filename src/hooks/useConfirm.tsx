import { useState, useCallback, type ReactNode } from 'react';
import ConfirmDialog from '@/components/common/ConfirmDialog';

/** useConfirm 选项：除 open/onConfirm/onCancel 外的字段 */
export interface ConfirmOptions {
  title: string;
  message: ReactNode;
  confirmLabel?: string;
  cancelLabel?: string;
  /** 危险操作：确认按钮用 error 强调色 */
  danger?: boolean;
  /** 确认中状态：禁用按钮并显示「处理中…」 */
  loading?: boolean;
}

interface ConfirmState {
  options: ConfirmOptions;
  resolve: (ok: boolean) => void;
}

/**
 * Promise 风格的确认弹窗 Hook。
 *
 * 用法示例：
 *   const { confirm, dialog } = useConfirm();
 *   async function handleDelete() {
 *     const ok = await confirm({ title: '删除', message: '确定吗？', danger: true });
 *     if (!ok) return;
 *     // 执行删除
 *   }
 *   // 在 JSX 末尾渲染 {dialog}
 *
 * 内部基于 ConfirmDialog 实现，保留可达性契约（aria-modal、Esc 关闭、Tab 焦点陷阱）。
 */
export function useConfirm() {
  const [state, setState] = useState<ConfirmState | null>(null);

  const confirm = useCallback((options: ConfirmOptions): Promise<boolean> => {
    return new Promise((resolve) => {
      setState({ options, resolve });
    });
  }, []);

  const handleClose = useCallback((ok: boolean) => {
    // 先在 updater 外提取 resolve，避免在 setState updater 内执行副作用（StrictMode 下 updater 会调用两次）
    setState((prev) => {
      if (prev) {
        // 用 microtask 将 resolve 推迟到 updater 之外，保持 updater 纯函数性
        queueMicrotask(() => prev.resolve(ok));
      }
      return null;
    });
  }, []);

  const dialog = state ? (
    <ConfirmDialog
      {...state.options}
      open={true}
      onConfirm={() => handleClose(true)}
      onCancel={() => handleClose(false)}
    />
  ) : null;

  return { confirm, dialog };
}
