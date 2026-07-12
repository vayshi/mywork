import { useEffect, useRef, type ReactNode } from 'react';
import { createPortal } from 'react-dom';

export interface ConfirmDialogProps {
  open: boolean;
  title: string;
  message: ReactNode;
  /** 确认按钮文字，默认「确认」 */
  confirmLabel?: string;
  /** 取消按钮文字，默认「取消」 */
  cancelLabel?: string;
  /** 危险操作：确认按钮用 error 强调色，提示用户这是不可逆动作 */
  danger?: boolean;
  /** 确认中状态：禁用按钮并显示「处理中…」 */
  loading?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

/**
 * 通用确认弹窗。
 *
 * 可达性契约（human-centered）：
 * - role="alertdialog" + aria-modal，屏幕阅读器自动播报
 * - 打开即聚焦「确认/取消」中的合理默认，键盘可全程操作
 * - Esc 关闭、点击遮罩关闭、Tab 在弹窗内焦点陷阱（不会跑到背后界面）
 * - 不依赖颜色单独传递信息：danger 同时有图标与文字
 */
export default function ConfirmDialog({
  open,
  title,
  message,
  confirmLabel = '确认',
  cancelLabel = '取消',
  danger = false,
  loading = false,
  onConfirm,
  onCancel,
}: ConfirmDialogProps) {
  const modalRef = useRef<HTMLDivElement>(null);
  const confirmRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        onCancel();
        return;
      }
      if (e.key === 'Tab') {
        const focusables = modalRef.current?.querySelectorAll<HTMLElement>(
          'button:not([disabled]), [href], input, select, textarea',
        );
        if (!focusables || focusables.length === 0) return;
        const first = focusables[0];
        const last = focusables[focusables.length - 1];
        if (e.shiftKey && document.activeElement === first) {
          e.preventDefault();
          last.focus();
        } else if (!e.shiftKey && document.activeElement === last) {
          e.preventDefault();
          first.focus();
        }
      }
    };
    document.addEventListener('keydown', onKey);
    // 打开后聚焦确认按钮（危险操作聚焦取消更稳妥，避免误触）
    const t = window.setTimeout(() => {
      if (danger) {
        modalRef.current
          ?.querySelector<HTMLButtonElement>('.modal-btn.cancel')
          ?.focus();
      } else {
        confirmRef.current?.focus();
      }
    }, 0);
    return () => {
      document.removeEventListener('keydown', onKey);
      window.clearTimeout(t);
    };
  }, [open, onCancel, danger]);

  if (!open) return null;

  return createPortal(
    <div
      className="modal-overlay"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onCancel();
      }}
    >
      <div
        className={`modal${danger ? ' danger' : ''}`}
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="modal-title"
        aria-describedby="modal-desc"
        ref={modalRef}
      >
        <div className="modal-header">
          {danger && <span className="modal-icon" aria-hidden="true">⚠️</span>}
          <h3 id="modal-title" className="modal-title">
            {title}
          </h3>
        </div>
        <div id="modal-desc" className="modal-message">
          {message}
        </div>
        <div className="modal-actions">
          <button
            type="button"
            className="modal-btn cancel"
            onClick={onCancel}
            disabled={loading}
          >
            {cancelLabel}
          </button>
          <button
            type="button"
            ref={confirmRef}
            className={`modal-btn confirm${danger ? ' danger' : ''}`}
            onClick={onConfirm}
            disabled={loading}
          >
            {loading ? '处理中…' : confirmLabel}
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
}
