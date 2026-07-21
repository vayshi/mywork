import { useState, useRef } from 'react';
import type { Skill, SkillCategory } from '@/types';
import { useConfirm } from '@/hooks/useConfirm';

/** 拖拽落点：卡片上半区（插入前）或下半区（插入后） */
type CardDropPosition = 'before' | 'after';

interface SkillLaneProps {
  category: SkillCategory;
  skills: Skill[];
  onMoveSkill: (skillId: string, targetCategoryId: string, targetSkillId: string, position: CardDropPosition) => void;
  onRenameCategory: (id: string, name: string) => void;
  onRecolorCategory: (id: string, color: string) => void;
  onDeleteCategory: (id: string) => void;
  onEditSkill: (skill: Skill) => void;
  onGenerateSop: (skill: Skill) => void;
  generatingSkillId: string | null;
  onDropOnHeader: (draggedId: string, targetId: string, position: 'before' | 'after') => void;
  isDragOver: 'before' | 'after' | 'body' | null;
  onDragOverChange: (state: 'before' | 'after' | 'body' | null) => void;
}

/**
 * SkillLane — 单个泳道组件
 *
 * 渲染泳道头部（颜色点+名称+计数+菜单）和卡片列表。
 * 支持卡片拖入（dragover/drop）和头部拖拽排序。
 * 卡片间精确插入：拖到卡片上半区→插入前，下半区→插入后。
 */
export default function SkillLane({
  category,
  skills,
  onMoveSkill,
  onRenameCategory,
  onRecolorCategory,
  onDeleteCategory,
  onEditSkill,
  onGenerateSop,
  generatingSkillId,
  onDropOnHeader,
  isDragOver,
  onDragOverChange,
}: SkillLaneProps) {
  const [menuOpen, setMenuOpen] = useState(false);
  const [editingName, setEditingName] = useState(false);
  const [nameValue, setNameValue] = useState(category.name);
  /** 当前拖拽悬停的卡片 id + 落点位置 */
  const [cardDropTarget, setCardDropTarget] = useState<{ id: string; pos: CardDropPosition } | null>(null);
  const isUncategorized = category.id === '_uncategorized';
  const headerRef = useRef<HTMLDivElement>(null);
  const { confirm, dialog } = useConfirm();

  /** 泳道体 drop — 落在空白区域时，追加到末尾 */
  function handleBodyDrop(e: React.DragEvent) {
    e.preventDefault();
    e.stopPropagation();
    const skillId = e.dataTransfer.getData('text/skill-id');
    if (!skillId) {
      onDragOverChange(null);
      setCardDropTarget(null);
      return;
    }
    // 如果有卡片级落点，由卡片自己处理（stopPropagation 阻止冒泡到 body）
    // 这里仅处理落到空白区域的场景
    if (skills.length > 0) {
      // 落在 body 但不在任何卡片上 → 追加到末尾
      const lastSkill = skills[skills.length - 1];
      onMoveSkill(skillId, category.id, lastSkill.id, 'after');
    } else {
      // 空泳道 → 直接放入（用 'after' 占位，targetSkillId 不重要）
      onMoveSkill(skillId, category.id, '', 'after');
    }
    onDragOverChange(null);
    setCardDropTarget(null);
  }

  function handleBodyDragOver(e: React.DragEvent) {
    // 仅当拖拽的是 skill 卡片时才 preventDefault
    if (e.dataTransfer.types.includes('text/skill-id')) {
      e.preventDefault();
      if (isDragOver !== 'body') onDragOverChange('body');
    }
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
        onDragLeave={() => {
          if (isDragOver === 'body') onDragOverChange(null);
          setCardDropTarget(null);
        }}
      >
        {skills.length === 0 ? (
          <div className="lane-empty">拖拽 Skill 到此处</div>
        ) : (
          skills.map((skill) => (
            <SkillCard
              key={skill.id}
              skill={skill}
              onEdit={onEditSkill}
              onGenerateSop={onGenerateSop}
              isGenerating={generatingSkillId === skill.id}
              isDropTarget={cardDropTarget?.id === skill.id}
              dropPosition={cardDropTarget?.id === skill.id ? cardDropTarget.pos : null}
              onCardDragOver={(pos) => setCardDropTarget({ id: skill.id, pos })}
              onCardDrop={(skillId) => {
                if (cardDropTarget) {
                  onMoveSkill(skillId, category.id, skill.id, cardDropTarget.pos);
                }
                setCardDropTarget(null);
                onDragOverChange(null);
              }}
              onCardDragLeave={() => {
                setCardDropTarget((prev) => (prev?.id === skill.id ? null : prev));
              }}
            />
          ))
        )}
      </div>
      {dialog}
    </div>
  );
}

