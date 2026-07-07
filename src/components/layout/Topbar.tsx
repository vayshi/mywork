import { useNetworkStatus } from '@/hooks/useNetworkStatus';

export default function Topbar() {
  const { isOnline } = useNetworkStatus();

  const connLabel = isOnline ? '网络正常' : '无网络';
  const connClass = isOnline ? 'success' : 'warning';

  return (
    <header className="topbar">
      <div className="topbar-actions">
        <button className={`btn btn-secondary topbar-sync-btn status-${connClass}`}>
          <span className={`sync-dot ${connClass}`} />
          {connLabel}
        </button>
      </div>
    </header>
  );
}
