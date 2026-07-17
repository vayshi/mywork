import { useState, useCallback, useRef, useEffect } from 'react';
import { listen } from '@tauri-apps/api/event';
import { chatExecute, listChatMessages, clearChatMessages } from '@/services/tauri';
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

/** Detect whether Tauri IPC bridge is available */
function isTauri(): boolean {
  return !!window.__TAURI_INTERNALS__;
}

/** 从后端加载对话历史并转换为前端 ChatMessage 格式。 */
async function loadHistoryFromBackend(): Promise<ChatMessage[]> {
  try {
    const records = await listChatMessages(100);
    if (!records) return [];
    return records
      .filter((r) => r.role === 'user' || r.role === 'assistant')
      .map((r, idx) => ({
        id: r.id,
        role: r.role as 'user' | 'assistant',
        content: r.content,
        timestamp: new Date(r.created_at).getTime() || idx,
      }));
  } catch (e) {
    logger.warn('[chat] loadHistoryFromBackend failed:', e);
    return [];
  }
}

export function useChat(): UseChatReturn {
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  // 初始为 true，防止历史加载期间用户发送消息引发竞态（U4 R9）
  const [isRunning, setIsRunning] = useState(true);
  const streamRef = useRef<string>('');
  // 消息 ID 计数器迁移为实例级 ref，避免模块级可变状态在多实例/HMR 下冲突
  const msgCounterRef = useRef(0);
  const newId = useCallback(() => {
    msgCounterRef.current += 1;
    return `msg-${Date.now()}-${msgCounterRef.current}`;
  }, []);

  // 启动时从后端加载历史对话。完成后释放 isRunning 守卫。
  useEffect(() => {
    if (!isTauri()) {
      // 非 Tauri 环境（浏览器开发）直接释放守卫
      setIsRunning(false);
      return;
    }
    let cancelled = false;
    loadHistoryFromBackend()
      .then((history) => {
        if (cancelled) return;
        if (history.length > 0) {
          setMessages(history);
        }
      })
      .catch((e) => {
        logger.warn('[chat] loadHistoryFromBackend error:', e);
      })
      .finally(() => {
        if (!cancelled) setIsRunning(false);
      });
    return () => {
      cancelled = true;
    };
  }, []);

  // Listen for streaming events from Tauri backend (skip in browser)
  // Throttle setState to avoid high-frequency array allocation during streaming
  const pendingFlush = useRef(false);
  const flushTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(() => {
    if (!isTauri()) return;
    const unlistenStream = listen<string>('chat-stream', (event) => {
      streamRef.current += event.payload;
      if (!pendingFlush.current) {
        pendingFlush.current = true;
        flushTimer.current = setTimeout(() => {
          pendingFlush.current = false;
          setMessages((prev) => {
            const updated = [...prev];
            const last = updated[updated.length - 1];
            if (last && last.role === 'assistant') {
              updated[updated.length - 1] = { ...last, content: streamRef.current };
            }
            return updated;
          });
        }, 50);
      }
    });

    const unlistenClear = listen('chat-clear', () => {
      setMessages([]);
    });

    return () => {
      if (flushTimer.current) clearTimeout(flushTimer.current);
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
    setMessages((prev) => [...prev, userMsg, assistantMsg]);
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
  }, [isRunning]);

  const clearMessages = useCallback(() => {
    setMessages([]);
    if (isTauri()) {
      clearChatMessages().catch((e) => logger.warn('[chat] clearChatMessages failed:', e));
    }
  }, []);

  return { messages, sendMessage, clearMessages, isRunning };
}
