import { useState, useCallback, useRef, useEffect } from 'react';
import { listen } from '@tauri-apps/api/event';
import { chatExecute } from '@/services/tauri';
import { logger } from '../utils/logger';

interface ChatMessage {
  id: string;
  role: 'user' | 'assistant' | 'system';
  content: string;
  timestamp: number;
}

interface UseChatReturn {
  messages: ChatMessage[];
  sendMessage: (text: string) => Promise<void>;
  clearMessages: () => void;
  isRunning: boolean;
}

const STORAGE_KEY = 'personal-os-chat-history';

/** Detect whether Tauri IPC bridge is available */
function isTauri(): boolean {
  return !!window.__TAURI_INTERNALS__;
}

function loadHistory(): ChatMessage[] {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    return raw ? JSON.parse(raw) : [];
  } catch (e) {
    logger.warn('[chat] loadHistory skipped:', e);
    return [];
  }
}

function saveHistory(msgs: ChatMessage[]) {
  try {
    // Keep last 50 messages
    const trimmed = msgs.slice(-50);
    localStorage.setItem(STORAGE_KEY, JSON.stringify(trimmed));
  } catch (e) { logger.warn('[chat] saveHistory skipped:', e); }
}

export function useChat(): UseChatReturn {
  const [messages, setMessages] = useState<ChatMessage[]>(loadHistory);
  const [isRunning, setIsRunning] = useState(false);
  const streamRef = useRef<string>('');
  // 消息 ID 计数器迁移为实例级 ref，避免模块级可变状态在多实例/HMR 下冲突
  const msgCounterRef = useRef(0);
  const newId = useCallback(() => {
    msgCounterRef.current += 1;
    return `msg-${Date.now()}-${msgCounterRef.current}`;
  }, []);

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
      logger.error('[chat] sendMessage failed:', e);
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
