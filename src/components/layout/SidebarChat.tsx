import { useState, useRef, useEffect } from 'react';
import { useChat } from '@/hooks/useChat';

// Inline send icon
function SendIcon() {
  return (
    <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="2">
      <line x1="22" y1="2" x2="11" y2="13" />
      <polygon points="22 2 15 22 11 13 2 9 22 2" />
    </svg>
  );
}

export default function SidebarChat() {
  const { messages, sendMessage, clearMessages, isRunning } = useChat();
  const [input, setInput] = useState('');
  const messagesEndRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  // Auto-scroll to bottom
  useEffect(() => {
    messagesEndRef.current?.scrollIntoView({ behavior: 'smooth' });
  }, [messages]);

  async function handleSend() {
    if (!input.trim() || isRunning) return;
    const text = input;
    setInput('');

    if (text.trim() === '/clear') {
      clearMessages();
      return;
    }

    await sendMessage(text);
  }

  function handleKeyDown(e: React.KeyboardEvent) {
    if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      handleSend();
    }
  }

  // Helper to render message content with basic markdown-like formatting
  function renderContent(content: string) {
    return content.split('\n').map((line, i) => (
      <span key={i}>
        {line}
        {i < content.split('\n').length - 1 && <br />}
      </span>
    ));
  }

  return (
    <div className="sidebar-chat">
      <div className="chat-header">
        <span className="status">
          {isRunning ? 'Running...' : 'Local Agent Ready'}
        </span>
        <div style={{ display: 'flex', gap: 4 }}>
          <button
            className="btn-icon-sm"
            onClick={clearMessages}
            title="清除对话"
            style={{ fontSize: 11 }}
          >
            ✕
          </button>
        </div>
      </div>

      <div className="chat-messages" ref={messagesEndRef}>
        {messages.length === 0 && (
          <div className="chat-msg ai">
            System initialized. Connected to SQLite and Local FS.
            <br />Type `/help` to see available commands.
          </div>
        )}
        {messages.map((msg) => (
          <div key={msg.id} className={`chat-msg ${msg.role}`}>
            {renderContent(msg.content || (msg.role === 'assistant' && isRunning ? '...' : ''))}
          </div>
        ))}
        <div ref={messagesEndRef} />
      </div>

      <div className="chat-input-area">
        <div className="chat-input-wrapper">
          <input
            ref={inputRef}
            type="text"
            placeholder="输入指令 (e.g. /help)..."
            value={input}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={handleKeyDown}
            disabled={isRunning}
          />
          <button onClick={handleSend} disabled={isRunning}>
            <SendIcon />
          </button>
        </div>
      </div>
    </div>
  );
}
