import { describe, it, expect, vi, afterEach } from 'vitest';
import { render, screen, fireEvent, cleanup } from '@testing-library/react';
import ConfirmDialog from './ConfirmDialog';

afterEach(cleanup);

describe('ConfirmDialog', () => {
  it('renders nothing when closed', () => {
    render(
      <ConfirmDialog open={false} title="T" message="M" onConfirm={() => {}} onCancel={() => {}} />,
    );
    expect(screen.queryByRole('alertdialog')).toBeNull();
  });

  it('fires onConfirm and onCancel', () => {
    const onConfirm = vi.fn();
    const onCancel = vi.fn();
    render(
      <ConfirmDialog open title="删除？" message="确认吗" confirmLabel="删除" onConfirm={onConfirm} onCancel={onCancel} />,
    );
    fireEvent.click(screen.getByText('删除'));
    fireEvent.click(screen.getByText('取消'));
    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  it('closes on Escape key', () => {
    const onCancel = vi.fn();
    render(<ConfirmDialog open title="T" message="M" onConfirm={() => {}} onCancel={onCancel} />);
    fireEvent.keyDown(document, { key: 'Escape' });
    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  it('closes on backdrop mousedown', () => {
    const onCancel = vi.fn();
    render(<ConfirmDialog open title="T" message="M" onConfirm={() => {}} onCancel={onCancel} />);
    const overlay = screen.getByRole('alertdialog').parentElement!;
    fireEvent.mouseDown(overlay);
    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  it('exposes alertdialog role with title and description', () => {
    render(<ConfirmDialog open title="危险操作" message="不可撤销" danger onConfirm={() => {}} onCancel={() => {}} />);
    const dlg = screen.getByRole('alertdialog');
    expect(dlg).toHaveAttribute('aria-modal', 'true');
    expect(screen.getByText('危险操作')).toBeTruthy();
    expect(screen.getByText('不可撤销')).toBeTruthy();
  });
});
