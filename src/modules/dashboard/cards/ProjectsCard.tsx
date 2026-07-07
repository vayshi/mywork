import { useMemo } from 'react';
import type { DashboardCard, ProjectsCardContent, Project } from '@/types';
import { getProjects } from '@/services/tauri';
import { useAsyncData } from '@/hooks/useAsyncData';
import { useAppStore } from '@/stores/appStore';

interface ProjectsCardProps {
  card: DashboardCard;
}

/** Safely parse ProjectsCardContent from the stored JSON. */
function parseContent(raw: string): ProjectsCardContent {
  try {
    const parsed = JSON.parse(raw) as ProjectsCardContent;
    if (parsed && typeof parsed === 'object') return parsed;
  } catch {
    /* fall through */
  }
  return {};
}

/** Format a due_date string into a short label; returns '' if empty. */
function formatDueLabel(due: string): string {
  if (!due) return '';
  return due.slice(0, 10);
}

/** Class modifier for a due date relative to today. */
function dueClass(due: string): string {
  if (!due) return '';
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  const target = new Date(due.slice(0, 10));
  if (Number.isNaN(target.getTime())) return '';
  const diff = (target.getTime() - today.getTime()) / 86_400_000;
  if (diff < 0) return 'expired';
  if (diff <= 3) return 'urgent';
  return '';
}

/**
 * Projects card — read-only facade over the `projects` table.
 * Clicking an item navigates to ProjectsModule with a focus target.
 */
export default function ProjectsCard({ card }: ProjectsCardProps) {
  const cfg = useMemo(() => parseContent(card.content), [card.content]);
  const limit = cfg.project_filter?.limit ?? 5;

  const { data: projects, loading } = useAsyncData<Project[]>(
    () => getProjects(),
    [card.id],
    false,
    [],
  );

  const setActiveModule = useAppStore((s) => s.setActiveModule);
  const setDashboardFocusTarget = useAppStore((s) => s.setDashboardFocusTarget);

  const visible = projects.slice(0, limit);

  const handleOpen = (p: Project) => {
    setActiveModule('projects');
    setDashboardFocusTarget({ module: 'projects', id: p.id });
  };

  return (
    <div className="dash-card projects-card">
      <div className="dash-card-header">
        <span className="badge">PROJECTS</span>
        <span style={{ marginLeft: 'auto', fontSize: 11 }}>
          共 {projects.length} 个
        </span>
      </div>

      <div className="projects-list">
        {loading && <div className="dash-card-empty">加载中...</div>}
        {!loading && visible.length === 0 && (
          <div className="dash-card-empty">暂无项目</div>
        )}
        {visible.map((p) => (
          <div
            key={p.id}
            className="projects-item"
            onClick={() => handleOpen(p)}
            title="点击打开项目详情"
          >
            <div className="projects-item-title">{p.title}</div>
            <div className="projects-progress-bar">
              <div
                className="projects-progress-fill"
                style={{ width: `${Math.min(100, Math.max(0, p.progress))}%` }}
              />
            </div>
            <div className="projects-item-meta">
              <span>{Math.round(p.progress)}%</span>
              {p.due_date && (
                <span className={`projects-item-due ${dueClass(p.due_date)}`}>
                  {formatDueLabel(p.due_date)}
                </span>
              )}
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
