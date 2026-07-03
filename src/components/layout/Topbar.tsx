import { IconSearch } from '@/components/icons';
import { useNetworkStatus } from '@/hooks/useNetworkStatus';
import { useAppStore } from '@/stores/appStore';

interface TopbarProps {
  onSearchOpen?: () => void;
}

export default function Topbar({ onSearchOpen }: TopbarProps) {
  const { isOnline } = useNetworkStatus();
  const setActiveModule = useAppStore((s) => s.setActiveModule);
  const triggerCreateProject = useAppStore((s) => s.triggerCreateProject);

  const syncLabel = isOnline ? '已同步' : '离线';
  const syncClass = isOnline ? 'success' : 'warning';

  function handleNew() {
    // Switch to projects module, then request the create form to open.
    setActiveModule('projects');
    triggerCreateProject();
  }

  return (
    <header className="topbar">
      <label className="search" onClick={onSearchOpen} style={{ cursor: 'pointer' }}>
        <IconSearch />
        <input
          type="text"
          placeholder="Global Search (Ctrl+K)..."
          onFocus={(e) => {
            e.target.blur();
            onSearchOpen?.();
          }}
          readOnly
        />
        <kbd className="search-hint">⌘K</kbd>
      </label>
      <div className="topbar-actions">
        <button className={`btn btn-secondary topbar-sync-btn status-${syncClass}`}>
          <span className={`sync-dot ${syncClass}`} />
          {syncLabel}
        </button>
        <button className="btn btn-primary" onClick={handleNew}>+ 新建</button>
      </div>
    </header>
  );
}
