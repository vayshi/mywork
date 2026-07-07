import { useState, useCallback, useRef, useEffect } from 'react';
import type { DashboardCard, TodoCardContent, TodoItem } from '@/types';
import { updateDashboardCard } from '@/services/tauri';
import { useAppStore } from '@/stores/appStore';
import { useNotify } from '@/hooks/useNotify';

interface TodoCardProps {
  card: DashboardCard;
}

/** Safely parse the card content JSON into a TodoCardContent. */
function parseContent(raw: string): TodoCardContent {
  try {
    const parsed = JSON.parse(raw) as TodoCardContent;
    if (Array.isArray(parsed.items)) return parsed;
  } catch {
    /* fall through */
  }
  return { items: [] };
}

/**
 * Todo card — checklist with optional link to a task_sub.
 * Content shape: { items: TodoItem[] }.
 */
export default function TodoCard({ card }: TodoCardProps) {
  const [content, setContent] = useState<TodoCardContent>(() => parseContent(card.content));
  const [newText, setNewText] = useState('');
  const [isEditingTitle, setIsEditingTitle] = useState(false);
  const [titleDraft, setTitleDraft] = useState('');
  const saveTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const { notify } = useNotify();
  const setActiveModule = useAppStore((s) => s.setActiveModule);
  const setDashboardFocusTarget = useAppStore((s) => s.setDashboardFocusTarget);

  // Reset local content when the card identity changes (e.g. after reload).
  useEffect(() => {
    setContent(parseContent(card.content));
  }, [card.id, card.content]);

  const items = content.items ?? [];

  /** Debounced persistence: coalesce rapid edits into a single IPC call. */
  const persist = useCallback(
    (next: TodoCardContent) => {
      if (saveTimer.current) clearTimeout(saveTimer.current);
      saveTimer.current = setTimeout(async () => {
        try {
          await updateDashboardCard(card.id, { content: JSON.stringify(next) });
        } catch (e) {
          notify(`保存失败: ${e}`);
        }
      }, 600);
    },
    [card.id, notify],
  );

  /** Update local state and schedule a debounced save. */
  const commit = (next: TodoCardContent) => {
    setContent(next);
    persist(next);
  };

  const handleAdd = () => {
    const text = newText.trim();
    if (!text) return;
    const item: TodoItem = { id: crypto.randomUUID(), text, done: false };
    commit({ items: [...items, item] });
    setNewText('');
  };

  const handleToggle = (id: string) => {
    commit({
      items: items.map((it) => (it.id === id ? { ...it, done: !it.done } : it)),
    });
  };

  const handleDelete = (id: string) => {
    commit({ items: items.filter((it) => it.id !== id) });
  };

  const handleTextEdit = (id: string, text: string) => {
    commit({
      items: items.map((it) => (it.id === id ? { ...it, text } : it)),
    });
  };

  const doneCount = items.filter((i) => i.done).length;
  const pct = items.length === 0 ? 0 : Math.round((doneCount / items.length) * 100);

  const handleJumpToTask = () => {
    if (!card.source_task_id) return;
    setActiveModule('projects');
    setDashboardFocusTarget({ module: 'projects', id: card.source_task_id });
  };

  /** Start editing the section title. Seeds the draft with the current value. */
  const handleStartEditTitle = () => {
    setTitleDraft((content.title ?? 'TODO').trim() || 'TODO');
    setIsEditingTitle(true);
  };

  /** Commit the new title (Enter or blur). Empty falls back to "TODO". */
  const handleCommitTitle = () => {
    const next = titleDraft.trim() || 'TODO';
    if (next === (content.title ?? 'TODO')) {
      setIsEditingTitle(false);
      return;
    }
    commit({ ...content, title: next });
    setIsEditingTitle(false);
  };

  /** Cancel editing and discard the draft. */
  const handleCancelEditTitle = () => {
    setIsEditingTitle(false);
    setTitleDraft('');
  };

  return (
    <div className="dash-card todo-card">
      <div className="dash-card-header">
        {isEditingTitle ? (
          <input
            className="editable-badge-input"
            value={titleDraft}
            autoFocus
            maxLength={24}
            onChange={(e) => setTitleDraft(e.target.value)}
            onBlur={handleCommitTitle}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                e.preventDefault();
                handleCommitTitle();
              } else if (e.key === 'Escape') {
                e.preventDefault();
                handleCancelEditTitle();
              }
            }}
            aria-label="编辑分区标题"
          />
        ) : (
          <span
            className="badge editable-badge"
            onClick={handleStartEditTitle}
            title="点击修改分区标题"
            role="button"
            tabIndex={0}
            onKeyDown={(e) => {
              if (e.key === 'Enter' || e.key === ' ') {
                e.preventDefault();
                handleStartEditTitle();
              }
            }}
          >
            {content.title?.trim() || 'TODO'}
            <span className="editable-badge-icon" aria-hidden="true">✎</span>
          </span>
        )}
        {card.source_task_id && (
          <span className="todo-link-task" onClick={handleJumpToTask} title="跳转到关联任务">
            ↗ 关联任务
          </span>
        )}
      </div>

      <div className="todo-list">
        {items.length === 0 && (
          <div className="dash-card-empty">暂无待办，添加一条开始吧</div>
        )}
        {items.map((it) => (
          <div key={it.id} className="todo-item">
            <div
              className={`todo-checkbox${it.done ? ' checked' : ''}`}
              onClick={() => handleToggle(it.id)}
              role="checkbox"
              aria-checked={it.done}
            />
            <input
              className={`todo-text${it.done ? ' done' : ''}`}
              value={it.text}
              onChange={(e) => handleTextEdit(it.id, e.target.value)}
            />
            <button className="todo-delete" onClick={() => handleDelete(it.id)} title="删除">
              ×
            </button>
          </div>
        ))}
      </div>

      <div className="todo-add-row">
        <input
          className="todo-add-input"
          placeholder="新增待办..."
          value={newText}
          onChange={(e) => setNewText(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && handleAdd()}
        />
        <button className="todo-add-btn" onClick={handleAdd}>添加</button>
      </div>

      {items.length > 0 && (
        <div className="todo-progress">
          <span>{doneCount}/{items.length}</span>
          <div className="projects-progress-bar" style={{ flex: 1 }}>
            <div className="projects-progress-fill" style={{ width: `${pct}%` }} />
          </div>
          <span>{pct}%</span>
        </div>
      )}
    </div>
  );
}
