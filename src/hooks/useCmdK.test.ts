import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook } from '@testing-library/react';
import { useCmdK } from '@/hooks/useCmdK';

describe('useCmdK', () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it('calls onOpen when Cmd+K is pressed', () => {
    const onOpen = vi.fn();
    renderHook(() => useCmdK(onOpen));

    const event = new KeyboardEvent('keydown', { metaKey: true, key: 'k' });
    document.dispatchEvent(event);

    expect(onOpen).toHaveBeenCalledTimes(1);
  });

  it('calls onOpen when Ctrl+K is pressed', () => {
    const onOpen = vi.fn();
    renderHook(() => useCmdK(onOpen));

    const event = new KeyboardEvent('keydown', { ctrlKey: true, key: 'k' });
    document.dispatchEvent(event);

    expect(onOpen).toHaveBeenCalledTimes(1);
  });

  it('does not call onOpen for unrelated keys', () => {
    const onOpen = vi.fn();
    renderHook(() => useCmdK(onOpen));

    const event = new KeyboardEvent('keydown', { ctrlKey: true, key: 'a' });
    document.dispatchEvent(event);

    expect(onOpen).not.toHaveBeenCalled();
  });

  it('removes listener on unmount', () => {
    const onOpen = vi.fn();
    const { unmount } = renderHook(() => useCmdK(onOpen));
    unmount();

    const event = new KeyboardEvent('keydown', { metaKey: true, key: 'k' });
    document.dispatchEvent(event);

    expect(onOpen).not.toHaveBeenCalled();
  });
});
