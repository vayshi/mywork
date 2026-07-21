import { useState, useCallback, lazy, Suspense, useMemo, useEffect } from 'react';
import { useAppStore } from '@/stores/appStore';
import type { ModuleId } from '@/types';
import { useCmdK } from '@/hooks/useCmdK';
import Sidebar from './components/layout/Sidebar';
import Topbar from './components/layout/Topbar';
import GlobalSearch from './components/common/GlobalSearch';
import { NotifyProvider } from '@/hooks/useNotify';
import { useDueNotify } from '@/hooks/useDueNotify';
import './styles/app.css';

// Lazy-loaded modules — split into separate chunks
const DashboardModule = lazy(() => import('./modules/dashboard/DashboardModule'));
const ProjectsModule = lazy(() => import('./modules/projects/ProjectsModule'));
const SkillsModule = lazy(() => import('./modules/skills/SkillsModule'));
const WritingModule = lazy(() => import('./modules/writing/WritingModule'));
const ReviewModule = lazy(() => import('./modules/review/ReviewModule'));
const OnlineDocsModule = lazy(() => import('./modules/online-docs/OnlineDocsModule'));
const SettingsModule = lazy(() => import('./modules/settings/SettingsModule'));
const MemoryModule = lazy(() => import('./modules/memory/MemoryModule'));
const KnowledgeModule = lazy(() => import('./modules/knowledge/KnowledgeModule'));

/** 模块 ID → 懒加载组件映射 */
const MODULE_COMPONENTS: Record<ModuleId, React.LazyExoticComponent<React.ComponentType>> = {
  dashboard: DashboardModule,
  projects: ProjectsModule,
  skills: SkillsModule,
  writing: WritingModule,
  review: ReviewModule,
  'online-docs': OnlineDocsModule,
  settings: SettingsModule,
  memory: MemoryModule,
  knowledge: KnowledgeModule,
};

/** 全部模块 ID 列表（用于 Keep-Alive 渲染） */
const ALL_MODULE_IDS = Object.keys(MODULE_COMPONENTS) as ModuleId[];

function ModuleFallback() {
  return <div className="module-placeholder"><p style={{ color: 'var(--muted)' }}>加载中...</p></div>;
}

/**
 * 单个 Keep-Alive 模块面板。
 * - active=false 时通过 CSS display:none 隐藏，不卸载组件
 * - 首次挂载由父组件的 mountedSet 控制，挂载后永不卸载
 */
function ModulePanel({
  moduleId,
  active,
  mounted,
}: {
  moduleId: ModuleId;
  active: boolean;
  mounted: boolean;
}) {
  if (!mounted) return null;
  const Component = MODULE_COMPONENTS[moduleId];
  return (
    <div className={`module-panel${active ? '' : ' hidden'}`} aria-hidden={!active}>
      <Suspense fallback={<ModuleFallback />}>
        <Component />
      </Suspense>
    </div>
  );
}

export default function App() {
  const activeModule = useAppStore((s) => s.activeModule);
  const setActiveModule = useAppStore((s) => s.setActiveModule);
  const [searchOpen, setSearchOpen] = useState(false);
  // 已挂载模块集合：模块首次激活后加入，保持挂载不卸载（Keep-Alive）
  // 用 useState 而非 useRef：state 更新触发重渲染，确保新激活模块被渲染（ref 变更不触发重渲染会导致白屏）
  const [mountedSet, setMountedSet] = useState<Set<ModuleId>>(() => new Set([activeModule]));
  useEffect(() => {
    setMountedSet((prev) => (prev.has(activeModule) ? prev : new Set([...prev, activeModule])));
  }, [activeModule]);

  // Cmd+K toggles search
  useCmdK(
    useCallback(() => setSearchOpen((prev) => !prev), []),
  );

  // P2-1 全局到期桌面通知（每 5 分钟轮询，按 taskId@today 去重）
  useDueNotify();

  const handleNavigate = useCallback(
    (module: string) => {
      const VALID_MODULES: ModuleId[] = ['dashboard', 'projects', 'skills', 'writing', 'online-docs', 'review', 'settings', 'memory', 'knowledge'];
      if (VALID_MODULES.includes(module as ModuleId)) {
        setActiveModule(module as ModuleId);
      }
    },
    [setActiveModule],
  );

  // 稳定引用：避免每次重渲染都生成新数组
  const panels = useMemo(
    () =>
      ALL_MODULE_IDS.map((id) => (
        <ModulePanel
          key={id}
          moduleId={id}
          active={id === activeModule}
          mounted={mountedSet.has(id)}
        />
      )),
    [activeModule, mountedSet],
  );

  return (
    <NotifyProvider>
    <div className="app">
      <Sidebar />
      <main className="main">
        <Topbar />
        <div className="content">
          {panels}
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
