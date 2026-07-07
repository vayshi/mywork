import { useState, useCallback, useRef, useEffect } from 'react';
import { listen } from '@tauri-apps/api/event';
import { chatExecute } from '@/services/tauri';

export interface ChatMessage {
  id: string;
  role: 'user' | 'assistant' | 'system';
  content: string;
  timestamp: number;
}

export interface UseChatReturn {
  messages: ChatMessage[];
  sendMessage: (text: string) => Promise<void>;
  clearMessages: () => void;
  isRunning: boolean;
}

const STORAGE_KEY = 'personal-os-chat-history';

/** Detect whether Tauri IPC bridge is available */
function isTauri(): boolean {
  return !!(window as any).__TAURI_INTERNALS__;
}

function loadHistory(): ChatMessage[] {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    return raw ? JSON.parse(raw) : [];
  } catch {
    return [];
  }
}

function saveHistory(msgs: ChatMessage[]) {
  try {
    // Keep last 50 messages
    const trimmed = msgs.slice(-50);
    localStorage.setItem(STORAGE_KEY, JSON.stringify(trimmed));
  } catch { /* storage full */ }
}

let msgCounter = 0;
function newId() { return `msg-${Date.now()}-${++msgCounter}`; }

export function useChat(): UseChatReturn {
  const [messages, setMessages] = useState<ChatMessage[]>(loadHistory);
  const [isRunning, setIsRunning] = useState(false);
  const streamRef = useRef<string>('');

  // Listen for streaming events from Tauri backend (skip in browser)
  useEffect(() => {
    if (!isTauri()) return;
    const unlistenStream = listen<string>('chat-stream', (event) => {
      streamRef.current += event.payload;
      setMessages((prev) => {
        const updated = [...prev];
        const last = updated[updated.length - 1];
        if (last && last.role === 'assistant') {
          updated[updated.length - 1] = { ...last, content: streamRef.current };
        }
        return updated;
      });
    });

    const unlistenClear = listen('chat-clear', () => {
      setMessages([]);
      localStorage.removeItem(STORAGE_KEY);
    });

    return () => {
      unlistenStream.then((fn) => fn());
      unlistenClear.then((fn) => fn());
    };
  }, []);

  const sendMessage = useCallback(async (text: string) => {
    if (!text.trim() || isRunning) return;

    const userMsg: ChatMessage = {
      id: newId(),
      role: 'user',
      content: text.trim(),
      timestamp: Date.now(),
    };

    const assistantMsg: ChatMessage = {
      id: newId(),
      role: 'assistant',
      content: '',
      timestamp: Date.now(),
    };

    streamRef.current = '';
    setMessages((prev) => {
      const withUserAndAssistant = [...prev, userMsg, assistantMsg];
      saveHistory(withUserAndAssistant);
      return withUserAndAssistant;
    });
    setIsRunning(true);

    try {
      if (isTauri()) {
        await chatExecute(text.trim());
      } else {
        await new Promise((r) => setTimeout(r, 600));
        streamRef.current = '(Browser mode: Tauri backend not available)';
      }
    } catch (e) {
      streamRef.current = `❌ 执行失败: ${e}`;
      setMessages((prev) => {
        const updated = [...prev];
        const last = updated[updated.length - 1];
        if (last && last.role === 'assistant') {
          updated[updated.length - 1] = { ...last, content: streamRef.current };
        }
        return updated;
      });
    }
    setIsRunning(false);
    setMessages((prev) => {
      saveHistory(prev);
      return prev;
    });
  }, [isRunning]);

  const clearMessages = useCallback(() => {
    setMessages([]);
    localStorage.removeItem(STORAGE_KEY);
  }, []);

  return { messages, sendMessage, clearMessages, isRunning };
}
