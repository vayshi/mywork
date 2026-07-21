import { useState, useCallback, useRef, useEffect } from 'react';
import type { DragEvent } from 'react';
import type { DashboardCard, DashboardSectionType, TodoCardContent, TodoItem } from '@/types';
import { updateDashboardCard } from '@/services/tauri';
import { useAppStore } from '@/stores/appStore';
import { useNotify } from '@/hooks/useNotify';
import { computeStreak, countThisWeek, todayKey } from '@/utils/date';

/** 跨卡片拖拽的临时状态（单例，同一时刻仅一个拖拽进行）。 */
interface DragState {
  item: TodoItem | null;
  sourceCardId: string | null;
  consumed: boolean;
}
let dragState: DragState | null = null;

interface TodoCardProps {
  card: DashboardCard;
  /** 仅 todo 分区启用拖拽；projects 分区不传，逻辑保持不变。 */
  dragContext?: { sectionType: DashboardSectionType };
}

/** Safely parse the card content JSON into a TodoCardContent. */
function parseContent(raw: string): TodoCardContent {
  try {
    const parsed = JSON.parse(raw) as TodoCardContent;
    if (Array.isArray(parsed.items)) {
      return {
        title: parsed.title,
        items: parsed.items,
        completedDates: Array.isArray(parsed.completedDates) ? parsed.completedDates : [],
      };
    }
  } catch {
    /* fall through */
  }
  return { items: [], completedDates: [] };
}

/**
 * Todo card — checklist with optional link to a task_sub.
 * Content shape: { items: TodoItem[] }.
 */
export default function TodoCard({ card, dragContext }: TodoCardProps) {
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

  // 卸载时清理 saveTimer，避免组件卸载后仍触发 IPC 调用
  useEffect(() => {
    return () => {
      if (saveTimer.current) clearTimeout(saveTimer.current);
    };
  }, []);

  const items = content.items ?? [];
  const draggable = dragContext?.sectionType === 'todo';
  const [isDragOver, setIsDragOver] = useState(false);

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
    commit({ items: [...items, item], completedDates: content.completedDates ?? [] });
    setNewText('');
  };

  const handleToggle = (id: string) => {
    const target = items.find((it) => it.id === id);
    const willDone = target ? !target.done : false;
    const prevDates = content.completedDates ?? [];
    let nextDates = prevDates;
    // 勾选完成时记录今天（去重）；取消勾选不删除——保持连续天数诚实。
    if (willDone && !prevDates.includes(todayKey())) {
      nextDates = [...prevDates, todayKey()];
    }
    commit({
      items: items.map((it) => (it.id === id ? { ...it, done: !it.done } : it)),
      completedDates: nextDates,
    });
  };

  const handleDelete = (id: string) => {
    commit({ items: items.filter((it) => it.id !== id), completedDates: content.completedDates ?? [] });
  };

  const handleTextEdit = (id: string, text: string) => {
    commit({
      items: items.map((it) => (it.id === id ? { ...it, text } : it)),
      completedDates: content.completedDates ?? [],
    });
  };

  const doneCount = items.filter((i) => i.done).length;
  const pct = items.length === 0 ? 0 : Math.round((doneCount / items.length) * 100);

  // 复利 / 闭环 派生指标（全部由现有数据前端计算，零额外操作）
  const completedDates = content.completedDates ?? [];
  const streak = computeStreak(completedDates);
  const weekly = countThisWeek(completedDates);
  const allDone = items.length > 0 && doneCount === items.length;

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

  /** 拖拽开始：把待办项与源卡片 id 写入单例，供放置时读取。 */
  const handleDragStart = (e: DragEvent, item: TodoItem) => {
    if (!draggable) return;
    dragState = { item, sourceCardId: card.id, consumed: false };
    e.dataTransfer.effectAllowed = 'move';
    e.dataTransfer.setData('text/plain', card.id);
  };

  /** 拖拽结束：若已被目标卡片接收（consumed），则从本卡片（源）移除该项。 */
  const handleDragEnd = () => {
    if (dragState && dragState.consumed && dragState.sourceCardId === card.id && dragState.item) {
      const movingId = dragState.item.id;
      commit({
        items: items.filter((it) => it.id !== movingId),
        completedDates: content.completedDates ?? [],
      });
    }
    dragState = null;
    setIsDragOver(false);
  };

  /** 允许放置：仅当来自其他卡片且当前为 todo 分区。 */
  const handleDragOver = (e: DragEvent) => {
    if (!draggable || !dragState || dragState.sourceCardId === card.id) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = 'move';
    if (!isDragOver) setIsDragOver(true);
  };

  const handleDragLeave = () => {
    setIsDragOver(false);
  };

  /** 放置：把拖来的待办项加入本卡片（目标）。源卡片会在其 dragEnd 时删除该项。 */
  const handleDrop = (e: DragEvent) => {
    e.preventDefault();
    setIsDragOver(false);
    if (!draggable || !dragState || !dragState.item) return;
    const src = dragState.sourceCardId;
    if (!src || src === card.id) return;
    const item = dragState.item;
    dragState.consumed = true;
    commit({ items: [...items, { ...item }], completedDates: content.completedDates ?? [] });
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
        {allDone && <span className="badge closed">已闭环</span>}
        {card.source_task_id && (
          <span className="todo-link-task" onClick={handleJumpToTask} title="跳转到关联任务">
            ↗ 关联任务
          </span>
        )}
      </div>

      <div
        className={`todo-list${isDragOver ? ' drag-over' : ''}`}
        onDragOver={handleDragOver}
        onDragLeave={handleDragLeave}
        onDrop={handleDrop}
      >
        {items.length === 0 && (
          <div className="dash-card-empty">暂无待办，添加一条开始吧</div>
        )}
        {items.map((it) => (
          <div
            key={it.id}
            className="todo-item"
            draggable={draggable}
            onDragStart={(e) => handleDragStart(e, it)}
            onDragEnd={handleDragEnd}
          >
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

      {(streak >= 1 || weekly > 0) && (
        <div className="todo-compound">
          {streak >= 1 && <span className="todo-streak">连续 {streak} 天</span>}
          {weekly > 0 && <span className="todo-weekly">本周 {weekly} 项</span>}
        </div>
      )}
    </div>
  );
}
