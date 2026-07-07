import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook, act } from '@testing-library/react';
import { useChat } from '@/hooks/useChat';

// Mock @tauri-apps/api/event
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(() => Promise.resolve(() => {})),
}));

// Mock @tauri-apps/api/core
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(() => Promise.resolve()),
}));

// Mock @/services/tauri
vi.mock('@/services/tauri', () => ({
  chatExecute: vi.fn(() => Promise.resolve()),
}));

describe('useChat', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it('should start with empty messages', () => {
    const { result } = renderHook(() => useChat());
    expect(result.current.messages).toEqual([]);
    expect(result.current.isRunning).toBe(false);
  });

  it('should add user and assistant messages on send', async () => {
    const { result } = renderHook(() => useChat());

    await act(async () => {
      await result.current.sendMessage('hello');
    });

    expect(result.current.messages.length).toBe(2);
    expect(result.current.messages[0].role).toBe('user');
    expect(result.current.messages[0].content).toBe('hello');
    expect(result.current.messages[1].role).toBe('assistant');
  });

  it('should not send empty messages', async () => {
    const { result } = renderHook(() => useChat());

    await act(async () => {
      await result.current.sendMessage('');
    });

    expect(result.current.messages.length).toBe(0);
  });

  it('should not send whitespace-only messages', async () => {
    const { result } = renderHook(() => useChat());

    await act(async () => {
      await result.current.sendMessage('   ');
    });

    expect(result.current.messages.length).toBe(0);
  });

  it('should clear messages', async () => {
    const { result } = renderHook(() => useChat());

    await act(async () => {
      await result.current.sendMessage('test');
    });

    expect(result.current.messages.length).toBe(2);

    act(() => {
      result.current.clearMessages();
    });

    expect(result.current.messages.length).toBe(0);
  });

  it('should persist messages to localStorage', async () => {
    const { result } = renderHook(() => useChat());

    await act(async () => {
      await result.current.sendMessage('persist me');
    });

    const stored = localStorage.getItem('personal-os-chat-history');
    expect(stored).toBeTruthy();
    const parsed = JSON.parse(stored!);
    expect(parsed.length).toBe(2);
    expect(parsed[0].content).toBe('persist me');
  });

  it('should load history from localStorage on init', () => {
    const history = [
      { id: '1', role: 'user', content: 'old msg', timestamp: 1000 },
      { id: '2', role: 'assistant', content: 'old reply', timestamp: 1001 },
    ];
    localStorage.setItem('personal-os-chat-history', JSON.stringify(history));

    const { result } = renderHook(() => useChat());
    expect(result.current.messages.length).toBe(2);
    expect(result.current.messages[0].content).toBe('old msg');
  });

  it('should trim history to 50 messages', async () => {
    // Pre-populate localStorage with 48 messages
    const history = Array.from({ length: 48 }, (_, i) => ({
      id: `msg-${i}`,
      role: 'user' as const,
      content: `message ${i}`,
      timestamp: 1000 + i,
    }));
    localStorage.setItem('personal-os-chat-history', JSON.stringify(history));

    const { result } = renderHook(() => useChat());
    expect(result.current.messages.length).toBe(48);

    // Send 3 more messages (total 50+2 = 52, should trim to 50)
    for (let i = 0; i < 3; i++) {
      await act(async () => {
        await result.current.sendMessage(`new ${i}`);
      });
    }

    const stored = JSON.parse(localStorage.getItem('personal-os-chat-history')!);
    expect(stored.length).toBe(50);
  }, 10000);

  it('should generate unique message ids', async () => {
    const { result } = renderHook(() => useChat());

    await act(async () => {
      await result.current.sendMessage('first');
    });

    await act(async () => {
      await result.current.sendMessage('second');
    });

    const ids = result.current.messages.map((m) => m.id);
    const uniqueIds = new Set(ids);
    expect(uniqueIds.size).toBe(ids.length);
  });

  it('should set isRunning to false after send completes', async () => {
    const { result } = renderHook(() => useChat());

    await act(async () => {
      await result.current.sendMessage('test');
    });

    expect(result.current.isRunning).toBe(false);
  });

  it('should handle send error gracefully', async () => {
    const { chatExecute } = await import('@/services/tauri');
    vi.mocked(chatExecute).mockRejectedValueOnce(new Error('network error'));

    const { result } = renderHook(() => useChat());

    await act(async () => {
      await result.current.sendMessage('test');
    });

    expect(result.current.messages.length).toBe(2);
    expect(result.current.messages[1].role).toBe('assistant');
    expect(result.current.isRunning).toBe(false);
  });
});
