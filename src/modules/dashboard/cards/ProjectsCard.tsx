import { useEffect, useMemo, useState } from 'react';
import type {
  DashboardCard,
  Project,
  ProjectRecentSub,
  ProjectsCardContent,
} from '@/types';
import {
  getProjects,
  getProjectRecentSubs,
  updateDashboardCard,
} from '@/services/tauri';
import { useAsyncData } from '@/hooks/useAsyncData';
import { useAppStore } from '@/stores/appStore';
import { useNotify } from '@/hooks/useNotify';
import { dueUrgencyClass, formatDueDate } from '@/utils/date';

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

/**
 * ProjectsCard — 项目工作区卡片。
 * 绑定单个项目（source_project_id），展示该项目近 N 天到期的未完成子任务。
 * 未绑定时显示项目选择器；点击任务跳转项目详情。
 */
export default function ProjectsCard({ card }: ProjectsCardProps) {
  const cfg = useMemo(() => parseContent(card.content), [card.content]);
  const days = cfg.days ?? 3;
  const { notify } = useNotify();
  const [selecting, setSelecting] = useState(false);
  // 本地维护绑定状态：初始来自 card.source_project_id，绑定/解绑后立即更新
  // 无需 reload 整个应用，组件自动重渲染。
  const [boundProjectId, setBoundProjectId] = useState(card.source_project_id || '');

  // 监听项目删除信号：若绑定的项目已被删除，自动解绑
  const projectDeletedSignal = useAppStore((s) => s.projectDeletedSignal);

  // 项目列表（用于绑定选择器 + 删除校验）— 依赖删除信号以获取最新列表
  const { data: allProjects } = useAsyncData<Project[]>(
    () => getProjects(),
    [boundProjectId, selecting, projectDeletedSignal],
    false,
    [],
  );

  // 绑定后加载近 N 天待办 — 依赖删除信号以在项目删除后刷新
  const { data: subs, loading } = useAsyncData<ProjectRecentSub[]>(
    () =>
      boundProjectId
        ? getProjectRecentSubs(boundProjectId, days)
        : Promise.resolve([]),
    [boundProjectId, days, projectDeletedSignal],
    false,
    [],
  );

  const setActiveModule = useAppStore((s) => s.setActiveModule);
  const setDashboardFocusTarget = useAppStore((s) => s.setDashboardFocusTarget);

  // 项目删除后，若 boundProjectId 已不在项目列表中，自动解绑
  useEffect(() => {
    if (boundProjectId && allProjects.length > 0 && !allProjects.some((p) => p.id === boundProjectId)) {
      setBoundProjectId('');
    }
  }, [boundProjectId, allProjects]);

  /** 绑定项目：持久化 source_project_id 并更新本地 state。 */
  const handleBindProject = async (p: Project) => {
    try {
      await updateDashboardCard(card.id, { sourceProjectId: p.id });
      setBoundProjectId(p.id);
      setSelecting(false);
      notify(`已绑定项目：${p.title}`);
    } catch (e) {
      notify(`绑定失败: ${e}`);
    }
  };

  /** 解绑项目：清空 source_project_id 并更新本地 state。 */
  const handleUnbind = async () => {
    try {
      await updateDashboardCard(card.id, { sourceProjectId: '' });
      setBoundProjectId('');
      notify('已解绑项目');
    } catch (e) {
      notify(`解绑失败: ${e}`);
    }
  };

  /** 点击任务跳转项目详情。 */
  const handleOpenTask = (sub: ProjectRecentSub) => {
    setActiveModule('projects');
    setDashboardFocusTarget({ module: 'projects', id: sub.project_id });
  };

  // 未绑定 — 显示选择器
  if (!boundProjectId) {
    return (
      <div className="dash-card projects-card">
        <div className="dash-card-header">
          <span className="badge">PROJECTS</span>
          <span style={{ marginLeft: 'auto', fontSize: 11 }}>未绑定</span>
        </div>
        <div className="projects-list">
          {!selecting && (
            <button
              className="projects-bind-btn"
              onClick={() => setSelecting(true)}
            >
              + 选择项目绑定
            </button>
          )}
          {selecting && (
            <>
              {allProjects.length === 0 && (
                <div className="dash-card-empty">暂无项目可选</div>
              )}
              {allProjects.map((p) => (
                <div
                  key={p.id}
                  className="projects-item"
                  onClick={() => handleBindProject(p)}
                  title="点击绑定该项目"
                >
                  <div className="projects-item-title">{p.title}</div>
                  <div className="projects-item-meta">
                    <span>{Math.round(p.progress)}%</span>
                    {p.due_date && (
                      <span className={`projects-item-due ${dueUrgencyClass(p.due_date)}`}>
                        {p.due_date.slice(0, 10)}
                      </span>
                    )}
                  </div>
                </div>
              ))}
              <button
                className="projects-bind-btn cancel"
                onClick={() => setSelecting(false)}
              >
                取消
              </button>
            </>
          )}
        </div>
      </div>
    );
  }

  // 已绑定 — 展示近 N 天待办
  const boundProject = allProjects.find((p) => p.id === boundProjectId);
  const projectTitle = subs[0]?.project_title || boundProject?.title || '已绑定项目';

  return (
    <div className="dash-card projects-card">
      <div className="dash-card-header">
        <span className="badge">PROJECTS</span>
        <span className="projects-bound-title" title={projectTitle}>
          {projectTitle}
        </span>
        <button
          className="projects-unbind-btn"
          onClick={handleUnbind}
          title="解绑项目"
        >
          换
        </button>
      </div>

      <div className="projects-list">
        {loading && <div className="dash-card-empty">加载中...</div>}
        {!loading && subs.length === 0 && (
          <div className="dash-card-empty">
            近 {days} 天无到期待办
          </div>
        )}
        {subs.map((sub) => (
          <div
            key={sub.id}
            className="projects-item"
            onClick={() => handleOpenTask(sub)}
            title={`${sub.main_title} → ${sub.title}`}
          >
            <div className="projects-item-title">{sub.title}</div>
            <div className="projects-item-meta">
              <span className="projects-item-main">{sub.main_title}</span>
              {sub.priority === 'high' || sub.priority === 'urgent' ? (
                <span className={`proj-priority-${sub.priority}`}>
                  {sub.priority === 'urgent' ? '紧急' : '高优'}
                </span>
              ) : null}
              {sub.due_date && (
                <span className={`projects-item-due ${dueUrgencyClass(sub.due_date)}`}>
                  {formatDueDate(sub.due_date)}
                </span>
              )}
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
