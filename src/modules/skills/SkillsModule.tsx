import { useState } from 'react';
import {
  getSkills,
  scanSkillsDirectory,
  gitCloneSkills,
  getSetting,
  readTextFile,
  writeTextFile,
} from '@/services/tauri';
import type { Skill } from '@/types';
import { useAsyncData } from '@/hooks/useAsyncData';
import './skills.css';

export default function SkillsModule() {
  const {
    data: skills,
    loading,
    reload,
  } = useAsyncData<Skill[]>(() => getSkills(), [], true);
  const [scanning, setScanning] = useState(false);
  const [cloneUrl, setCloneUrl] = useState('');
  const [cloneTarget, setCloneTarget] = useState('');
  const [cloneLoading, setCloneLoading] = useState(false);
  const [cloneError, setCloneError] = useState('');
  const [editingSkill, setEditingSkill] = useState<Skill | null>(null);
  const [editContent, setEditContent] = useState('');

  // ── Scan Directory ──
  async function handleScan() {
    setScanning(true);
    try {
      const root = await getSetting('skills_root').catch(() => '');
      const dir = root || './skills';
      await scanSkillsDirectory(dir);
      await reload();
    } catch (e) {
      console.error('Scan failed:', e);
    }
    setScanning(false);
  }

  // ── GitHub Clone ──
  async function handleClone() {
    if (!cloneUrl.trim()) return;
    setCloneLoading(true);
    setCloneError('');
    try {
      const target = cloneTarget.trim() || './skills';
      await gitCloneSkills(cloneUrl.trim(), target);
      setCloneUrl('');
      setCloneTarget('');
      await scanSkillsDirectory(target);
      await reload();
    } catch (e) {
      setCloneError(String(e));
    }
    setCloneLoading(false);
  }

  // ── Edit Content ──
  async function handleEdit(skill: Skill) {
    setEditingSkill(skill);
    try {
      const content = await readTextFile(skill.file_path);
      setEditContent(content);
    } catch {
      setEditContent(`# ${skill.title}\n\n> ${skill.excerpt}\n\n<!-- Create content here -->`);
    }
  }

  async function handleSaveEdit() {
    if (!editingSkill) return;
    try {
      await writeTextFile(editingSkill.file_path, editContent);
      setEditingSkill(null);
      await reload();
    } catch (e) {
      console.error('Save failed:', e);
    }
  }

  return (
    <section className="module-view active">
      <div className="content-header">
        <h2 className="module-title">本地 Skill 库与 SOP</h2>
        <div className="topbar-actions">
          <button className="btn btn-secondary" onClick={handleScan} disabled={scanning}>
            {scanning ? '扫描中...' : '📂 扫描目录'}
          </button>
        </div>
      </div>

      {/* GitHub Clone Row */}
      <div className="clone-row">
        <input
          className="inline-input"
          placeholder="GitHub 仓库 URL (e.g. https://github.com/user/pm-skill)"
          value={cloneUrl}
          onChange={(e) => setCloneUrl(e.target.value)}
        />
        <input
          className="inline-input narrow"
          placeholder="目标路径"
          value={cloneTarget}
          onChange={(e) => setCloneTarget(e.target.value)}
        />
        <button className="btn btn-primary" onClick={handleClone} disabled={cloneLoading}>
          {cloneLoading ? '克隆中...' : '📦 克隆'}
        </button>
      </div>
      {cloneError && <p className="clone-error">{cloneError}</p>}

      {/* Card Grid */}
      {loading ? (
        <p className="placeholder-hint">加载中...</p>
      ) : skills.length === 0 ? (
        <div className="empty-state">
          <p>尚无 Skill 资产。扫描本地目录或从 GitHub 克隆来添加。</p>
        </div>
      ) : (
        <div className="card-grid">
          {skills.map((skill) => {
            let tags: string[] = [];
            try { tags = JSON.parse(skill.tags); } catch { tags = []; }
            return (
              <article key={skill.id} className="skill-card">
                <div className="skill-title">{skill.title}</div>
                <p className="skill-excerpt">{skill.excerpt || '暂无摘要'}</p>
                {tags.length > 0 && (
                  <div className="card-tags">
                    {tags.map((tag, i) => (
                      <span key={i} className="tag">{tag}</span>
                    ))}
                  </div>
                )}
                <div className="card-actions">
                  <button className="btn btn-secondary" style={{ flex: 1, padding: '4px 0', fontSize: 12 }} onClick={() => handleEdit(skill)}>
                    ✏️ 编辑内容
                  </button>
                  <button className="btn btn-secondary" style={{ flex: 1, padding: '4px 0', fontSize: 12, borderColor: 'var(--accent)', color: 'var(--accent)' }} onClick={() => handleEdit(skill)}>
                    🔍 深度拆解
                  </button>
                </div>
              </article>
            );
          })}
        </div>
      )}

      {/* Edit Modal */}
      {editingSkill && (
        <div className="edit-overlay" onClick={() => setEditingSkill(null)}>
          <div className="edit-modal" onClick={(e) => e.stopPropagation()}>
            <div className="edit-modal-header">
              <h3>{editingSkill.title}</h3>
              <div>
                <button className="btn btn-primary btn-sm" onClick={handleSaveEdit}>💾 保存</button>
                <button className="btn btn-secondary btn-sm" onClick={() => setEditingSkill(null)}>取消</button>
              </div>
            </div>
            <textarea
              className="edit-textarea"
              value={editContent}
              onChange={(e) => setEditContent(e.target.value)}
              spellCheck={false}
            />
          </div>
        </div>
      )}
    </section>
  );
}
