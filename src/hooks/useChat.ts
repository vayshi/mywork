import { useState, useCallback, useRef, useEffect } from 'react';
import { listen } from '@tauri-apps/api/event';
import { invoke } from '@tauri-apps/api/core';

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

  // Listen for streaming events from Tauri backend
  useEffect(() => {
    const unlisten = listen<string>('chat-stream', (event) => {
      streamRef.current += event.payload;
      // Update the last assistant message
      setMessages((prev) => {
        const updated = [...prev];
        const last = updated[updated.length - 1];
        if (last && last.role === 'assistant') {
          updated[updated.length - 1] = { ...last, content: streamRef.current };
        }
        return updated;
      });
    });

    return () => {
      unlisten.then((fn) => fn());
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
      const updated = [...prev, userMsg, assistantMsg];
      saveHistory(updated);
      return updated;
    });
    setIsRunning(true);

    try {
      await invoke('chat_execute', { message: text.trim() });
    } catch (e) {
      // Append error to the assistant message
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
    saveHistory([...messages, userMsg, { ...assistantMsg, content: streamRef.current }]);
  }, [isRunning, messages]);

  const clearMessages = useCallback(() => {
    setMessages([]);
    localStorage.removeItem(STORAGE_KEY);
  }, []);

  return { messages, sendMessage, clearMessages, isRunning };
}
