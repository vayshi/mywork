import { useState, useMemo } from 'react';
import {
  getBookmarks, getArchivedBookmarks, getFavoriteBookmarks,
  createBookmark, updateBookmark, updateBookmarkNotes,
  toggleBookmarkFavorite, toggleBookmarkArchived, deleteBookmark,
  searchBookmarks, aiTagBookmark, aiSummarizeBookmark, openExternalUrl,
} from '@/services/tauri';
import type { Bookmark } from '@/types';
import { useAsyncData } from '@/hooks/useAsyncData';
import { useNotify } from '@/hooks/useNotify';
import { ConfirmDialog } from '@/components/common';
import { parseTags } from '@/utils/tags';
import { logger } from '../../utils/logger';
import './online-docs.css';

type View = 'all' | 'favorite' | 'archived';
const PREVIEW_LIMIT = 4;

/**
 * 在线文档模块：书签管理（CRUD + 搜索 + 收藏 + 归档 + AI 标签 + AI 摘要）。
 * 卡片式布局：每张卡片承载一个分类，卡片内展示该书签预览，点击展开全部。
 */
export default function OnlineDocsModule() {
  const { data: bookmarks, reload } = useAsyncData<Bookmark[]>(
    () => getBookmarks(),
    [],
    true,
    [],
  );
  const { notify } = useNotify();

  const [view, setView] = useState<View>('all');
  const [searchQuery, setSearchQuery] = useState('');
  const [searchResults, setSearchResults] = useState<Bookmark[] | null>(null);
  const [showForm, setShowForm] = useState(false);
  const [editId, setEditId] = useState<string | null>(null);
  const [formCategory, setFormCategory] = useState('');
  const [formTitle, setFormTitle] = useState('');
  const [formUrl, setFormUrl] = useState('');
  const [formDescription, setFormDescription] = useState('');
  const [formTags, setFormTags] = useState('');
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [notesDraft, setNotesDraft] = useState('');
  const [pendingDelete, setPendingDelete] = useState<Bookmark | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [aiBusy, setAiBusy] = useState(false);
  const [expandedCats, setExpandedCats] = useState<Set<string>>(new Set());
  const [columns, setColumns] = useState<1 | 2 | 3>(2);

  const archivedList = useAsyncData<Bookmark[]>(
    () => getArchivedBookmarks(),
    [view],
    view === 'archived',
    [],
  );
  const favoriteList = useAsyncData<Bookmark[]>(
    () => getFavoriteBookmarks(),
    [view],
    view === 'favorite',
    [],
  );

  const displayList: Bookmark[] = useMemo(() => {
    if (searchResults) return searchResults;
    if (view === 'archived') return archivedList.data;
    if (view === 'favorite') return favoriteList.data;
    return bookmarks;
  }, [searchResults, view, archivedList.data, favoriteList.data, bookmarks]);

  const selected = useMemo(
    () => displayList.find((b) => b.id === selectedId) || null,
    [displayList, selectedId],
  );

  const grouped = useMemo(() => {
    const acc: Record<string, Bookmark[]> = {};
    for (const b of displayList) {
      const cat = b.category || '未分类';
      if (!acc[cat]) acc[cat] = [];
      acc[cat].push(b);
    }
    return acc;
  }, [displayList]);

  // ── 搜索 ──
  async function handleSearch(q: string) {
    setSearchQuery(q);
    if (!q.trim()) {
      setSearchResults(null);
      return;
    }
    try {
      setSearchResults(await searchBookmarks(q));
    } catch (e) {
      logger.error('[online-docs] search failed:', e);
      notify(`搜索失败: ${e}`);
    }
  }

  function switchView(next: View) {
    setView(next);
    setSearchQuery('');
    setSearchResults(null);
  }

  // ── 卡片展开/收起 ──
  function toggleCat(cat: string) {
    setExpandedCats((prev) => {
      const next = new Set(prev);
      if (next.has(cat)) next.delete(cat);
      else next.add(cat);
      return next;
    });
  }

  // ── 表单：新增 / 编辑 ──
  function openAddForm(category?: string) {
    setEditId(null);
    setFormCategory(category || '');
    setFormTitle('');
    setFormUrl('');
    setFormDescription('');
    setFormTags('');
    setShowForm(true);
  }

  function openEditForm(b: Bookmark) {
    setEditId(b.id);
    setFormCategory(b.category);
    setFormTitle(b.title);
    setFormUrl(b.url);
    setFormDescription(b.description || '');
    try {
      const tags = JSON.parse(b.tags || '[]') as string[];
      setFormTags(tags.join(', '));
    } catch {
      setFormTags('');
    }
    setShowForm(true);
  }

  function closeForm() {
    setShowForm(false);
  }

  function handleUrlChange(url: string) {
    setFormUrl(url);
    if (!formTitle.trim() && url.trim()) {
      try {
        setFormTitle(new URL(url.trim()).hostname);
      } catch {
        // invalid URL, skip auto-fill
      }
    }
  }

  async function handleSave() {
    if (!formTitle.trim() || !formUrl.trim()) return;
    const tags = formTags
      .split(',')
      .map((t) => t.trim())
      .filter(Boolean);
    try {
      if (editId) {
        await updateBookmark(
          editId,
          formCategory,
          formTitle.trim(),
          formUrl.trim(),
          formDescription.trim(),
          tags,
        );
      } else {
        await createBookmark(
          formCategory,
          formTitle.trim(),
          formUrl.trim(),
          formDescription.trim(),
          tags,
        );
      }
      closeForm();
      await reload();
      archivedList.reload();
      favoriteList.reload();
      notify(editId ? '书签已更新' : '书签已添加', 'success');
    } catch (e) {
      logger.error('[online-docs] saveBookmark failed:', e);
      notify(`保存书签失败: ${e}`);
    }
  }

  async function handleDelete(id: string) {
    try {
      await deleteBookmark(id);
      await reload();
      archivedList.reload();
      favoriteList.reload();
      if (selectedId === id) setSelectedId(null);
      notify('书签已删除', 'success');
    } catch (e) {
      logger.error('[online-docs] deleteBookmark failed:', e);
      notify(`删除书签失败: ${e}`);
    }
  }

  async function confirmDelete() {
    if (!pendingDelete) return;
    setDeleting(true);
    try {
      await handleDelete(pendingDelete.id);
    } finally {
      setDeleting(false);
      setPendingDelete(null);
    }
  }

  // ── 操作 ──
  function handleOpen(url: string) {
    openExternalUrl(url);
  }

  async function handleToggleFavorite(b: Bookmark) {
    try {
      await toggleBookmarkFavorite(b.id);
      await reload();
      favoriteList.reload();
    } catch (e) {
      logger.error('[online-docs] toggleFavorite failed:', e);
      notify(`操作失败: ${e}`);
    }
  }

  async function handleToggleArchived(b: Bookmark) {
    try {
      await toggleBookmarkArchived(b.id);
      await reload();
      archivedList.reload();
      favoriteList.reload();
      if (selectedId === b.id) setSelectedId(null);
    } catch (e) {
      logger.error('[online-docs] toggleArchived failed:', e);
      notify(`操作失败: ${e}`);
    }
  }

  function handleSelect(b: Bookmark) {
    setSelectedId(b.id);
    setNotesDraft(b.notes || '');
  }

  async function handleSaveNotes() {
    if (!selected) return;
    try {
      await updateBookmarkNotes(selected.id, notesDraft);
      await reload();
      notify('笔记已保存', 'success');
    } catch (e) {
      logger.error('[online-docs] saveNotes failed:', e);
      notify(`保存笔记失败: ${e}`);
    }
  }

  async function handleAiTag() {
    if (!selected) return;
    setAiBusy(true);
    try {
      const tags = await aiTagBookmark(selected.id);
      await reload();
      notify(`AI 已生成 ${tags.length} 个标签`, 'success');
    } catch (e) {
      logger.error('[online-docs] aiTag failed:', e);
      notify(`AI 标签失败: ${e}`);
    } finally {
      setAiBusy(false);
    }
  }

  async function handleAiSummarize() {
    if (!selected) return;
    setAiBusy(true);
    try {
      await aiSummarizeBookmark(selected.id);
      await reload();
      notify('AI 摘要已生成', 'success');
    } catch (e) {
      logger.error('[online-docs] aiSummarize failed:', e);
      notify(`AI 摘要失败: ${e}`);
    } finally {
      setAiBusy(false);
    }
  }

  function extractDomain(url: string): string {
    try {
      return new URL(url).hostname;
    } catch {
      return url;
    }
  }

  return (
    <section className="module-view active">
      <div className="docs-layout">
        {/* 主区域：工具栏 + 分类卡片网格 */}
        <div className="docs-main">
          <div className="docs-toolbar">
            <div className="docs-toolbar-title">
              <span>📑 书签</span>
              <button className="btn btn-primary btn-xs" onClick={() => openAddForm()}>＋ 添加书签</button>
            </div>
            <div className="docs-toolbar-controls">
              <input
                className="inline-input small docs-search-input"
                placeholder="🔍 搜索（标题/URL/标签/摘要/笔记）"
                value={searchQuery}
                onChange={(e) => handleSearch(e.target.value)}
              />
              <div className="docs-views">
                <button className={`docs-view-btn${view === 'all' ? ' active' : ''}`} onClick={() => switchView('all')}>全部</button>
                <button className={`docs-view-btn${view === 'favorite' ? ' active' : ''}`} onClick={() => switchView('favorite')}>⭐ 收藏</button>
                <button className={`docs-view-btn${view === 'archived' ? ' active' : ''}`} onClick={() => switchView('archived')}>📦 归档</button>
              </div>
              <div className="docs-cols" role="group" aria-label="卡片列数">
                <button className={`docs-view-btn${columns === 1 ? ' active' : ''}`} onClick={() => setColumns(1)} title="单列">▭</button>
                <button className={`docs-view-btn${columns === 2 ? ' active' : ''}`} onClick={() => setColumns(2)} title="双列">▭▭</button>
                <button className={`docs-view-btn${columns === 3 ? ' active' : ''}`} onClick={() => setColumns(3)} title="三列">▭▭▭</button>
              </div>
            </div>
          </div>

          {/* 分类卡片网格 */}
          <div className="docs-card-grid" data-cols={columns}>
            {Object.entries(grouped).map(([category, items]) => {
              const isExpanded = expandedCats.has(category);
              const preview = isExpanded ? items : items.slice(0, PREVIEW_LIMIT);
              const hiddenCount = items.length - preview.length;
              return (
                <div className="bookmark-category-card" key={category}>
                  <div className="card-head">
                    <div className="card-head-title">
                      <span className="card-icon">📂</span>
                      <span className="card-name" title={category}>{category}</span>
                      <span className="card-count">{items.length}</span>
                    </div>
                    {view === 'all' && !searchResults && (
                      <button className="btn-icon-sm" onClick={() => openAddForm(category)} title="在此分类添加书签">＋</button>
                    )}
                  </div>

                  <div className="card-body">
                    {preview.map((b) => (
                      <div
                        key={b.id}
                        className={`card-bookmark${selectedId === b.id ? ' active' : ''}`}
                        onClick={() => handleSelect(b)}
                      >
                        <div className="card-bookmark-info">
                          <span className="card-bookmark-title">
                            {b.favorite ? '⭐ ' : '🔗 '}{b.title}
                          </span>
                          <span className="card-bookmark-url">{extractDomain(b.url)}</span>
                          {b.ai_summary && (
                            <span className="card-bookmark-summary" title={b.ai_summary}>
                              {b.ai_summary.length > 48 ? b.ai_summary.slice(0, 48) + '…' : b.ai_summary}
                            </span>
                          )}
                        </div>
                        <div className="card-bookmark-actions">
                          <button className="btn-icon-sm" onClick={(e) => { e.stopPropagation(); handleOpen(b.url); }} title="在系统浏览器中打开">↗</button>
                          <button className="btn-icon-sm" onClick={(e) => { e.stopPropagation(); handleToggleFavorite(b); }} title="收藏">{b.favorite ? '★' : '☆'}</button>
                          <button className="btn-icon-sm" onClick={(e) => { e.stopPropagation(); openEditForm(b); }} title="编辑">✏️</button>
                          <button className="btn-icon-sm" onClick={(e) => { e.stopPropagation(); setPendingDelete(b); }} title="删除">✕</button>
                        </div>
                      </div>
                    ))}
                  </div>

                  {hiddenCount > 0 && (
                    <button className="card-foot" onClick={() => toggleCat(category)}>
                      查看全部 {items.length} 条 ▾
                    </button>
                  )}
                  {isExpanded && items.length > PREVIEW_LIMIT && (
                    <button className="card-foot" onClick={() => toggleCat(category)}>
                      收起 ▴
                    </button>
                  )}
                </div>
              );
            })}

            {displayList.length === 0 && (
              <div className="docs-grid-empty">
                <p style={{ margin: 0, fontSize: 15 }}>
                  {searchQuery ? '🔍 未找到匹配书签' : view === 'archived' ? '📦 无归档书签' : view === 'favorite' ? '⭐ 无收藏书签' : '📭 还没有书签'}
                </p>
                {!searchQuery && view === 'all' && (
                  <button className="btn btn-primary btn-xs" style={{ marginTop: 12 }} onClick={() => openAddForm()}>＋ 添加第一个书签</button>
                )}
              </div>
            )}
          </div>
        </div>

        {/* 右侧：详情面板 */}
        <div className="docs-detail">
          {selected ? (
            <div className="docs-detail-content">
              <div className="docs-detail-header">
                <h2 className="docs-detail-title">{selected.title}</h2>
                <div className="docs-detail-actions">
                  <button className="btn btn-primary btn-xs" onClick={() => handleOpen(selected.url)}>↗ 打开</button>
                  <button className="btn btn-secondary btn-xs" onClick={handleAiTag} disabled={aiBusy}>🏷 AI 标签</button>
                  <button className="btn btn-secondary btn-xs" onClick={handleAiSummarize} disabled={aiBusy}>📝 AI 摘要</button>
                  <button className="btn btn-secondary btn-xs" onClick={() => handleToggleArchived(selected)}>
                    {selected.archived ? '📤 取消归档' : '📦 归档'}
                  </button>
                </div>
              </div>

              <div className="docs-detail-meta">
                <div className="docs-meta-row">
                  <span className="docs-meta-label">URL</span>
                  <a className="docs-meta-link" onClick={() => handleOpen(selected.url)} title={selected.url}>
                    {selected.url}
                  </a>
                </div>
                <div className="docs-meta-row">
                  <span className="docs-meta-label">分类</span>
                  <span>{selected.category || '未分类'}</span>
                </div>
                {parseTags(selected.tags).length > 0 && (
                  <div className="docs-meta-row">
                    <span className="docs-meta-label">标签</span>
                    <div className="docs-tags">
                      {parseTags(selected.tags).map((t, i) => (
                        <span key={i} className="docs-tag-chip">{t}</span>
                      ))}
                    </div>
                  </div>
                )}
                <div className="docs-meta-row">
                  <span className="docs-meta-label">添加</span>
                  <span>{selected.created_at || '—'}</span>
                </div>
                <div className="docs-meta-row">
                  <span className="docs-meta-label">更新</span>
                  <span>{selected.updated_at || '—'}</span>
                </div>
              </div>

              {selected.description && (
                <div className="docs-section">
                  <h3 className="docs-section-title">描述</h3>
                  <p className="docs-section-text">{selected.description}</p>
                </div>
              )}

              {selected.ai_summary && (
                <div className="docs-section docs-ai-section">
                  <h3 className="docs-section-title">🤖 AI 摘要</h3>
                  <p className="docs-section-text">{selected.ai_summary}</p>
                </div>
              )}

              <div className="docs-section">
                <h3 className="docs-section-title">📝 笔记</h3>
                <textarea
                  className="docs-notes-textarea"
                  placeholder="添加你的私人笔记（自动保存到 FTS 索引，AI 可检索）"
                  value={notesDraft}
                  onChange={(e) => setNotesDraft(e.target.value)}
                  rows={6}
                />
                <button className="btn btn-primary btn-xs" onClick={handleSaveNotes} style={{ marginTop: 8 }}>
                  保存笔记
                </button>
              </div>
            </div>
          ) : (
            <div className="docs-detail-empty">
              <svg viewBox="0 0 24 24" width="48" height="48" fill="none" stroke="currentColor" style={{ opacity: 0.3, strokeWidth: 1.5 }}>
                <path d="M19 21l-7-5-7 5V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2z" />
              </svg>
              <p>从左侧选择书签查看详情</p>
              <p style={{ fontSize: 12, marginTop: 8 }}>点击书签标题右侧 ↗ 在系统浏览器中打开</p>
              <p style={{ fontSize: 12, marginTop: 4 }}>AI 生成的标签与摘要会被 FTS5 索引，可在知识库检索</p>
            </div>
          )}
        </div>
      </div>

      {/* 新增 / 编辑 模态框 */}
      {showForm && (
        <div
          className="modal-overlay"
          onClick={(e) => { if (e.target === e.currentTarget) closeForm(); }}
        >
          <div className="modal" onClick={(e) => e.stopPropagation()}>
            <div className="modal-header">
              <span className="modal-icon">🔖</span>
              <span className="modal-title">{editId ? '编辑书签' : '添加书签'}</span>
            </div>
            <div className="docs-form-modal">
              <label>分类</label>
              <input className="inline-input small" placeholder="分类（如：设计、开发、阅读）" value={formCategory} onChange={(e) => setFormCategory(e.target.value)} />
              <label>标题</label>
              <input className="inline-input small" placeholder="标题" value={formTitle} onChange={(e) => setFormTitle(e.target.value)} />
              <label>URL</label>
              <input className="inline-input small" placeholder="URL (https://...)" value={formUrl} onChange={(e) => handleUrlChange(e.target.value)} />
              <label>描述（可选）</label>
              <input className="inline-input small" placeholder="描述" value={formDescription} onChange={(e) => setFormDescription(e.target.value)} />
              <label>标签（逗号分隔）</label>
              <input className="inline-input small" placeholder="标签，如：react, css" value={formTags} onChange={(e) => setFormTags(e.target.value)} />
            </div>
            <div className="modal-actions">
              <button className="modal-btn cancel" onClick={closeForm}>取消</button>
              <button
                className="modal-btn confirm"
                onClick={handleSave}
                disabled={!formTitle.trim() || !formUrl.trim()}
              >
                {editId ? '更新' : '添加'}
              </button>
            </div>
          </div>
        </div>
      )}

      <ConfirmDialog
        open={pendingDelete !== null}
        danger
        title="删除书签？"
        message={
          <>
            确定要删除书签 <strong>{pendingDelete?.title}</strong> 吗？此操作无法撤销。
          </>
        }
        confirmLabel="删除"
        loading={deleting}
        onConfirm={confirmDelete}
        onCancel={() => setPendingDelete(null)}
      />
    </section>
  );
}
