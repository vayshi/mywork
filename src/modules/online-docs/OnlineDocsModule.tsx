import { useState } from 'react';
import {
  getBookmarks, createBookmark, updateBookmark, deleteBookmark, openExternalUrl,
} from '@/services/tauri';
import type { Bookmark } from '@/types';
import { useAsyncData } from '@/hooks/useAsyncData';
import { useNotify } from '@/hooks/useNotify';
import './online-docs.css';

export default function OnlineDocsModule() {
  const { data: bookmarks, reload } = useAsyncData<Bookmark[]>(
    () => getBookmarks(),
    [],
    true,
    [],
  );
  const [activeUrl, setActiveUrl] = useState<string | null>(null);
  const [activeTitle, setActiveTitle] = useState('');
  const [showForm, setShowForm] = useState(false);
  const [editId, setEditId] = useState<string | null>(null);
  const [formCategory, setFormCategory] = useState('');
  const { notify } = useNotify();
  const [formTitle, setFormTitle] = useState('');
  const [formUrl, setFormUrl] = useState('');

  const grouped = bookmarks.reduce<Record<string, Bookmark[]>>((acc, b) => {
    const cat = b.category || '未分类';
    if (!acc[cat]) acc[cat] = [];
    acc[cat].push(b);
    return acc;
  }, {});

  // ── Form: Add / Edit ──
  function openAddForm(category?: string) {
    setEditId(null);
    setFormCategory(category || '');
    setFormTitle('');
    setFormUrl('');
    setShowForm(true);
  }

  function handleUrlChange(url: string) {
    setFormUrl(url);
    if (!formTitle.trim() && url.trim()) {
      try {
        const hostname = new URL(url.trim()).hostname;
        setFormTitle(hostname);
      } catch {
        // invalid URL, skip auto-fill
      }
    }
  }

  function openEditForm(b: Bookmark) {
    setEditId(b.id);
    setFormCategory(b.category);
    setFormTitle(b.title);
    setFormUrl(b.url);
    setShowForm(true);
  }

  async function handleSave() {
    if (!formTitle.trim() || !formUrl.trim()) return;
    try {
      if (editId) {
        await updateBookmark(editId, formCategory, formTitle.trim(), formUrl.trim());
      } else {
        await createBookmark(formCategory, formTitle.trim(), formUrl.trim());
      }
      setShowForm(false);
      await reload();
    } catch (e) {
      console.error('Save bookmark failed:', e);
    }
  }

  async function handleDelete(id: string) {
    try {
      await deleteBookmark(id);
      await reload();
      if (activeUrl) setActiveUrl(null);
    } catch (e) { notify(`删除书签失败: ${e}`); }
  }

  function handleOpen(url: string, title: string) {
    setActiveUrl(url);
    setActiveTitle(title);
  }

  function handleOpenExternal(url: string) {
    openExternalUrl(url);
  }

  // ── Extract domain for display ──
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
        {/* Left: Bookmarks sidebar */}
        <div className="docs-sidebar">
          <div className="docs-sidebar-header">
            <span className="docs-sidebar-title">📑 书签</span>
            <button className="btn-icon-sm" onClick={() => openAddForm()} title="添加书签">+</button>
          </div>

          {/* Add/Edit form */}
          {showForm && (
            <div className="docs-form">
              <input className="inline-input small" placeholder="分类" value={formCategory} onChange={(e) => setFormCategory(e.target.value)} />
              <input className="inline-input small" placeholder="标题" value={formTitle} onChange={(e) => setFormTitle(e.target.value)} />
              <input className="inline-input small" placeholder="URL (https://...)" value={formUrl} onChange={(e) => handleUrlChange(e.target.value)} />
              <div className="docs-form-actions">
                <button className="btn btn-primary btn-xs" onClick={handleSave}>{editId ? '更新' : '添加'}</button>
                <button className="btn btn-secondary btn-xs" onClick={() => setShowForm(false)}>取消</button>
              </div>
            </div>
          )}

          {/* Bookmark list grouped by category */}
          <div className="docs-bookmark-scroll">
            {Object.entries(grouped).map(([category, items]) => (
              <div key={category}>
                <div className="docs-category-header">
                  <span>📂 {category}</span>
                  <button className="btn-icon-sm" onClick={() => openAddForm(category)}>+</button>
                </div>
                {items.map((b) => (
                  <div
                    key={b.id}
                    className={`docs-bookmark-item${activeUrl === b.url ? ' active' : ''}`}
                    onClick={() => handleOpen(b.url, b.title)}
                  >
                    <div className="docs-bookmark-info">
                      <span className="docs-bookmark-title">🔗 {b.title}</span>
                      <span className="docs-bookmark-url">{extractDomain(b.url)}</span>
                    </div>
                    <div className="docs-bookmark-actions">
                      <button className="btn-icon-sm" onClick={(e) => { e.stopPropagation(); openEditForm(b); }} title="编辑">✏️</button>
                      <button className="btn-icon-sm" onClick={(e) => { e.stopPropagation(); handleDelete(b.id); }} title="删除">✕</button>
                    </div>
                  </div>
                ))}
              </div>
            ))}

            {bookmarks.length === 0 && !showForm && (
              <div className="docs-empty">点击 + 添加书签</div>
            )}
          </div>
        </div>

        {/* Right: Embedded browser */}
        <div className="docs-browser">
          {/* Browser chrome */}
          <div className="browser-header">
            <div className="browser-dots">
              <span style={{ background: '#ff5f57' }} />
              <span style={{ background: '#ffbd2e' }} />
              <span style={{ background: '#28c840' }} />
            </div>
            <div className="browser-url-bar">
              <span className="browser-url-lock">🔒</span>
              <span className="browser-url-text">{activeUrl || 'https://'}</span>
            </div>
            <button
              className="btn-icon-sm"
              onClick={() => activeUrl && handleOpenExternal(activeUrl)}
              title="在系统浏览器中打开"
              style={{ color: 'var(--muted)' }}
            >
              ↗
            </button>
          </div>

          {/* Content area */}
          <div className="browser-content">
            {activeUrl ? (
              <iframe
                src={activeUrl}
                className="browser-iframe"
                title={activeTitle}
                sandbox="allow-scripts allow-same-origin allow-forms"
                referrerPolicy="no-referrer"
              />
            ) : (
              <div className="browser-welcome">
                <svg viewBox="0 0 24 24" width="48" height="48" fill="none" stroke="currentColor" style={{ opacity: 0.3, strokeWidth: 1.5 }}>
                  <rect x="3" y="3" width="18" height="18" rx="2" ry="2" />
                  <line x1="9" y1="3" x2="9" y2="21" />
                </svg>
                <p>从左侧选择书签</p>
                <p style={{ fontSize: 12, marginTop: 8 }}>点击 ↗ 在系统浏览器中打开</p>
              </div>
            )}
          </div>
        </div>
      </div>
    </section>
  );
}
