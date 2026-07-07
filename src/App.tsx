import { useState, useCallback, lazy, Suspense } from 'react';
import { useAppStore } from '@/stores/appStore';
import type { ModuleId } from '@/types';
import { useCmdK } from '@/hooks/useCmdK';
import Sidebar from './components/layout/Sidebar';
import Topbar from './components/layout/Topbar';
import GlobalSearch from './components/common/GlobalSearch';
import { NotifyProvider } from './hooks/useNotify';
import { useDueNotify } from './hooks/useDueNotify';
import './styles/app.css';

// Lazy-loaded modules — split into separate chunks
const DashboardModule = lazy(() => import('./modules/dashboard/DashboardModule'));
const ProjectsModule = lazy(() => import('./modules/projects/ProjectsModule'));
const SkillsModule = lazy(() => import('./modules/skills/SkillsModule'));
const WritingModule = lazy(() => import('./modules/writing/WritingModule'));
const ReviewModule = lazy(() => import('./modules/review/ReviewModule'));
const OnlineDocsModule = lazy(() => import('./modules/online-docs/OnlineDocsModule'));
const SettingsModule = lazy(() => import('./modules/settings/SettingsModule'));
const ConciergeModule = lazy(() => import('./modules/concierge/ConciergeModule'));

function ModuleFallback() {
  return <div className="module-placeholder"><p style={{ color: 'var(--muted)' }}>加载中...</p></div>;
}

export default function App() {
  const activeModule = useAppStore((s) => s.activeModule);
  const setActiveModule = useAppStore((s) => s.setActiveModule);
  const [searchOpen, setSearchOpen] = useState(false);

  // Cmd+K toggles search
  useCmdK(
    useCallback(() => setSearchOpen((prev) => !prev), []),
  );

  // P2-1 全局到期桌面通知（每 5 分钟轮询，按 taskId@today 去重）
  useDueNotify();

  const handleNavigate = useCallback(
    (module: string) => {
      setActiveModule(module as ModuleId);
    },
    [setActiveModule],
  );

  function renderModule() {
    const mod = (() => {
      switch (activeModule) {
        case 'dashboard': return <DashboardModule />;
        case 'projects': return <ProjectsModule />;
        case 'skills': return <SkillsModule />;
        case 'writing': return <WritingModule />;
        case 'review': return <ReviewModule />;
        case 'online-docs': return <OnlineDocsModule />;
        case 'settings': return <SettingsModule />;
        case 'concierge': return <ConciergeModule />;
        default: return <DashboardModule />;
      }
    })();
    return <Suspense fallback={<ModuleFallback />}>{mod}</Suspense>;
  }

  return (
    <NotifyProvider>
    <div className="app">
      <Sidebar />
      <main className="main">
        <Topbar />
        <div className="content">
          {renderModule()}
        </div>
      </main>

      {searchOpen && (
        <GlobalSearch
          onClose={() => setSearchOpen(false)}
          onNavigate={handleNavigate}
        />
      )}
    </div>
    </NotifyProvider>
  );
}