interface SkillCardProps {
  skill: Skill;
  onEdit: (s: Skill) => void;
  onGenerateSop: (s: Skill) => void;
  isGenerating: boolean;
  isDropTarget: boolean;
  dropPosition: CardDropPosition | null;
  onCardDragOver: (pos: CardDropPosition) => void;
  onCardDrop: (skillId: string) => void;
  onCardDragLeave: () => void;
}

/** 单个 skill 卡片 — 可拖拽 + 卡片级拖放目标 */
function SkillCard({
  skill,
  onEdit,
  onGenerateSop,
  isGenerating,
  isDropTarget,
  dropPosition,
  onCardDragOver,
  onCardDrop,
  onCardDragLeave,
}: SkillCardProps) {
  let tags: string[] = [];
  try { tags = JSON.parse(skill.tags); } catch { tags = []; }
  const [isDragging, setIsDragging] = useState(false);

  function handleDragStart(e: React.DragEvent) {
    e.dataTransfer.setData('text/skill-id', skill.id);
    e.dataTransfer.effectAllowed = 'move';
    setIsDragging(true);
  }

  function handleDragEnd() {
    setIsDragging(false);
  }

  /** 卡片作为拖放目标 — 根据鼠标 Y 坐标判断上半/下半 */
  function handleDragOver(e: React.DragEvent) {
    if (!e.dataTransfer.types.includes('text/skill-id')) return;
    e.preventDefault();
    e.stopPropagation();
    const rect = e.currentTarget.getBoundingClientRect();
    const y = e.clientY - rect.top;
    const half = rect.height / 2;
    onCardDragOver(y < half ? 'before' : 'after');
  }

  function handleDrop(e: React.DragEvent) {
    e.preventDefault();
    e.stopPropagation();
    const skillId = e.dataTransfer.getData('text/skill-id');
    if (skillId) {
      onCardDrop(skillId);
    }
  }

  function handleDragLeave(e: React.DragEvent) {
    // 仅当鼠标真正离开卡片时才清除（避免子元素事件干扰）
    const related = e.relatedTarget as Node | null;
    if (!e.currentTarget.contains(related)) {
      onCardDragLeave();
    }
  }

  const cardClass = [
    'skill-card',
    isDragging ? 'skill-card-dragging' : '',
    isDropTarget && dropPosition === 'before' ? 'skill-card-drop-before' : '',
    isDropTarget && dropPosition === 'after' ? 'skill-card-drop-after' : '',
  ].filter(Boolean).join(' ');

  return (
    <article
      className={cardClass}
      draggable
      onDragStart={handleDragStart}
      onDragEnd={handleDragEnd}
      onDragOver={handleDragOver}
      onDrop={handleDrop}
      onDragLeave={handleDragLeave}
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
      {/* U3：DeepTutor 扩展字段（仅当存在时展示，避免空值污染 UI） */}
      {skill.soul && (
        <p className="skill-soul" title="DeepTutor soul 字段 — 切换时注入 system prompt">
          <span className="skill-soul-label">人格：</span>
          {skill.soul.length > 60 ? `${skill.soul.slice(0, 60)}…` : skill.soul}
        </p>
      )}
      {skill.capabilities && skill.capabilities.length > 0 && (
        <div className="card-capabilities" title="DeepTutor capabilities 白名单">
          {skill.capabilities.map((cap, i) => (
            <span key={i} className={`tag tag-capability tag-capability-${cap}`}>{cap}</span>
          ))}
        </div>
      )}
      {skill.allowed_tools && skill.allowed_tools.length > 0 && (
        <div className="card-allowed-tools" title="DeepTutor allowed_tools 白名单">
          {skill.allowed_tools.slice(0, 4).map((t, i) => (
            <span key={i} className="tag tag-tool">{t}</span>
          ))}
          {skill.allowed_tools.length > 4 && (
            <span className="tag tag-tool-more">+{skill.allowed_tools.length - 4}</span>
          )}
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
        <button
          className="btn btn-primary"
          style={{ flex: 1, padding: '4px 0', fontSize: 12 }}
          onClick={() => onGenerateSop(skill)}
          disabled={isGenerating}
        >
          {isGenerating ? '⏳ 生成中...' : '🔧 生成 SOP'}
        </button>
      </div>
    </article>
  );
}
