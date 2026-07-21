import { useAppStore } from '@/stores/appStore';
import type { ModuleId } from '@/types';
import navItems from './navConfig';
import SidebarChat from './SidebarChat';
import {
  IconProjects, IconSkills, IconWriting, IconOnlineDocs,
  IconReview, IconSettings, IconDashboard, IconMemory, IconKnowledge,
} from '@/components/icons';

const iconMap: Record<ModuleId, React.FC<{ size?: number; className?: string }>> = {
  dashboard: IconDashboard,
  projects: IconProjects,
  memory: IconMemory,
  skills: IconSkills,
  writing: IconWriting,
  'online-docs': IconOnlineDocs,
  review: IconReview,
  knowledge: IconKnowledge,
  settings: IconSettings,
};

export default function Sidebar() {
  const activeModule = useAppStore((s) => s.activeModule);
  const setActiveModule = useAppStore((s) => s.setActiveModule);

  const systemItems = navItems.filter((i) => i.id === 'settings');
  const workspaceItems = navItems.filter((i) => i.id !== 'settings');

  return (
    <aside className="sidebar">
      {/* Brand */}
      <div className="sidebar-brand">
        <span className="brand-mark">&lt;/&gt;</span>
        <div>
          <div className="brand-title">Personal OS</div>
          <div className="brand-subtitle">Local-first Workspace</div>
        </div>
      </div>

      {/* Nav — Workspace */}
      <nav className="sidebar-nav">
        <div className="nav-section-title">Workspace</div>
        {workspaceItems.map((item) => {
          const Icon = iconMap[item.id];
          return (
            <button
              key={item.id}
              className={`nav-item${activeModule === item.id ? ' active' : ''}`}
              onClick={() => setActiveModule(item.id)}
            >
              <Icon />
              <span className="nav-label">{item.label}</span>
            </button>
          );
        })}

        {/* Nav — System */}
        <div className="nav-section-title">System</div>
        {systemItems.map((item) => {
          const Icon = iconMap[item.id];
          return (
            <button
              key={item.id}
              className={`nav-item${activeModule === item.id ? ' active' : ''}`}
              onClick={() => setActiveModule(item.id)}
            >
              <Icon />
              <span className="nav-label">{item.label}</span>
            </button>
          );
        })}
      </nav>

      <SidebarChat />
    </aside>
  );
}
