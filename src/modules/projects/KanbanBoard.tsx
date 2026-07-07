import { useState, useRef } from 'react';
import {
  getKanbanCards, createKanbanCard, moveKanbanCard, deleteKanbanCard,
} from '@/services/tauri';
import type { KanbanCard } from '@/types';
import { parseTags, tagHue } from '@/utils/tags';
import { useAsyncData } from '@/hooks/useAsyncData';
import { useNotify } from '@/hooks/useNotify';

interface KanbanBoardProps {
  projectId: string;
}

type ColumnId = 'todo' | 'in_progress' | 'done';

const columns: { id: ColumnId; label: string; dot: string }[] = [
  { id: 'todo', label: '待办', dot: 'todo' },
  { id: 'in_progress', label: '进行中', dot: 'in_progress' },
  { id: 'done', label: '已完成', dot: 'done' },
];

export default function KanbanBoard({ projectId }: KanbanBoardProps) {
  const { data: cards, setData: setCards } = useAsyncData<KanbanCard[]>(
    () => getKanbanCards(projectId),
    [projectId],
    true,
    [],
  );
  const [newTitle, setNewTitle] = useState('');
  const [newTags, setNewTags] = useState('');
  const dragItem = useRef<{ card: KanbanCard; fromCol: ColumnId } | null>(null);
  const [draggingId, setDraggingId] = useState<string | null>(null);
  const [dragOverCol, setDragOverCol] = useState<ColumnId | null>(null);
  const { notify } = useNotify();

  function getColumnCards(col: ColumnId) {
    return cards.filter((c) => c.column_type === col);
  }

  // ── Drag & Drop ──
  function handleDragStart(card: KanbanCard, col: ColumnId) {
    dragItem.current = { card, fromCol: col };
    setDraggingId(card.id);
  }

  function handleDragEnd() {
    setDraggingId(null);
    setDragOverCol(null);
  }

  function handleDragOver(e: React.DragEvent, col: ColumnId) {
    e.preventDefault();
    if (dragOverCol !== col) setDragOverCol(col);
  }

  async function handleDrop(col: ColumnId) {
    setDragOverCol(null);
    if (!dragItem.current) return;
    const { card } = dragItem.current;

    if (card.column_type !== col) {
      const prevCards = [...cards];
      setCards((prev) =>
        prev.map((c) => (c.id === card.id ? { ...c, column_type: col } : c)),
      );
      try {
        await moveKanbanCard(card.id, col);
      } catch {
        setCards(prevCards);
        notify('拖拽操作失败，已恢复');
      }
    }
    dragItem.current = null;
    setDraggingId(null);
  }

  // ── Create Card ──
  async function handleAddCard(col: ColumnId) {
    if (!newTitle.trim() || !projectId) return;
    try {
      const tags = newTags.trim() ? JSON.stringify(newTags.split(',').map((t) => t.trim())) : '[]';
      const created = await createKanbanCard(projectId, col, newTitle.trim(), tags);
      setCards((prev) => [...prev, created]);
      setNewTitle('');
      setNewTags('');
      notify('卡片已添加', 'success');
    } catch { notify('添加卡片失败'); }
  }

  async function handleDelete(id: string) {
    try {
      await deleteKanbanCard(id);
      setCards((prev) => prev.filter((c) => c.id !== id));
    } catch { /* ignore */ }
  }

  if (!projectId) {
    return (
      <div className="view-section active">
        <div className="empty-state">
          <p>请先在项目列表中进入一个项目，查看其看板</p>
        </div>
      </div>
    );
  }

  return (
    <div className="view-section active">
      <div className="kanban-board">
        {columns.map((col) => (
          <div
            key={col.id}
            className={`kanban-col${dragOverCol === col.id ? ' drag-over' : ''}`}
            onDragOver={(e) => handleDragOver(e, col.id)}
            onDrop={() => handleDrop(col.id)}
          >
            <div className="kanban-col-header">
              <span className="col-label">
                <span className={`kanban-col-dot ${col.dot}`} />
                {col.label}
              </span>
              <span className="kanban-count">{getColumnCards(col.id).length}</span>
            </div>

            <div className="kanban-cards">
              {getColumnCards(col.id).map((card) => (
                <div
                  key={card.id}
                  className={`kanban-card${col.id === 'done' ? ' done' : ''}${draggingId === card.id ? ' dragging' : ''}`}
                  draggable
                  onDragStart={() => handleDragStart(card, col.id)}
                  onDragEnd={handleDragEnd}
                >
                  <span className={`kanban-priority-bar ${card.priority}`} aria-hidden="true" />
                  <div className="card-tags">
                    {parseTags(card.tags).map((tag, i) => (
                      <span
                        key={i}
                        className="tag tag-colored"
                        style={{ ['--tag-h' as string]: tagHue(tag) } as React.CSSProperties}
                      >
                        {tag}
                      </span>
                    ))}
                  </div>
                  <div className="card-title">{card.title}</div>
                  <div className="card-footer">
                    <span>{card.source_task_id ? `#${card.source_task_id.slice(0, 8)}` : '—'}</span>
                    <button className="btn-icon" onClick={() => handleDelete(card.id)} title="删除卡片">✕</button>
                  </div>
                </div>
              ))}

              {/* Add card form */}
              <div className="kanban-add-form">
                <input
                  className="inline-input small"
                  placeholder="卡片标题"
                  value={newTitle}
                  onChange={(e) => setNewTitle(e.target.value)}
                  onKeyDown={(e) => e.key === 'Enter' && handleAddCard(col.id)}
                />
                <input
                  className="inline-input small"
                  placeholder="标签 (逗号分隔)"
                  value={newTags}
                  onChange={(e) => setNewTags(e.target.value)}
                />
                <button className="btn btn-primary btn-xs" onClick={() => handleAddCard(col.id)}>+</button>
              </div>
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
