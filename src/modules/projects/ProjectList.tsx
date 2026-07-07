import { useState, useEffect } from 'react';
import { getProjects, createProject, deleteProject, getHealthScores } from '@/services/tauri';
import { ProgressBar } from '@/components/common';
import type { Project, HealthScore } from '@/types';
import { useAsyncData } from '@/hooks/useAsyncData';

interface ProjectListProps {
  onSelectProject: (id: string) => void;
  startCreating?: boolean;
  onConsumedCreate?: () => void;
}

const EMPTY_FORM = { title: '', description: '', owner: '', due_date: '', tags: '' };

export default function ProjectList({ onSelectProject, startCreating, onConsumedCreate }: ProjectListProps) {
  const { data: projects, loading, reload } = useAsyncData<Project[]>(
    () => getProjects(),
    [],
    true,
    [],
  );
  const [showForm, setShowForm] = useState(false);
  const [form, setForm] = useState(EMPTY_FORM);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  // 哨兵健康度（P0-1）：项目卡片徽标数据源
  const [health, setHealth] = useState<Record<string, HealthScore>>({});

  // 项目列表变化（含增删/重载）后刷新健康度
  useEffect(() => {
    getHealthScores()
      .then((list) => setHealth(Object.fromEntries(list.map((h) => [h.project_id, h]))))
      .catch(() => {});
  }, [projects]);

  // Open the create form when parent (Topbar / GlobalSearch) requests it
  useEffect(() => {
    if (startCreating) {
      setShowForm(true);
      onConsumedCreate?.();
    }
  }, [startCreating, onConsumedCreate]);

  function openCreate() {
    setForm(EMPTY_FORM);
    setError('');
    setShowForm(true);
  }

  async function handleCreate() {
    if (!form.title.trim()) {
      setError('请填写项目标题');
      return;
    }
    setSaving(true);
    setError('');
    try {
      await createProject(
        form.title.trim(),
        form.description.trim(),
        form.owner.trim(),
        form.due_date,
      );
      setForm(EMPTY_FORM);
      setShowForm(false);
      await reload();
    } catch (e) {
      setError(`创建失败: ${e}`);
    }
    setSaving(false);
  }

  async function handleDelete(id: string, e: React.MouseEvent) {
    e.stopPropagation();
    if (!confirm('确定删除该项目及其所有任务？')) return;
    try {
      await deleteProject(id);
      await reload();
    } catch (e2) {
      setError(`删除失败: ${e2}`);
    }
  }

  // Parse tags from comma-separated string
  function parseTags(tagStr: string): string[] {
    return tagStr
      .split(',')
      .map((t) => t.trim())
      .filter((t) => t.length > 0);
  }

  // Format due date for display
  function formatDueDate(dateStr: string): string {
    if (!dateStr) return '待定';
    try {
      const date = new Date(dateStr);
      const today = new Date();
      const diffTime = date.getTime() - today.getTime();
      const diffDays = Math.ceil(diffTime / (1000 * 60 * 60 * 24));
      
      if (diffDays < 0) return `已逾期 ${Math.abs(diffDays)} 天`;
      if (diffDays === 0) return '今天截止';
      if (diffDays === 1) return '明天截止';
      if (diffDays <= 7) return `${diffDays} 天后截止`;
      
      return date.toLocaleDateString('zh-CN', { month: 'short', day: 'numeric' });
    } catch {
      return dateStr;
    }
  }

  // Determine due date status
  function getDueDateStatus(dateStr: string): 'overdue' | 'urgent' | 'normal' | 'none' {
    if (!dateStr) return 'none';
    try {
      const date = new Date(dateStr);
      const today = new Date();
      const diffTime = date.getTime() - today.getTime();
      const diffDays = Math.ceil(diffTime / (1000 * 60 * 60 * 24));
      
      if (diffDays < 0) return 'overdue';
      if (diffDays <= 3) return 'urgent';
      return 'normal';
    } catch {
      return 'normal';
    }
  }

  // Overall project status — combines progress & due date for the accent bar / badge
  function getProjectStatus(project: Project): 'ontrack' | 'urgent' | 'overdue' | 'done' {
    if (project.progress >= 100) return 'done';
    const due = getDueDateStatus(project.due_date);
    if (due === 'overdue') return 'overdue';
    if (due === 'urgent') return 'urgent';
    return 'ontrack';
  }

  const STATUS_LABELS: Record<string, string> = {
    ontrack: '进行中',
    urgent: '紧急',
    overdue: '逾期',
    done: '已完成',
  };

  // First letter of title for the avatar circle
  function getAvatarChar(title: string): string {
    const t = title.trim();
    return t ? t[0].toUpperCase() : '·';
  }

  if (loading) {
    return <div className="view-section active"><p className="placeholder-hint">加载中...</p></div>;
  }

  return (
    <div className="view-section active">
      {/* Action row */}
      <div className="project-list-header">
        <h3 className="project-list-title">项目列表</h3>
        <button className="btn btn-primary btn-sm" onClick={openCreate}>+ 新建项目</button>
      </div>

      {error && <div className="error-banner">{error}</div>}

      {/* Create form */}
      {showForm && (
        <div className="project-create-form">
          <div className="form-section">
            <label className="form-label">项目标题 *</label>
            <input
              className="form-input"
              placeholder="输入项目标题"
              value={form.title}
              onChange={(e) => setForm((f) => ({ ...f, title: e.target.value }))}
              onKeyDown={(e) => e.key === 'Enter' && handleCreate()}
              autoFocus
            />
          </div>

          <div className="form-section">
            <label className="form-label">描述（可选）</label>
            <input
              className="form-input"
              placeholder="项目描述或目标"
              value={form.description}
              onChange={(e) => setForm((f) => ({ ...f, description: e.target.value }))}
            />
          </div>

          <div className="form-row">
            <div className="form-section">
              <label className="form-label">负责人</label>
              <input
                className="form-input"
                placeholder="项目负责人"
                value={form.owner}
                onChange={(e) => setForm((f) => ({ ...f, owner: e.target.value }))}
              />
            </div>
            <div className="form-section">
              <label className="form-label">截止日期</label>
              <input
                className="form-input"
                type="date"
                value={form.due_date}
                onChange={(e) => setForm((f) => ({ ...f, due_date: e.target.value }))}
              />
            </div>
          </div>

          <div className="form-section">
            <label className="form-label">标签（逗号分隔）</label>
            <input
              className="form-input"
              placeholder="如：重要, 进行中, 高优先级"
              value={form.tags}
              onChange={(e) => setForm((f) => ({ ...f, tags: e.target.value }))}
            />
          </div>

          <div className="form-actions">
            <button className="btn btn-primary" onClick={handleCreate} disabled={saving}>
              {saving ? '创建中...' : '创建项目'}
            </button>
            <button className="btn btn-secondary" onClick={() => { setShowForm(false); setError(''); }} disabled={saving}>
              取消
            </button>
          </div>
        </div>
      )}

      {/* Project List */}
      <div className="project-list">
        {projects.length === 0 && !showForm && (
          <div className="empty-state">
            <div className="empty-icon">📋</div>
            <p className="empty-title">还没有项目</p>
            <p className="empty-desc">点击 "+ 新建项目" 创建第一个项目</p>
          </div>
        )}

        {projects.map((project) => {
          const status = getProjectStatus(project);
          return (
          <div
            key={project.id}
            className={`project-card status-${status}`}
            onClick={() => onSelectProject(project.id)}
          >
            {/* Card Header */}
            <div className="card-header">
              <div className="card-title-section">
                <div className="card-avatar">{getAvatarChar(project.title)}</div>
                <div className="card-title-wrap">
                  <h4 className="card-title">{project.title}</h4>
                  <span className={`card-status ${status}`}>{STATUS_LABELS[status]}</span>
                  {health[project.id] && (
                    <span
                      className={`health-pill level-${health[project.id].level}`}
                      title="哨兵健康度（本地规则气压表）"
                    >
                      {health[project.id].score}
                    </span>
                  )}
                  <button
                    className="card-delete-btn"
                    onClick={(e) => handleDelete(project.id, e)}
                    title="删除项目"
                  >
                    ✕
                  </button>
                </div>
              </div>
              {project.description && (
                <p className="card-description">{project.description}</p>
              )}
            </div>

            {/* Card Body */}
            <div className="card-body">
              {/* Progress Section */}
              <div className="progress-section">
                <div className="progress-header">
                  <span className="progress-label">进度</span>
                  <span className="progress-value">{project.progress.toFixed(0)}%</span>
                </div>
                <ProgressBar value={project.progress} />
              </div>

              {/* Metadata Section */}
              <div className="metadata-section">
                {project.owner && (
                  <div className="metadata-item">
                    <span className="metadata-icon">👤</span>
                    <span className="metadata-text">{project.owner}</span>
                  </div>
                )}
                {project.due_date && (
                  <div className={`metadata-item due-date ${getDueDateStatus(project.due_date)}`}>
                    <span className="metadata-icon">📅</span>
                    <span className="metadata-text">{formatDueDate(project.due_date)}</span>
                  </div>
                )}
              </div>

              {/* Tags Section */}
              {project.tags && (
                <div className="tags-section">
                  {parseTags(project.tags).map((tag, idx) => (
                    <span key={idx} className="tag">
                      {tag}
                    </span>
                  ))}
                </div>
              )}
            </div>

            {/* Card Footer */}
            <div className="card-footer">
              <span className="card-action-hint">点击查看详情 →</span>
            </div>
          </div>
          );
        })}
      </div>
    </div>
  );
}
