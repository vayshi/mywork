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
  moveSkillCategory,
  reorderSkillCategories,
  debugSkillsState,
} from '@/services/tauri';
import type { Skill, SkillCategory } from '@/types';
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

/**
 * SkillsModule — Skill 库看板视图
 *
 * 横向泳道布局：每个分类一个泳道，同分类卡片集中展示。
 * 支持：扫描目录、翻译摘要（异步+进度）、新建分类（永久空白泳道 + 按钮）、卡片跨泳道拖拽、泳道头部拖拽排序。
 */
export default function SkillsModule() {
  const {
    data: skills,
    loading,
    reload,
    setData: setSkills,
  } = useAsyncData<Skill[]>(() => getSkills(), [], true, []);
  const { data: categories, setData: setCategories } = useAsyncData<SkillCategory[]>(
    () => getSkillCategories(),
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
        // 组件在 listen resolve 前已卸载，立即取消订阅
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

  /** 批量翻译摘要为中文（异步，带进度反馈） */
  async function handleTranslate() {
    setTranslating(true);
    setTranslateProgress({ done: 0, total: 0, current_title: '' });
    try {
      const count = await translateSkillExcerpts();
      if (count > 0) {
        notify(`已翻译 ${count} 条摘要`);
        await reload();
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

  /** 运行诊断，显示数据库实际状态 */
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

  /** 有序分类列表（categories 表 + 兜底孤立分类） */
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
      // _uncategorized 永远在末尾
      if (a.id === '_uncategorized') return 1;
      if (b.id === '_uncategorized') return -1;
      return a.sort_order - b.sort_order;
    });
  }, [categories, grouped]);

  // ── 扫描目录 ──
  async function handleScan() {
    setScanning(true);
    try {
      const root = await getSetting('skills_root').catch((e) => { logger.warn('[skills] getSetting skipped:', e); return ''; });
      const dir = root || './skills';
      await scanSkillsDirectory(dir);
      await reload();
      // 同步刷新分类列表（扫描可能新建 tag 分类）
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
      await reload();
    } catch (e) {
      logger.error('[skills] saveEdit failed:', e);
      notify(`保存失败: ${e}`);
    }
  }

  // ── 新建空白分类泳道 ──
  async function handleCreateCategory() {
    try {
      // 创建一个名为"新分类"的泳道（用户可双击重命名）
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

  // ── 删除分类（经确认弹窗后执行）──
  function requestDeleteCategory(id: string) {
    const cat = categories.find((c) => c.id === id)
      ?? orderedCategories.find((c) => c.id === id);
    if (cat) setPendingDeleteCat(cat);
  }

  async function deleteCategoryNow(id: string) {
    try {
      await deleteSkillCategory(id);
      setCategories((prev) => prev.filter((c) => c.id !== id));
      // 本地立即把该分类下的 skill 归入未分类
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

  // ── 拖拽 skill 到其他泳道 ──
  async function handleMoveSkill(skillId: string, targetCategoryId: string, newSortOrder: number) {
    const original = skills.find((s) => s.id === skillId);
    if (!original) return;
    // 乐观更新
    setSkills((prev) => {
      const others = prev.filter((s) => s.id !== skillId);
      return [...others, { ...original, category: targetCategoryId, sort_order: newSortOrder }];
    });
    try {
      await moveSkillCategory(skillId, targetCategoryId, newSortOrder);
    } catch (e) {
      logger.error('[skills] moveSkill failed:', e);
      notify(`移动失败: ${e}`);
      // 回滚
      setSkills((prev) => {
        const others = prev.filter((s) => s.id !== skillId);
        return [...others, original];
      });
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
    // 乐观更新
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
      reload();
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

      {/* 翻译进度条 */}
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

      {/* 诊断信息 */}
      {debugInfo && (
        <pre className="clone-error" style={{ color: 'var(--fg)', background: 'var(--surface)', borderColor: 'var(--border)', maxHeight: 240 }}>
{debugInfo}
        </pre>
      )}

      {/* 看板（横向泳道） */}
      {loading ? (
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
              onDropOnHeader={handleDropOnHeader}
              isDragOver={dragOverState[cat.id] || null}
              onDragOverChange={(state) =>
                setDragOverState((prev) => ({ ...prev, [cat.id]: state }))
              }
            />
          ))}
          {/* 永久存在的空白新建泳道：点击 + 创建新分类 */}
          <div className="add-lane" onClick={handleCreateCategory} title="新建分类泳道">
            <span className="add-lane-plus">+</span>
            <span className="add-lane-text">新建分类</span>
          </div>
        </div>
      )}

      {/* 编辑弹窗 */}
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
    </section>
  );
}
