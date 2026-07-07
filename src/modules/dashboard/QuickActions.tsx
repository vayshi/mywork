import { useState } from 'react';
import type { Bookmark } from '@/types';
import {
  getBookmarks,
  createBookmark,
  deleteBookmark,
  openExternalUrl,
} from '@/services/tauri';
import { useAsyncData } from '@/hooks/useAsyncData';
import { useNotify } from '@/hooks/useNotify';
import { useAppStore } from '@/stores/appStore';
import type { ModuleId } from '@/types';

/** Bookmarks in this category are rendered as Quick Action buttons. */
const QUICK_ACTION_CATEGORY = '_quick_action';

/** Module ids that Quick Actions can navigate to (vs. external URLs). */
const NAV_MODULES: ModuleId[] = ['projects', 'skills', 'writing', 'online-docs', 'review', 'settings'];

/**
 * Quick Actions widget — reuses the bookmarks table with a reserved category.
 * Each entry is either an external URL or a `module:<id>` deep-link.
 */
export default function QuickActions() {
  const { data: bookmarks, loading, setData } = useAsyncData<Bookmark[]>(
    () => getBooks(),
    [],
    false,
    [],
  );
  const [newTitle, setNewTitle] = useState('');
  const [newTarget, setNewTarget] = useState('');
  const { notify } = useNotify();
  const setActiveModule = useAppStore((s) => s.setActiveModule);

  /** Fetch only quick-action bookmarks (client-side filter keeps IPC simple). */
  async function getBooks(): Promise<Bookmark[]> {
    const all = await getBookmarks();
    return all.filter((b) => b.category === QUICK_ACTION_CATEGORY);
  }

  const handleAdd = async () => {
    const title = newTitle.trim();
    const url = newTarget.trim();
    if (!title || !url) return;
    try {
      const created = await createBookmark(QUICK_ACTION_CATEGORY, title, url);
      setData((prev) => [...prev, created]);
      setNewTitle('');
      setNewTarget('');
    } catch (e) {
      notify(`添加失败: ${e}`);
    }
  };

  const handleDelete = async (id: string) => {
    try {
      await deleteBookmark(id);
      setData((prev) => prev.filter((b) => b.id !== id));
    } catch (e) {
      notify(`删除失败: ${e}`);
    }
  };

  /** Resolve a target string into either a module navigation or external URL. */
  const handleActivate = (url: string) => {
    if (url.startsWith('module:')) {
      const mod = url.slice('module:'.length) as ModuleId;
      if (NAV_MODULES.includes(mod)) {
        setActiveModule(mod);
        return;
      }
    }
    openExternalUrl(url).catch((e) => notify(`打开失败: ${e}`));
  };

  return (
    <div className="dash-widget">
      <div className="dash-widget-title">
        <span>Quick Actions</span>
        <span style={{ fontSize: 10, opacity: 0.6 }}>{bookmarks.length}</span>
      </div>

      <div className="dash-widget-body">
        {loading && <div className="dash-card-empty">加载中...</div>}
        {!loading && bookmarks.length === 0 && (
          <div className="dash-card-empty">暂无快捷入口</div>
        )}

        <div className="quick-actions-grid">
          {bookmarks.map((b) => (
            <div
              key={b.id}
              className="quick-action-btn"
              onClick={() => handleActivate(b.url)}
              title={b.url}
            >
              <span className="quick-action-label">{b.title}</span>
              <button
                className="quick-action-delete"
                onClick={(e) => {
                  e.stopPropagation();
                  handleDelete(b.id);
                }}
                title="删除"
              >
                ×
              </button>
            </div>
          ))}
        </div>

        <div className="quick-action-add">
          <input
            placeholder="名称"
            value={newTitle}
            onChange={(e) => setNewTitle(e.target.value)}
          />
          <input
            placeholder="URL 或 module:projects"
            value={newTarget}
            onChange={(e) => setNewTarget(e.target.value)}
            onKeyDown={(e) => e.key === 'Enter' && handleAdd()}
          />
          <button className="todo-add-btn" onClick={handleAdd}>+</button>
        </div>
      </div>
    </div>
  );
}
