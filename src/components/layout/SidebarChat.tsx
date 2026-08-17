import { useState, useRef, useEffect } from 'react';
import { useChat } from '@/hooks/useChat';
import { createLearning } from '@/services/tauri';
import { useNotify } from '@/hooks/useNotify';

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
  const { messages, sendMessage, clearMessages, isRunning, cancelRunning, steerMessage } =
    useChat();
  const { notify } = useNotify();
  const [input, setInput] = useState('');
  const messagesEndRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);

  // 收藏表单状态：当前展开的消息 id、标题、内容、提交中标记
  const [collectOpenId, setCollectOpenId] = useState<string | null>(null);
  const [collectTitle, setCollectTitle] = useState('');
  const [collectContent, setCollectContent] = useState('');
  const [collectSaving, setCollectSaving] = useState(false);

  // Auto-scroll to bottom
  useEffect(() => {
    messagesEndRef.current?.scrollIntoView({ behavior: 'smooth' });
  }, [messages]);

  async function handleSend() {
    if (!input.trim()) return;
    const text = input;
    setInput('');

    // P1 steering：Agent 运行中，输入分流为补充指令（不新开轮次）
    if (isRunning) {
      steerMessage(text);
      return;
    }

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
    const lines = content.split('\n');
    return lines.map((line, i) => (
      <span key={i}>
        {line}
        {i < lines.length - 1 && <br />}
      </span>
    ));
  }

  // 从 AI 消息内容提取标题：取首行，超过 50 字符则截断
  function extractTitle(content: string): string {
    const trimmed = content.trim();
    if (!trimmed) return '';
    const firstLine = trimmed.split('\n')[0].trim();
    return firstLine.length <= 50 ? firstLine : firstLine.slice(0, 50);
  }

  // 打开指定消息的收藏表单，预填标题与内容
  function openCollect(msgId: string, content: string) {
    setCollectOpenId(msgId);
    setCollectTitle(extractTitle(content));
    setCollectContent(content);
  }

  // 关闭收藏表单并清空输入
  function closeCollect() {
    setCollectOpenId(null);
    setCollectTitle('');
    setCollectContent('');
  }

  // 确认收藏：调用 createLearning 落库，成功后提示并关闭表单
  async function handleConfirmCollect() {
    if (!collectOpenId) return;
    const title = collectTitle.trim();
    const content = collectContent.trim();
    if (!title || !content) return;
    setCollectSaving(true);
    try {
      await createLearning(title, content, 'chat');
      notify('已收藏到记忆库', 'success');
      closeCollect();
    } catch (e) {
      notify(`收藏失败: ${e}`, 'error');
    } finally {
      setCollectSaving(false);
    }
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

      <div className="chat-messages">
        {messages.length === 0 && (
          <div className="chat-msg ai">
            System initialized. Connected to SQLite and Local FS.
            <br />Type `/help` to see available commands.
          </div>
        )}
        {messages.map((msg) => (
          <div key={msg.id} className={`chat-msg ${msg.role}`}>
            {renderContent(msg.content || (msg.role === 'assistant' && isRunning ? '...' : ''))}
            {msg.role === 'assistant' && msg.content && collectOpenId !== msg.id && (
              <button
                className="chat-collect-btn"
                onClick={() => openCollect(msg.id, msg.content)}
                title="收藏为 learning"
              >
                📌 收藏
              </button>
            )}
            {collectOpenId === msg.id && (
              <div className="chat-collect-form">
                <input
                  className="chat-collect-input"
                  type="text"
                  placeholder="标题"
                  value={collectTitle}
                  onChange={(e) => setCollectTitle(e.target.value)}
                  disabled={collectSaving}
                />
                <textarea
                  className="chat-collect-textarea"
                  placeholder="内容"
                  value={collectContent}
                  onChange={(e) => setCollectContent(e.target.value)}
                  rows={4}
                  disabled={collectSaving}
                />
                <div className="chat-collect-actions">
                  <button
                    className="chat-collect-confirm"
                    onClick={handleConfirmCollect}
                    disabled={collectSaving || !collectTitle.trim() || !collectContent.trim()}
                  >
                    {collectSaving ? '收藏中...' : '确认'}
                  </button>
                  <button
                    className="chat-collect-cancel"
                    onClick={closeCollect}
                    disabled={collectSaving}
                  >
                    取消
                  </button>
                </div>
              </div>
            )}
          </div>
        ))}
        <div ref={messagesEndRef} />
      </div>

      <div className="chat-input-area">
        <div className="chat-input-wrapper">
          <input
            ref={inputRef}
            type="text"
            placeholder={isRunning ? '补充指令（发送给运行中的 Agent）...' : '输入指令 (e.g. /help)...'}
            value={input}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={handleKeyDown}
          />
          {isRunning && (
            <button
              onClick={cancelRunning}
              title="停止生成（当前调用完成后取消）"
              style={{ color: '#e5484d' }}
            >
              <svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor">
                <rect x="6" y="6" width="12" height="12" rx="2" />
              </svg>
            </button>
          )}
          <button onClick={handleSend} disabled={!input.trim()}>
            <SendIcon />
          </button>
        </div>
      </div>
    </div>
  );
}
