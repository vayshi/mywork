import { useState, useEffect } from 'react';
import { useAppStore } from '@/stores/appStore';
import ProjectList from './ProjectList';
import ProjectDetail from './ProjectDetail';
import KanbanBoard from './KanbanBoard';
import TimeViews from './TimeViews';
import GanttChart from './GanttChart';
import BacklogView from './BacklogView';
import './projects.css';

type ProjectView = 'list' | 'detail' | 'kanban' | 'today' | 'overdue' | 'gantt' | 'backlog';

export interface ProjectViewProps {
  onNavigate: (view: ProjectView, projectId?: string) => void;
}

export default function ProjectsModule() {
  const [view, setView] = useState<ProjectView>('list');
  const [activeProjectId, setActiveProjectId] = useState<string | null>(null);
  const [createSignal, setCreateSignal] = useState(0);

  // Subscribe to the global "create project" trigger from Topbar / GlobalSearch.
  // `createProjectSignal` lives in the store; when it changes we switch to list
  // view and bump a local counter to re-mount ProjectList (which opens its form).
  const createProjectSignal = useAppStore((s) => s.createProjectSignal);

  // Cross-module focus target — set by dashboard cards when the user clicks a
  // linked project/task. We jump to detail view and clear the target.
  const dashboardFocusTarget = useAppStore((s) => s.dashboardFocusTarget);
  const setDashboardFocusTarget = useAppStore((s) => s.setDashboardFocusTarget);

  const handleNavigate = (target: ProjectView, projectId?: string) => {
    if (projectId) setActiveProjectId(projectId);
    setView(target);
  };

  useEffect(() => {
    if (createProjectSignal > 0) {
      setView('list');
      setCreateSignal(createProjectSignal);
    }
  }, [createProjectSignal]);

  useEffect(() => {
    if (dashboardFocusTarget && dashboardFocusTarget.module === 'projects' && dashboardFocusTarget.id) {
      setActiveProjectId(dashboardFocusTarget.id);
      setView('detail');
      setDashboardFocusTarget(null);
    }
  }, [dashboardFocusTarget, setDashboardFocusTarget]);

  const tabs: { key: ProjectView; label: string }[] = [
    { key: 'list', label: '项目列表' },
    { key: 'kanban', label: '待办看板' },
    { key: 'gantt', label: '甘特图' },
    { key: 'backlog', label: 'Backlog' },
    { key: 'today', label: '今日视图' },
    { key: 'overdue', label: '已逾期' },
  ];

  return (
    <section className="module-view active">
      <div className="content-header">
        <div className="module-tabs">
          {tabs.map((tab) => (
            <button
              key={tab.key}
              className={`module-tab${view === tab.key ? ' active' : ''}`}
              onClick={() => handleNavigate(tab.key)}
            >
              {tab.label}
            </button>
          ))}
        </div>
      </div>

      {view === 'list' && (
        <ProjectList
          key={createSignal}
          startCreating={createSignal > 0}
          onConsumedCreate={() => {}}
          onSelectProject={(id) => handleNavigate('detail', id)}
        />
      )}

      {view === 'detail' && activeProjectId && (
        <ProjectDetail
          projectId={activeProjectId}
          onBack={() => setView('list')}
        />
      )}

      {view === 'kanban' && (
        <KanbanBoard projectId={activeProjectId || ''} />
      )}

      {(view === 'today' || view === 'overdue') && (
        <TimeViews view={view} />
      )}

      {view === 'gantt' && (
        <GanttChart projectId={activeProjectId || ''} />
      )}

      {view === 'backlog' && (
        <BacklogView projectId={activeProjectId || ''} />
      )}
    </section>
  );
}
