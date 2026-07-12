import { useState, useRef } from 'react';
import type { Skill, SkillCategory } from '@/types';
import { useConfirm } from '@/hooks/useConfirm';

interface SkillLaneProps {
  category: SkillCategory;
  skills: Skill[];
  onMoveSkill: (skillId: string, targetCategoryId: string, newSortOrder: number) => void;
  onRenameCategory: (id: string, name: string) => void;
  onRecolorCategory: (id: string, color: string) => void;
  onDeleteCategory: (id: string) => void;
  onEditSkill: (skill: Skill) => void;
  onDropOnHeader: (draggedId: string, targetId: string, position: 'before' | 'after') => void;
  isDragOver: 'before' | 'after' | 'body' | null;
  onDragOverChange: (state: 'before' | 'after' | 'body' | null) => void;
}

/**
 * SkillLane — 单个泳道组件
 *
 * 渲染泳道头部（颜色点+名称+计数+菜单）和卡片列表。
 * 支持卡片拖入（dragover/drop）和头部拖拽排序。
 */
export default function SkillLane({
  category,
  skills,
  onMoveSkill,
  onRenameCategory,
  onRecolorCategory,
  onDeleteCategory,
  onEditSkill,
  onDropOnHeader,
  isDragOver,
  onDragOverChange,
}: SkillLaneProps) {
  const [menuOpen, setMenuOpen] = useState(false);
  const [editingName, setEditingName] = useState(false);
  const [nameValue, setNameValue] = useState(category.name);
  const isUncategorized = category.id === '_uncategorized';
  const headerRef = useRef<HTMLDivElement>(null);
  const { confirm, dialog } = useConfirm();

  /** 处理卡片拖放至泳道体 */
  function handleBodyDrop(e: React.DragEvent) {
    e.preventDefault();
    e.stopPropagation();
    const skillId = e.dataTransfer.getData('text/skill-id');
    if (!skillId) {
      onDragOverChange(null);
      return;
    }
    // 计算落点：在拖拽位置上方还是下方
    const target = e.currentTarget as HTMLElement;
    const rect = target.getBoundingClientRect();
    const y = e.clientY - rect.top;
    const half = rect.height / 2;
    const newSortOrder = y < half ? -1 : skills.length;
    onMoveSkill(skillId, category.id, newSortOrder);
    onDragOverChange(null);
  }

  function handleBodyDragOver(e: React.DragEvent) {
    e.preventDefault();
    if (isDragOver !== 'body') onDragOverChange('body');
  }

  /** 头部拖拽：作为被拖拽目标，决定落点在左侧/右侧 */
  function handleHeaderDragOver(e: React.DragEvent) {
    if (e.dataTransfer.types.includes('text/lane-id')) {
      e.preventDefault();
      const rect = headerRef.current?.getBoundingClientRect();
      if (!rect) return;
      const x = e.clientX - rect.left;
      const half = rect.width / 2;
      onDragOverChange(x < half ? 'before' : 'after');
    }
  }

  function handleHeaderDrop(e: React.DragEvent) {
    const laneId = e.dataTransfer.getData('text/lane-id');
    if (!laneId || laneId === category.id) {
      onDragOverChange(null);
      return;
    }
    e.preventDefault();
    onDropOnHeader(laneId, category.id, isDragOver === 'before' ? 'before' : 'after');
    onDragOverChange(null);
  }

  /** 头部作为可拖拽元素 */
  function handleHeaderDragStart(e: React.DragEvent) {
    e.dataTransfer.setData('text/lane-id', category.id);
    e.dataTransfer.effectAllowed = 'move';
  }

  /** 保存重命名 */
  function commitRename() {
    const v = nameValue.trim();
    if (v && v !== category.name) {
      onRenameCategory(category.id, v);
    }
    setEditingName(false);
  }

  const laneClass = [
    'skill-lane',
    isDragOver === 'body' ? 'lane-drag-over-body' : '',
    isDragOver === 'before' ? 'lane-drag-over-before' : '',
    isDragOver === 'after' ? 'lane-drag-over-after' : '',
  ].filter(Boolean).join(' ');

  return (
    <div className={laneClass}>
      <div
        ref={headerRef}
        className="lane-header"
        draggable={!isUncategorized}
        onDragStart={handleHeaderDragStart}
        onDragOver={handleHeaderDragOver}
        onDrop={handleHeaderDrop}
      >
        <span className="lane-color-dot" style={{ background: category.color || 'var(--accent)' }} />
        {editingName ? (
          <input
            className="lane-name-input"
            value={nameValue}
            autoFocus
            onChange={(e) => setNameValue(e.target.value)}
            onBlur={commitRename}
            onKeyDown={(e) => {
              if (e.key === 'Enter') commitRename();
              if (e.key === 'Escape') {
                setEditingName(false);
                setNameValue(category.name);
              }
            }}
          />
        ) : (
          <span
            className="lane-name"
            onDoubleClick={() => !isUncategorized && setEditingName(true)}
          >
            {category.name}
          </span>
        )}
        <span className="lane-count">{skills.length}</span>
        {!isUncategorized && (
          <button
            className="lane-menu-btn"
            onClick={() => setMenuOpen((v) => !v)}
            title="分类菜单"
          >
            ⋮
          </button>
        )}
        {menuOpen && !isUncategorized && (
          <div className="lane-menu" onClick={(e) => e.stopPropagation()}>
            <button onClick={() => { setEditingName(true); setMenuOpen(false); }}>重命名</button>
            <div className="lane-color-picker">
              <span>颜色:</span>
              {['', '#f87171', '#fbbf24', '#34d399', '#60a5fa', '#a78bfa', '#f472b6'].map((c) => (
                <button
                  key={c}
                  className={`color-swatch ${category.color === c ? 'active' : ''}`}
                  style={{ background: c || 'var(--accent)' }}
                  onClick={() => { onRecolorCategory(category.id, c); setMenuOpen(false); }}
                />
              ))}
            </div>
            <button
              className="lane-menu-danger"
              onClick={async () => {
                const ok = await confirm({
                  title: '删除分类',
                  message: `删除分类「${category.name}」？旗下 skill 将归入「未分类」`,
                  danger: true,
                  confirmLabel: '删除',
                });
                if (ok) onDeleteCategory(category.id);
                setMenuOpen(false);
              }}
            >
              删除分类
            </button>
          </div>
        )}
      </div>

      <div
        className="lane-body"
        onDragOver={handleBodyDragOver}
        onDrop={handleBodyDrop}
        onDragLeave={() => isDragOver === 'body' && onDragOverChange(null)}
      >
        {skills.length === 0 ? (
          <div className="lane-empty">拖拽 Skill 到此处</div>
        ) : (
          skills.map((skill) => (
            <SkillCard
              key={skill.id}
              skill={skill}
              onEdit={onEditSkill}
            />
          ))
        )}
      </div>
      {dialog}
    </div>
  );
}

/** 单个 skill 卡片 */
function SkillCard({ skill, onEdit }: { skill: Skill; onEdit: (s: Skill) => void }) {
  let tags: string[] = [];
  try { tags = JSON.parse(skill.tags); } catch { tags = []; }

  function handleDragStart(e: React.DragEvent) {
    e.dataTransfer.setData('text/skill-id', skill.id);
    e.dataTransfer.effectAllowed = 'move';
  }

  return (
    <article
      className="skill-card"
      draggable
      onDragStart={handleDragStart}
    >
      <div className="skill-title">{skill.title}</div>
      <p className="skill-excerpt">{skill.excerpt || '暂无摘要'}</p>
      {tags.length > 0 && (
        <div className="card-tags">
          {tags.map((tag, i) => (
            <span key={i} className="tag">{tag}</span>
          ))}
        </div>
      )}
      <div className="card-actions">
        <button
          className="btn btn-secondary"
          style={{ flex: 1, padding: '4px 0', fontSize: 12 }}
          onClick={() => onEdit(skill)}
        >
          ✏️ 编辑
        </button>
      </div>
    </article>
  );
}
