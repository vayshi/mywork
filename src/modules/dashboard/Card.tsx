import type { DashboardCard, DashboardCardType, DashboardSectionType } from '@/types';
import { deleteDashboardCard } from '@/services/tauri';
import { useNotify } from '@/hooks/useNotify';
import TodoCard from './cards/TodoCard';
import ProjectsCard from './cards/ProjectsCard';

interface CardProps {
  card: DashboardCard;
  onDeleted: (id: string) => void;
  /** 拖拽上下文：仅 todo 分区启用跨卡片拖拽。 */
  dragContext?: { sectionType: DashboardSectionType };
}

/** Human-readable label for each card type badge. */
const TYPE_LABEL: Record<DashboardCardType, string> = {
  memo: 'MEMO',
  todo: 'TODO',
  projects: 'PROJECTS',
  notes: 'NOTES',
};

/**
 * Card shell — renders the type-specific inner component and a delete control.
 * Memo / Notes cards are part of P2 scope and intentionally not implemented;
 * they show a placeholder instead so the layout still renders.
 */
export default function Card({ card, onDeleted, dragContext }: CardProps) {
  const { notify } = useNotify();

  const handleDelete = async () => {
    try {
      await deleteDashboardCard(card.id);
      onDeleted(card.id);
    } catch (e) {
      notify(`删除失败: ${e}`);
    }
  };

  const renderInner = () => {
    switch (card.card_type) {
      case 'todo':
        return <TodoCard card={card} dragContext={dragContext} />;
      case 'projects':
        return <ProjectsCard card={card} />;
      case 'memo':
      case 'notes':
        return (
          <div className="dash-card-empty">
            {card.card_type === 'memo' ? 'Memo 卡片' : 'Notes 卡片'}（待 P2 阶段实现）
          </div>
        );
      default:
        return <div className="dash-card-empty">未知卡片类型</div>;
    }
  };

  return (
    <div className="dash-card">
      <div className="dash-card-header">
        <span className="badge">{TYPE_LABEL[card.card_type] ?? card.card_type}</span>
        <button className="dash-card-delete" onClick={handleDelete} title="删除卡片">
          ×
        </button>
      </div>
      {renderInner()}
    </div>
  );
}
