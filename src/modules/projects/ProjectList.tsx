import { useState, useEffect } from 'react';
import { getProjects, createProject, deleteProject } from '@/services/tauri';
import { ProgressBar } from '@/components/common';
import type { Project } from '@/types';
import { useAsyncData } from '@/hooks/useAsyncData';

interface ProjectListProps {
  onSelectProject: (id: string) => void;
  startCreating?: boolean;
  onConsumedCreate?: () => void;
}

const EMPTY_FORM = { title: '', description: '', owner: '', due_date: '' };

export default function ProjectList({ onSelectProject, startCreating, onConsumedCreate }: ProjectListProps) {
  const { data: projects, loading, reload } = useAsyncData<Project[]>(
    () => getProjects(),
    [],
    true,
  );
  const [showForm, setShowForm] = useState(false);
  const [form, setForm] = useState(EMPTY_FORM);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');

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
      await reload();;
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

  if (loading) {
    return <div className="view-section active"><p className="placeholder-hint">加载中...</p></div>;
  }

  return (
    <div className="view-section active">
      {/* Action row */}
      <div className="inline-add-row" style={{ marginBottom: 16 }}>
        <div style={{ flex: 1 }} />
        <button className="btn btn-primary btn-sm" onClick={openCreate}>+ 新建项目</button>
      </div>

      {error && <p className="placeholder-hint" style={{ color: 'var(--danger, #e5484d)' }}>{error}</p>}

      {/* Create form */}
      {showForm && (
        <div className="project-create-form" style={{
          border: '1px solid var(--border, #e5e5e5)',
          borderRadius: 10,
          padding: 16,
          marginBottom: 16,
          background: 'var(--bg-soft, rgba(0,0,0,0.02))',
          display: 'grid',
          gap: 10,
        }}>
          <input
            className="inline-input"
            placeholder="项目标题 *"
            value={form.title}
            onChange={(e) => setForm((f) => ({ ...f, title: e.target.value }))}
            onKeyDown={(e) => e.key === 'Enter' && handleCreate()}
            autoFocus
          />
          <input
            className="inline-input"
            placeholder="描述（可选）"
            value={form.description}
            onChange={(e) => setForm((f) => ({ ...f, description: e.target.value }))}
          />
          <div style={{ display: 'flex', gap: 10 }}>
            <input
              className="inline-input"
              style={{ flex: 1 }}
              placeholder="负责人"
              value={form.owner}
              onChange={(e) => setForm((f) => ({ ...f, owner: e.target.value }))}
            />
            <input
              className="inline-input"
              style={{ flex: 1 }}
              type="date"
              placeholder="截止日期"
              value={form.due_date}
              onChange={(e) => setForm((f) => ({ ...f, due_date: e.target.value }))}
            />
          </div>
          <div style={{ display: 'flex', gap: 8, justifyContent: 'flex-end' }}>
            <button className="btn btn-primary btn-sm" onClick={handleCreate} disabled={saving}>
              {saving ? '创建中...' : '创建'}
            </button>
            <button className="btn btn-secondary btn-sm" onClick={() => { setShowForm(false); setError(''); }} disabled={saving}>
              取消
            </button>
          </div>
        </div>
      )}

      <div className="project-list">
        {projects.length === 0 && !showForm && (
          <div className="empty-state">
            <p>还没有项目，点击 "+ 新建项目" 创建第一个项目</p>
          </div>
        )}
        {projects.map((project) => (
          <div
            key={project.id}
            className="project-item"
            onClick={() => onSelectProject(project.id)}
          >
            <div className="project-info">
              <div className="project-title">{project.title}</div>
              <div className="project-desc">{project.description}</div>
              <div className="project-meta">
                <span>👤 {project.owner || '本人'}</span>
                <span>📅 {project.due_date || '待定'}</span>
              </div>
            </div>
            <div className="project-progress-col">
              <div className="num" style={{ fontSize: 13, fontWeight: 600, marginBottom: 4, display: 'flex', alignItems: 'center', gap: 8 }}>
                <span>{project.progress.toFixed(0)}%</span>
                <button
                  className="btn-icon"
                  onClick={(e) => handleDelete(project.id, e)}
                  title="删除项目"
                  style={{ fontSize: 12 }}
                >✕</button>
              </div>
              <ProgressBar value={project.progress} />
            </div>
          </div>
        ))}
      </div>
    </div>
  );
}
