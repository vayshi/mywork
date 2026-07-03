import { useState, useRef, useCallback } from 'react';
import {
  getKanbanCards, createKanbanCard, moveKanbanCard, deleteKanbanCard,
} from '@/services/tauri';
import type { KanbanCard } from '@/types';
import { useAsyncData } from '@/hooks/useAsyncData';

interface KanbanBoardProps {
  projectId: string;
}

type ColumnId = 'todo' | 'in_progress' | 'done';

const columns: { id: ColumnId; label: string }[] = [
  { id: 'todo', label: '待办 (To Do)' },
  { id: 'in_progress', label: '进行中 (In Progress)' },
  { id: 'done', label: '已完成 (Done)' },
];

export default function KanbanBoard({ projectId }: KanbanBoardProps) {
  const { data: cards, setData: setCards } = useAsyncData<KanbanCard[]>(
    () => getKanbanCards(projectId),
    [projectId],
    true,
  );
  const [newTitle, setNewTitle] = useState('');
  const [newTags, setNewTags] = useState('');
  const dragItem = useRef<{ card: KanbanCard; fromCol: ColumnId } | null>(null);

  function getColumnCards(col: ColumnId) {
    return cards.filter((c) => c.column_type === col);
  }

  // ── Drag & Drop ──
  function handleDragStart(card: KanbanCard, col: ColumnId) {
    dragItem.current = { card, fromCol: col };
  }

  function handleDragOver(e: React.DragEvent) {
    e.preventDefault();
  }

  async function handleDrop(col: ColumnId) {
    if (!dragItem.current) return;
    const { card } = dragItem.current;

    if (card.column_type !== col) {
      const prevCards = [...cards]; // snapshot for rollback
      // Update locally (optimistic)
      setCards((prev) =>
        prev.map((c) => (c.id === card.id ? { ...c, column_type: col } : c)),
      );
      // Update backend
      try {
        await moveKanbanCard(card.id, col);
      } catch {
        // Revert on failure — restore previous column state
        setCards(prevCards);
      }
    }
    dragItem.current = null;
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
    } catch { /* ignore */ }
  }

  async function handleDelete(id: string) {
    try {
      await deleteKanbanCard(id);
      setCards((prev) => prev.filter((c) => c.id !== id));
    } catch { /* ignore */ }
  }

  function parseTags(tagsJson: string): string[] {
    try {
      return JSON.parse(tagsJson);
    } catch {
      return [];
    }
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
            className="kanban-col"
            onDragOver={handleDragOver}
            onDrop={() => handleDrop(col.id)}
          >
            <div className="kanban-col-header">
              <span>{col.label}</span>
              <span className="kanban-count">{getColumnCards(col.id).length}</span>
            </div>

            <div className="kanban-cards">
              {getColumnCards(col.id).map((card) => (
                <div
                  key={card.id}
                  className={`kanban-card${col.id === 'done' ? ' done' : ''}`}
                  draggable
                  onDragStart={() => handleDragStart(card, col.id)}
                >
                  <div className="card-tags">
                    {parseTags(card.tags).map((tag, i) => (
                      <span key={i} className="tag">{tag}</span>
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
