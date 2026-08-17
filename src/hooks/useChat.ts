import { useState, useCallback, useRef, useEffect } from 'react';
import { listen } from '@tauri-apps/api/event';
import {
  chatExecute,
  listChatMessages,
  clearChatMessages,
  agentCancel,
  agentSteer,
} from '@/services/tauri';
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
  /** 请求后端取消正在运行的 Agent Loop（P0 停止按钮）。
   *  非阻塞：isRunning 会在后端循环优雅退出后自动释放。 */
  cancelRunning: () => void;
  /** 循环运行中提交补充/纠偏指令（P1 steering）。
   *  本地追加 user 气泡；指令入后端收件箱，下一轮迭代生效。 */
  steerMessage: (text: string) => void;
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

  /** 立即把 streamRef.current 同步到 messages 末尾的 assistant 气泡。
   *  用于流结束、错误、卸载等场景，避免 50ms 节流计时器未触发就丢帧。
   */
  const flushNow = useCallback(() => {
    if (flushTimer.current) {
      clearTimeout(flushTimer.current);
      flushTimer.current = null;
    }
    pendingFlush.current = false;
    setMessages((prev) => {
      const updated = [...prev];
      const last = updated[updated.length - 1];
      if (last && last.role === 'assistant') {
        updated[updated.length - 1] = { ...last, content: streamRef.current };
      }
      return updated;
    });
  }, []);

  useEffect(() => {
    if (!isTauri()) return;
    const unlistenStream = listen<string>('chat-stream', (event) => {
      streamRef.current += event.payload;
      if (!pendingFlush.current) {
        pendingFlush.current = true;
        flushTimer.current = setTimeout(() => {
          pendingFlush.current = false;
          flushTimer.current = null;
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
        // 流结束后强制同步 flush 一次，确保 50ms 计时器中未落盘的最后帧写入 UI
        flushNow();
      } else {
        await new Promise((r) => setTimeout(r, 600));
        streamRef.current = '(Browser mode: Tauri backend not available)';
        // 浏览器兜底：原先只写 streamRef 从不 setMessages，导致 assistant 气泡恒为空
        setMessages((prev) => {
          const updated = [...prev];
          const last = updated[updated.length - 1];
          if (last && last.role === 'assistant') {
            updated[updated.length - 1] = { ...last, content: streamRef.current };
          }
          return updated;
        });
      }
    } catch (e) {
      logger.error('[chat] sendMessage failed:', e);
      // 错误分支：清除 pending 计时器，避免 stale flush 覆盖错误信息
      if (flushTimer.current) {
        clearTimeout(flushTimer.current);
        flushTimer.current = null;
        pendingFlush.current = false;
      }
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
  }, [isRunning, flushNow]);

  const clearMessages = useCallback(() => {
    setMessages([]);
    if (isTauri()) {
      clearChatMessages().catch((e) => logger.warn('[chat] clearChatMessages failed:', e));
    }
  }, []);

  /** P0：请求取消正在运行的 Agent Loop（停止按钮）。
   *  非阻塞调用；后端循环在最近检查点退出后 sendMessage 的 promise resolve，
   *  isRunning 随之释放，无需前端本地改状态。 */
  const cancelRunning = useCallback(() => {
    if (!isRunning || !isTauri()) return;
    logger.info('[chat] cancelRunning requested');
    agentCancel().catch((e) => logger.warn('[chat] agentCancel failed:', e));
  }, [isRunning]);

  /** P1：循环运行中提交 steering 指令（本地回显 + 入后端收件箱）。
   *  不改变 isRunning（循环仍在跑）；后端在下一轮迭代头部合并并 emit 确认。 */
  const steerMessage = useCallback(
    (text: string) => {
      const trimmed = text.trim();
      if (!trimmed || !isRunning || !isTauri()) return;
      setMessages((prev) => [
        ...prev,
        { id: `steer-${Date.now()}-${msgCounterRef.current++}`, role: 'user', content: trimmed, timestamp: Date.now() },
      ]);
      logger.info('[chat] steering message queued');
      agentSteer(trimmed).catch((e) => logger.warn('[chat] agentSteer failed:', e));
    },
    [isRunning],
  );

  return { messages, sendMessage, clearMessages, isRunning, cancelRunning, steerMessage };
}
