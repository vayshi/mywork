import { useState, useEffect } from 'react';
import type { DashboardSection, DashboardCard, DashboardCardType, DashboardSectionType } from '@/types';
import {
  getDashboardCards,
  createDashboardCard,
  updateDashboardSection,
  deleteDashboardSection,
} from '@/services/tauri';
import { useAsyncData } from '@/hooks/useAsyncData';
import { useNotify } from '@/hooks/useNotify';
import { useConfirm } from '@/hooks/useConfirm';
import Card from './Card';

interface SectionProps {
  section: DashboardSection;
  onDeleted: (id: string) => void;
}

/** Default card type for a section — follows the section's type so a "projects" section creates projects cards. */
function defaultCardType(sectionType: DashboardSectionType): DashboardCardType {
  if (sectionType === 'projects') return 'projects';
  return 'todo';
}

/** Default empty content for each card type. */
function emptyContentFor(type: DashboardCardType): string {
  switch (type) {
    case 'todo':
      return JSON.stringify({ items: [] });
    case 'projects':
      return JSON.stringify({ days: 3 });
    case 'memo':
      return JSON.stringify({ text: '' });
    case 'notes':
      return JSON.stringify({ file_refs: [] });
    default:
      return '{}';
  }
}

/**
 * Section — a collapsible group of cards.
 * Supports inline title edit, collapse toggle, add-card, and delete.
 */
export default function Section({ section, onDeleted }: SectionProps) {
  const { notify } = useNotify();
  const { confirm, dialog } = useConfirm();
  const [title, setTitle] = useState(section.title);
  const [collapsed, setCollapsed] = useState(section.collapsed);

  // Re-sync local state when the section identity changes (e.g. after reload).
  useEffect(() => {
    setTitle(section.title);
    setCollapsed(section.collapsed);
  }, [section.id, section.title, section.collapsed]);

  const { data: cards, setData } = useAsyncData<DashboardCard[]>(
    () => getDashboardCards(section.id),
    [section.id],
    false,
    [],
  );

  /** Persist the new title on blur (avoid spamming IPC on each keystroke). */
  const handleTitleBlur = async () => {
    const next = title.trim();
    if (!next || next === section.title) {
      setTitle(section.title);
      return;
    }
    try {
      await updateDashboardSection(section.id, { title: next });
    } catch (e) {
      notify(`保存失败: ${e}`);
      setTitle(section.title);
    }
  };

  /** Toggle collapse and persist the new state. */
  const handleToggleCollapse = async () => {
    const next = !collapsed;
    setCollapsed(next);
    try {
      await updateDashboardSection(section.id, { collapsed: next });
    } catch (e) {
      notify(`保存失败: ${e}`);
      setCollapsed(!next);
    }
  };

  const handleAddCard = async () => {
    try {
      const cardType = defaultCardType(section.section_type);
      const created = await createDashboardCard(
        section.id,
        cardType,
        emptyContentFor(cardType),
      );
      setData((prev) => [...prev, created]);
    } catch (e) {
      notify(`添加失败: ${e}`);
    }
  };

  const handleCardDeleted = (id: string) => {
    setData((prev) => prev.filter((c) => c.id !== id));
  };

  const handleDeleteSection = async () => {
    const ok = await confirm({
      title: '删除分区',
      message: `确认删除分区「${section.title}」及其所有卡片？`,
      danger: true,
      confirmLabel: '删除',
    });
    if (!ok) return;
    try {
      await deleteDashboardSection(section.id);
      onDeleted(section.id);
    } catch (e) {
      notify(`删除失败: ${e}`);
    }
  };

  return (
    <div className="dashboard-section">
      <div className="dashboard-section-header">
        <button
          className={`section-collapse-toggle${collapsed ? ' collapsed' : ''}`}
          onClick={handleToggleCollapse}
          title={collapsed ? '展开' : '折叠'}
        >
          ▼
        </button>
        <input
          className="section-title-input"
          value={title}
          onChange={(e) => setTitle(e.target.value)}
          onBlur={handleTitleBlur}
          onKeyDown={(e) => e.key === 'Enter' && (e.target as HTMLInputElement).blur()}
        />
        <button className="section-add-card-btn" onClick={handleAddCard} title="添加卡片">
          + 卡片
        </button>
        <button className="section-delete-btn" onClick={handleDeleteSection} title="删除分区">
          🗑
        </button>
      </div>

      <div className={`dashboard-section-body${collapsed ? ' collapsed' : ''}`}>
        {cards.length === 0 && (
          <div className="dash-card-empty">本分区暂无卡片，点击「+ 卡片」添加</div>
        )}
        {cards.map((c) => (
          <Card
            key={c.id}
            card={c}
            onDeleted={handleCardDeleted}
            dragContext={{ sectionType: section.section_type }}
          />
        ))}
      </div>
      {dialog}
    </div>
  );
}
