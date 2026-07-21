import { useState, useMemo, useEffect } from 'react';
import {
  getSkills,
  getSkillCategories,
  scanSkillsDirectory,
  translateSkillExcerpts,
  getSetting,
  readTextFile,
  writeTextFile,
  createSkillCategory,
  updateSkillCategory,
  deleteSkillCategory,
  reorderSkillsInCategory,
  reorderSkillCategories,
  debugSkillsState,
  getSops,
  createSop,
  updateSop,
  deleteSop,
  generateSopFromSkill,
} from '@/services/tauri';
import type { Skill, SkillCategory, Sop } from '@/types';
import { useAsyncData } from '@/hooks/useAsyncData';
import { useNotify } from '@/hooks/useNotify';
import SkillLane from './SkillLane';
import { ConfirmDialog } from '@/components/common';
import { logger } from '../../utils/logger';
import './skills.css';

/** 翻译进度事件 payload */
interface TranslateProgress {
  done: number;
  total: number;
  current_title: string;
  error?: string;
}

export default function SkillsModule() {
  const [activeTab, setActiveTab] = useState<'skills' | 'sops'>('skills');

  const {
    data: skills,
    loading: skillsLoading,
    reload: reloadSkills,
    setData: setSkills,
  } = useAsyncData<Skill[]>(() => getSkills(), [], true, []);
  const { data: categories, setData: setCategories } = useAsyncData<SkillCategory[]>(
    () => getSkillCategories(),
    [],
    true,
    []
  );
  const { data: sops, loading: sopsLoading, setData: setSops } = useAsyncData<Sop[]>(
    () => getSops(),
    [],
    true,
    []
  );

  const [scanning, setScanning] = useState(false);
  const [translating, setTranslating] = useState(false);
  const [translateProgress, setTranslateProgress] = useState<TranslateProgress | null>(null);
  const [editingSkill, setEditingSkill] = useState<Skill | null>(null);
  const [editContent, setEditContent] = useState('');
  const [dragOverState, setDragOverState] = useState<{
    [catId: string]: 'before' | 'after' | 'body' | null;
  }>({});
  const [debugInfo, setDebugInfo] = useState('');
  const [pendingDeleteCat, setPendingDeleteCat] = useState<SkillCategory | null>(null);
  const [deletingCat, setDeletingCat] = useState(false);
  const [pendingDeleteSop, setPendingDeleteSop] = useState<Sop | null>(null);
  const [deletingSop, setDeletingSop] = useState(false);
  const [sopModal, setSopModal] = useState<{
    open: boolean;
    sop?: Sop;
    skillId?: string;
    title: string;
    content: string;
    source: 'manual' | 'ai_decomposed';
  }>({ open: false, title: '', content: '', source: 'manual' });
  const [generatingSopId, setGeneratingSopId] = useState<string | null>(null);
  const { notify } = useNotify();

  /** 监听翻译进度事件 */
  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    (async () => {
      try {
        const { listen } = await import('@tauri-apps/api/event');
        const fn = await listen<TranslateProgress>('skill-translate-progress', (e) => {
          if (cancelled) return;
          setTranslateProgress(e.payload);
          if (e.payload.error) {
            notify(`翻译失败: ${e.payload.error}`);
          }
        });
        if (cancelled) fn();
        else unlisten = fn;
      } catch {
        // 非 Tauri 环境（测试）忽略
      }
    })();
    return () => {
      cancelled = true;
      if (unlisten) unlisten();
    };
  }, [notify]);

  /** 批量翻译摘要为中文 */
  async function handleTranslate() {
    setTranslating(true);
    setTranslateProgress({ done: 0, total: 0, current_title: '' });
    try {
      const count = await translateSkillExcerpts();
      if (count > 0) {
        notify(`已翻译 ${count} 条摘要`);
        await reloadSkills();
      } else {
        notify('无需翻译（已为中文或无摘要）');
      }
    } catch (e) {
      logger.error('[skills] translate failed:', e);
      notify(`翻译失败: ${e}`);
    }
    setTranslating(false);
    setTranslateProgress(null);
  }

  /** 运行诊断 */
  async function handleDebug() {
    try {
      const info = await debugSkillsState();
      setDebugInfo(info);
      logger.debug('[skills] debug state:', info);
    } catch (e) {
      logger.error('[skills] debug failed:', e);
      setDebugInfo(`诊断失败: ${e}`);
    }
  }

  /** 按 category 分组 */
  const grouped = useMemo(() => {
    const map = new Map<string, Skill[]>();
    for (const s of skills) {
      const cat = s.category || '_uncategorized';
      if (!map.has(cat)) map.set(cat, []);
      map.get(cat)!.push(s);
    }
    return map;
  }, [skills]);

  /** 有序分类列表 */
  const orderedCategories = useMemo(() => {
    const known = new Set(categories.map((c) => c.id));
    const orphans: SkillCategory[] = [];
    for (const [catId] of grouped) {
      if (!known.has(catId)) {
        orphans.push({
          id: catId,
          name: catId === '_uncategorized' ? '未分类' : catId,
          color: '',
          sort_order: 9999,
        });
      }
    }
    return [...categories, ...orphans].sort((a, b) => {
      if (a.id === '_uncategorized') return 1;
      if (b.id === '_uncategorized') return -1;
      return a.sort_order - b.sort_order;
    });
  }, [categories, grouped]);

  /** Skill 标题映射，用于 SOP 卡片展示关联 skill */
  const skillTitleMap = useMemo(() => {
    const map = new Map<string, string>();
    for (const s of skills) map.set(s.id, s.title);
    return map;
  }, [skills]);

  // ── 扫描目录 ──
  async function handleScan() {
    setScanning(true);
    try {
      const root = await getSetting('skills_root').catch((e) => { logger.warn('[skills] getSetting skipped:', e); return ''; });
      const dir = root || './skills';
      await scanSkillsDirectory(dir);
      await reloadSkills();
      const fresh = await getSkillCategories();
      setCategories(fresh);
    } catch (e) {
      logger.error('[skills] scan failed:', e);
      notify(`扫描失败: ${e}`);
    }
    setScanning(false);
  }

  // ── 编辑 skill 文件 ──
  async function handleEdit(skill: Skill) {
    setEditingSkill(skill);
    try {
      const content = await readTextFile(skill.file_path);
      setEditContent(content);
    } catch (e) {
      logger.warn('[skills] readSkillFile failed, using default content:', e);
      setEditContent(`# ${skill.title}\n\n> ${skill.excerpt}\n\n<!-- Create content here -->`);
    }
  }

  async function handleSaveEdit() {
    if (!editingSkill) return;
    try {
      await writeTextFile(editingSkill.file_path, editContent);
      setEditingSkill(null);
      await reloadSkills();
    } catch (e) {
      logger.error('[skills] saveEdit failed:', e);
      notify(`保存失败: ${e}`);
    }
  }

  // ── 新建空白分类泳道 ──
  async function handleCreateCategory() {
    try {
      const cat = await createSkillCategory('新分类', '');
      setCategories((prev) => [...prev, cat]);
    } catch (e) {
      logger.error('[skills] createCategory failed:', e);
      notify(`创建分类失败: ${e}`);
    }
  }

  // ── 重命名分类 ──
  async function handleRenameCategory(id: string, name: string) {
    try {
      await updateSkillCategory(id, name, undefined);
      setCategories((prev) => prev.map((c) => (c.id === id ? { ...c, name } : c)));
    } catch (e) {
      logger.error('[skills] renameCategory failed:', e);
      notify(`重命名失败: ${e}`);
    }
  }

  // ── 换色 ──
  async function handleRecolorCategory(id: string, color: string) {
    try {
      await updateSkillCategory(id, undefined, color);
      setCategories((prev) => prev.map((c) => (c.id === id ? { ...c, color } : c)));
    } catch (e) {
      logger.error('[skills] recolorCategory failed:', e);
      notify(`换色失败: ${e}`);
    }
  }

  // ── 删除分类 ──
  function requestDeleteCategory(id: string) {
    const cat = categories.find((c) => c.id === id)
      ?? orderedCategories.find((c) => c.id === id);
    if (cat) setPendingDeleteCat(cat);
  }

  async function deleteCategoryNow(id: string) {
    try {
      await deleteSkillCategory(id);
      setCategories((prev) => prev.filter((c) => c.id !== id));
      setSkills((prev) =>
        prev.map((s) => (s.category === id ? { ...s, category: '_uncategorized' } : s))
      );
      notify('分类已删除');
    } catch (e) {
      logger.error('[skills] deleteCategory failed:', e);
      notify(`删除分类失败: ${e}`);
    }
  }

  async function confirmDeleteCategory() {
    if (!pendingDeleteCat) return;
    setDeletingCat(true);
    try {
      await deleteCategoryNow(pendingDeleteCat.id);
    } finally {
      setDeletingCat(false);
      setPendingDeleteCat(null);
    }
  }

  // ── 拖拽 skill（卡片级精确插入） ──
  async function handleMoveSkill(
    skillId: string,
    targetCategoryId: string,
    targetSkillId: string,
    position: 'before' | 'after',
  ) {
    const dragged = skills.find((s) => s.id === skillId);
    if (!dragged) return;

    // 计算拖放后的新顺序（targetCategoryId 下的 skill id 数组）
    const isSameCategory = dragged.category === targetCategoryId;
    // 目标分类下的现有 skill（排除被拖拽的）
    const targetList = skills.filter(
      (s) => s.category === targetCategoryId && s.id !== skillId,
    );

    let newOrder: string[];
    if (!targetSkillId) {
      // 空泳道或落点为空 → 追加到末尾
      newOrder = [...targetList.map((s) => s.id), skillId];
    } else {
      // 在 targetSkillId 之前/之后插入
      const idx = targetList.findIndex((s) => s.id === targetSkillId);
      if (idx < 0) {
        newOrder = [...targetList.map((s) => s.id), skillId];
      } else {
        const insertIdx = position === 'before' ? idx : idx + 1;
        newOrder = [
          ...targetList.slice(0, insertIdx).map((s) => s.id),
          skillId,
          ...targetList.slice(insertIdx).map((s) => s.id),
        ];
      }
    }

    // 乐观更新：先更新前端状态
    const original = [...skills];
    setSkills((prev) => {
      // 从原位置移除
      const others = prev.filter((s) => s.id !== skillId);
      // 更新 dragged 的 category
      const updated: Skill = { ...dragged, category: targetCategoryId };
      // 重新计算所有 skill 的 category + sort_order
      const reordered = others.map((s) => {
        if (s.category !== targetCategoryId) return s;
        // 目标分类下的 skill 按 newOrder 重新编号
        const newIdx = newOrder.indexOf(s.id);
        return newIdx >= 0 ? { ...s, sort_order: newIdx } : s;
      });
      const newDraggedIdx = newOrder.indexOf(skillId);
      updated.sort_order = newDraggedIdx >= 0 ? newDraggedIdx : targetList.length;
      return [...reordered, updated];
    });

    try {
      await reorderSkillsInCategory(targetCategoryId, newOrder);
      // 如果是跨分类移动，需要重排原分类的 sort_order
      if (!isSameCategory) {
        const oldCatSkills = original
          .filter((s) => s.category === dragged.category && s.id !== skillId)
          .map((s) => s.id);
        if (oldCatSkills.length > 0) {
          await reorderSkillsInCategory(dragged.category, oldCatSkills);
        }
      }
    } catch (e) {
      logger.error('[skills] moveSkill failed:', e);
      notify(`移动失败: ${e}`);
      setSkills(original);
    }
  }

  // ── 拖拽泳道头部重排 ──
  async function handleDropOnHeader(
    draggedId: string,
    targetId: string,
    position: 'before' | 'after'
  ) {
    const newOrder = [...orderedCategories];
    const draggedIdx = newOrder.findIndex((c) => c.id === draggedId);
    if (draggedIdx < 0) return;
    const [moved] = newOrder.splice(draggedIdx, 1);
    let targetIdx = newOrder.findIndex((c) => c.id === targetId);
    if (targetIdx < 0) return;
    if (position === 'after') targetIdx += 1;
    newOrder.splice(targetIdx, 0, moved);
    const ids = newOrder.map((c) => c.id);
    setCategories((prev) => {
      const map = new Map(prev.map((c) => [c.id, c]));
      return ids
        .map((id, i) => {
          const c = map.get(id);
          return c ? { ...c, sort_order: id === '_uncategorized' ? 9999 : i } : null;
        })
        .filter((c): c is SkillCategory => c !== null);
    });
    try {
      await reorderSkillCategories(ids);
    } catch (e) {
      logger.error('[skills] dropOnHeader failed:', e);
      notify(`重排失败: ${e}`);
      reloadSkills();
    }
  }

  // ── SOP 操作 ──
  async function handleGenerateSop(skill: Skill) {
    setGeneratingSopId(skill.id);
    try {
      const sop = await generateSopFromSkill(skill.id);
      setSops((prev) => [sop, ...prev]);
      setActiveTab('sops');
      notify(`已生成 SOP：${sop.title}`);
    } catch (e) {
      logger.error('[skills] generateSop failed:', e);
      notify(`生成 SOP 失败: ${e}`);
    }
    setGeneratingSopId(null);
  }

  function openSopModal(sop?: Sop, skillId?: string) {
    setSopModal({
      open: true,
      sop,
      skillId,
      title: sop?.title ?? (skillId ? skillTitleMap.get(skillId) ?? '新 SOP' : '新 SOP'),
      content: sop?.content ?? '',
      source: sop?.source ?? 'manual',
    });
  }

  async function handleSaveSop() {
    const { sop, skillId, title, content, source } = sopModal;
    try {
      if (sop) {
        await updateSop(sop.id, { title, content });
        setSops((prev) => prev.map((s) => (s.id === sop.id ? { ...s, title, content, updated_at: new Date().toISOString() } : s)));
      } else {
        const created = await createSop({ skillId, title, content, source });
        setSops((prev) => [created, ...prev]);
      }
      setSopModal((prev) => ({ ...prev, open: false }));
    } catch (e) {
      logger.error('[skills] saveSop failed:', e);
      notify(`保存 SOP 失败: ${e}`);
    }
  }

  async function confirmDeleteSop() {
    if (!pendingDeleteSop) return;
    setDeletingSop(true);
    try {
      await deleteSop(pendingDeleteSop.id);
      setSops((prev) => prev.filter((s) => s.id !== pendingDeleteSop.id));
      notify('SOP 已删除');
    } catch (e) {
      logger.error('[skills] deleteSop failed:', e);
      notify(`删除 SOP 失败: ${e}`);
    } finally {
      setDeletingSop(false);
      setPendingDeleteSop(null);
    }
  }

  return (
    <section className="module-view active skills-kanban">
      <div className="content-header">
        <h2 className="module-title">本地 Skill 库与 SOP</h2>
        <div className="topbar-actions">
          <button className="btn btn-secondary" onClick={handleDebug}>🔧 诊断</button>
          <button
            className="btn btn-secondary"
            onClick={handleTranslate}
            disabled={translating || skills.length === 0}
            title="将英文摘要批量翻译为中文"
          >
            {translating
              ? `翻译中 ${translateProgress?.done ?? 0}/${translateProgress?.total ?? 0}`
              : '🌐 翻译摘要'}
          </button>
          <button className="btn btn-secondary" onClick={handleScan} disabled={scanning}>
            {scanning ? '扫描中...' : '📂 扫描目录'}
          </button>
        </div>
      </div>

      {/* Tab 切换 */}
      <div className="skills-tabs">
        <button
          className={`skills-tab ${activeTab === 'skills' ? 'active' : ''}`}
          onClick={() => setActiveTab('skills')}
        >
          🧩 Skill 库
        </button>
        <button
          className={`skills-tab ${activeTab === 'sops' ? 'active' : ''}`}
          onClick={() => setActiveTab('sops')}
        >
          📋 SOP 库
        </button>
      </div>

      {translating && translateProgress && translateProgress.total > 0 && (
        <div className="translate-progress">
          <div
            className="translate-progress-bar"
            style={{ width: `${(translateProgress.done / translateProgress.total) * 100}%` }}
          />
          <span className="translate-progress-text">
            {translateProgress.done}/{translateProgress.total} — {translateProgress.current_title}
          </span>
        </div>
      )}

      {debugInfo && activeTab === 'skills' && (
        <pre className="clone-error" style={{ color: 'var(--fg)', background: 'var(--surface)', borderColor: 'var(--border)', maxHeight: 240 }}>
{debugInfo}
        </pre>
      )}

      {activeTab === 'skills' ? (
        /* Skill 库 */
        <>
          {skillsLoading ? (
            <p className="placeholder-hint">加载中...</p>
          ) : skills.length === 0 ? (
            <div className="empty-state">
              <p>尚无 Skill 资产，点击右上角「扫描目录」开始添加。</p>
            </div>
          ) : (
            <div className="lanes-container">
              {orderedCategories.map((cat) => (
                <SkillLane
                  key={cat.id}
                  category={cat}
                  skills={grouped.get(cat.id) || []}
                  onMoveSkill={handleMoveSkill}
                  onRenameCategory={handleRenameCategory}
                  onRecolorCategory={handleRecolorCategory}
                  onDeleteCategory={requestDeleteCategory}
                  onEditSkill={handleEdit}
                  onGenerateSop={handleGenerateSop}
                  generatingSkillId={generatingSopId}
                  onDropOnHeader={handleDropOnHeader}
                  isDragOver={dragOverState[cat.id] || null}
                  onDragOverChange={(state) =>
                    setDragOverState((prev) => ({ ...prev, [cat.id]: state }))
                  }
                />
              ))}
              <div className="add-lane" onClick={handleCreateCategory} title="新建分类泳道">
                <span className="add-lane-plus">+</span>
                <span className="add-lane-text">新建分类</span>
              </div>
            </div>
          )}
        </>
      ) : (
        /* SOP 库 */
        <>
          <div className="sop-toolbar">
            <button className="btn btn-primary btn-sm" onClick={() => openSopModal()}>
              + 手工创建 SOP
            </button>
          </div>
          {sopsLoading ? (
            <p className="placeholder-hint">加载中...</p>
          ) : sops.length === 0 ? (
            <div className="empty-state">
              <p>尚无 SOP。可以从某个 Skill 点击「生成 SOP」，或点击上方「手工创建 SOP」。</p>
            </div>
          ) : (
            <div className="sop-grid">
              {sops.map((sop) => (
                <article key={sop.id} className="sop-card">
                  <div className="sop-card-header">
                    <h4 className="sop-card-title">{sop.title}</h4>
                    <span className={`sop-source-badge ${sop.source}`}>
                      {sop.source === 'ai_decomposed' ? '🤖 AI 拆解' : '✍️ 手工'}
                    </span>
                  </div>
                  <p className="sop-card-skill">
                    {sop.skill_id ? `关联 Skill：${skillTitleMap.get(sop.skill_id) ?? '未知'}` : '未关联 Skill'}
                  </p>
                  <p className="sop-card-preview">
                    {sop.content
                      ? sop.content.slice(0, 120).replace(/[#*\-`]/g, '').trim() || '暂无内容'
                      : '暂无内容'}
                    {sop.content && sop.content.length > 120 ? '…' : ''}
                  </p>
                  <div className="sop-card-actions">
                    <button className="btn btn-secondary btn-sm" onClick={() => openSopModal(sop)}>
                      ✏️ 编辑
                    </button>
                    <button
                      className="btn btn-secondary btn-sm sop-delete-btn"
                      onClick={() => setPendingDeleteSop(sop)}
                    >
                      🗑️ 删除
                    </button>
                  </div>
                </article>
              ))}
            </div>
          )}
        </>
      )}

      {/* Skill 编辑弹窗 */}
      {editingSkill && (
        <div className="edit-overlay" onClick={() => setEditingSkill(null)}>
          <div
            className="edit-modal"
            role="dialog"
            aria-modal="true"
            aria-label={`编辑 ${editingSkill.title}`}
            onClick={(e) => e.stopPropagation()}
            onKeyDown={(e) => {
              if (e.key === 'Escape') {
                e.stopPropagation();
                setEditingSkill(null);
              }
            }}
          >
            <div className="edit-modal-header">
              <h3>{editingSkill.title}</h3>
              <div>
                <button className="btn btn-primary btn-sm" onClick={handleSaveEdit}>
                  💾 保存
                </button>
                <button className="btn btn-secondary btn-sm" onClick={() => setEditingSkill(null)}>
                  取消
                </button>
              </div>
            </div>
            <textarea
              className="edit-textarea"
              value={editContent}
              onChange={(e) => setEditContent(e.target.value)}
              spellCheck={false}
              autoFocus
            />
          </div>
        </div>
      )}

      {/* SOP 编辑弹窗 */}
      {sopModal.open && (
        <div className="edit-overlay" onClick={() => setSopModal((prev) => ({ ...prev, open: false }))}>
          <div
            className="edit-modal sop-edit-modal"
            role="dialog"
            aria-modal="true"
            aria-label={sopModal.sop ? `编辑 ${sopModal.title}` : '新建 SOP'}
            onClick={(e) => e.stopPropagation()}
            onKeyDown={(e) => {
              if (e.key === 'Escape') {
                e.stopPropagation();
                setSopModal((prev) => ({ ...prev, open: false }));
              }
            }}
          >
            <div className="edit-modal-header">
              <h3>{sopModal.sop ? '编辑 SOP' : '新建 SOP'}</h3>
              <div>
                <button className="btn btn-primary btn-sm" onClick={handleSaveSop}>
                  💾 保存
                </button>
                <button
                  className="btn btn-secondary btn-sm"
                  onClick={() => setSopModal((prev) => ({ ...prev, open: false }))}
                >
                  取消
                </button>
              </div>
            </div>
            <div className="sop-form">
              <label className="sop-form-label">
                标题
                <input
                  className="sop-form-input"
                  value={sopModal.title}
                  onChange={(e) => setSopModal((prev) => ({ ...prev, title: e.target.value }))}
                  placeholder="SOP 标题"
                />
              </label>
              <textarea
                className="edit-textarea sop-form-textarea"
                value={sopModal.content}
                onChange={(e) => setSopModal((prev) => ({ ...prev, content: e.target.value }))}
                placeholder="用 Markdown 编写操作步骤..."
                spellCheck={false}
                autoFocus={!sopModal.sop}
              />
              {sopModal.skillId && (
                <p className="sop-form-meta">
                  关联 Skill：{skillTitleMap.get(sopModal.skillId) ?? '未知'}
                </p>
              )}
            </div>
          </div>
        </div>
      )}

      {/* 删除分类确认 */}
      <ConfirmDialog
        open={pendingDeleteCat !== null}
        danger
        title="删除分类？"
        message={
          <>
            分类 <strong>{pendingDeleteCat?.name}</strong> 下的所有 Skill 将移入「未分类」。
            确定继续吗？此操作无法撤销。
          </>
        }
        confirmLabel="删除分类"
        loading={deletingCat}
        onConfirm={confirmDeleteCategory}
        onCancel={() => setPendingDeleteCat(null)}
      />

      {/* 删除 SOP 确认 */}
      <ConfirmDialog
        open={pendingDeleteSop !== null}
        danger
        title="删除 SOP？"
        message={
          <>
            确定删除 SOP <strong>{pendingDeleteSop?.title}</strong> 吗？此操作无法撤销。
          </>
        }
        confirmLabel="删除"
        loading={deletingSop}
        onConfirm={confirmDeleteSop}
        onCancel={() => setPendingDeleteSop(null)}
      />
    </section>
  );
}
