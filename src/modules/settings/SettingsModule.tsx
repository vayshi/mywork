import { useState, useEffect } from 'react';
import {
  getSetting, setSetting,
  detectCliTool, gitStatus, gitCommitPush,
} from '@/services/tauri';
import type { CliToolInfo, GitStatus as GitStatusType } from '@/services/tauri';
import { open } from '@tauri-apps/plugin-dialog';
import './settings.css';

export default function SettingsModule() {
  const [workspaceRoot, setWorkspaceRoot] = useState('');
  const [skillsRoot, setSkillsRoot] = useState('');
  const [reviewRoot, setReviewRoot] = useState('');
  const [theme, setTheme] = useState<'light' | 'dark'>(() => {
    return (document.documentElement.getAttribute('data-theme') as 'light' | 'dark') || 'light';
  });
  const [claudeInfo, setClaudeInfo] = useState<CliToolInfo | null>(null);
  const [openCodeInfo, setOpenCodeInfo] = useState<CliToolInfo | null>(null);
  const [gitInfo, setGitInfo] = useState<GitStatusType | null>(null);
  const [commitMessage, setCommitMessage] = useState('');
  const [pushing, setPushing] = useState(false);
  const [pushResult, setPushResult] = useState('');
  const [saving, setSaving] = useState(false);
  const [saveMsg, setSaveMsg] = useState('');

  useEffect(() => {
    loadSettings();
  }, []);

  async function loadSettings() {
    try {
      setWorkspaceRoot(await getSetting('workspace_root').catch(() => ''));
      setSkillsRoot(await getSetting('skills_root').catch(() => ''));
      setReviewRoot(await getSetting('review_root').catch(() => ''));
    } catch { /* ignore */ }
    detectTools();
    checkGit();
  }

  // ── CLI Detection ──
  async function detectTools() {
    try {
      setClaudeInfo(await detectCliTool('claude'));
    } catch { setClaudeInfo({ name: 'claude', found: false, path: '', version: null }); }
    try {
      setOpenCodeInfo(await detectCliTool('opencode'));
    } catch { setOpenCodeInfo({ name: 'opencode', found: false, path: '', version: null }); }
  }

  // ── Git Status ──
  async function checkGit() {
    try {
      const info = await gitStatus('.');
      setGitInfo(info);
    } catch { setGitInfo(null); }
  }

  async function handleCommitPush() {
    if (!commitMessage.trim()) return;
    setPushing(true);
    setPushResult('');
    try {
      const result = await gitCommitPush('.', commitMessage.trim());
      setPushResult(result);
      setCommitMessage('');
      await checkGit();
    } catch (e) {
      setPushResult(String(e));
    }
    setPushing(false);
  }

  // ── Theme ──
  function handleThemeChange(newTheme: 'light' | 'dark') {
    setTheme(newTheme);
    document.documentElement.setAttribute('data-theme', newTheme);
    localStorage.setItem('personal-os-theme', newTheme);
  }

  useEffect(() => {
    const saved = localStorage.getItem('personal-os-theme') as 'light' | 'dark' | null;
    if (saved) {
      setTheme(saved);
      document.documentElement.setAttribute('data-theme', saved);
    }
  }, []);

  // ── Save ──
  async function handleSave() {
    setSaving(true);
    setSaveMsg('');
    try {
      await setSetting('workspace_root', workspaceRoot);
      await setSetting('skills_root', skillsRoot);
      await setSetting('review_root', reviewRoot);
      setSaveMsg('✅ 配置已保存');
    } catch (e) {
      setSaveMsg(`❌ 保存失败: ${e}`);
    }
    setSaving(false);
    setTimeout(() => setSaveMsg(''), 3000);
  }

  return (
    <section className="module-view active">
      <div className="settings-container">
        <h2 className="settings-page-title">系统与 CLI 设置</h2>

        {/* ── Data Vault ── */}
        <div className="settings-group">
          <div className="settings-group-title">📦 数据主权路由 (Data Vault)</div>
          <div className="form-row">
            <label>本地工作区根目录</label>
            <div className="path-input-row">
              <input type="text" value={workspaceRoot} onChange={(e) => setWorkspaceRoot(e.target.value)} placeholder="/Users/workspace/personal-os-vault" />
              <button className="btn btn-secondary btn-sm" onClick={async () => {
                const dir = await open({ directory: true, multiple: false, title: '选择工作区根目录' });
                if (dir) setWorkspaceRoot(dir as string);
              }}>📁 浏览</button>
            </div>
          </div>
          <div className="form-row">
            <label>Skill 目录路径</label>
            <div className="path-input-row">
              <input type="text" value={skillsRoot} onChange={(e) => setSkillsRoot(e.target.value)} placeholder="./skills" />
              <button className="btn btn-secondary btn-sm" onClick={async () => {
                const dir = await open({ directory: true, multiple: false, title: '选择 Skill 目录' });
                if (dir) setSkillsRoot(dir as string);
              }}>📁 浏览</button>
            </div>
          </div>
          <div className="form-row">
            <label>复盘目录路径</label>
            <div className="path-input-row">
              <input type="text" value={reviewRoot} onChange={(e) => setReviewRoot(e.target.value)} placeholder="./reviews" />
              <button className="btn btn-secondary btn-sm" onClick={async () => {
                const dir = await open({ directory: true, multiple: false, title: '选择复盘目录' });
                if (dir) setReviewRoot(dir as string);
              }}>📁 浏览</button>
            </div>
          </div>
        </div>

        {/* ── Theme ── */}
        <div className="settings-group">
          <div className="settings-group-title">🎨 外观主题</div>
          <div className="form-row">
            <label>界面主题</label>
            <div className="cli-row">
              <button
                className={`btn btn-sm ${theme === 'light' ? 'btn-primary' : 'btn-secondary'}`}
                onClick={() => handleThemeChange('light')}
              >
                ☀️ 浅色
              </button>
              <button
                className={`btn btn-sm ${theme === 'dark' ? 'btn-primary' : 'btn-secondary'}`}
                onClick={() => handleThemeChange('dark')}
              >
                🌙 深色
              </button>
            </div>
          </div>
        </div>

        {/* ── CLI Bindings ── */}
        <div className="settings-group">
          <div className="settings-group-title">🤖 AI Agent 环境绑定</div>
          <p className="settings-hint">系统会自动检测 CLI 工具链。绑定后，侧边栏对话框可直接唤起并执行本地脚本。</p>

          <div className="form-row">
            <label>Claude Code (Anthropic CLI)</label>
            <div className="cli-row">
              <span className={`status-badge ${claudeInfo?.found ? 'success' : 'warning'}`}>
                {claudeInfo?.found ? `✅ 已绑定 ${claudeInfo.version ? `(${claudeInfo.version})` : ''}` : '⚠️ 未发现'}
              </span>
              <button className="btn btn-secondary btn-sm" onClick={detectTools}>重新检测</button>
            </div>
            {claudeInfo?.found && <span className="cli-path">{claudeInfo.path}</span>}
          </div>

          <div className="form-row">
            <label>Open Code (开源本地大模型 CLI)</label>
            <div className="cli-row">
              <span className={`status-badge ${openCodeInfo?.found ? 'success' : 'warning'}`}>
                {openCodeInfo?.found ? `✅ 已绑定 ${openCodeInfo.version ? `(${openCodeInfo.version})` : ''}` : '⚠️ 未发现环境变量'}
              </span>
              <button className="btn btn-secondary btn-sm" onClick={detectTools}>重新检测</button>
            </div>
          </div>
        </div>

        {/* ── Git Backup ── */}
        <div className="settings-group">
          <div className="settings-group-title">🔁 版本控制与备份</div>
          {gitInfo ? (
            <div className="git-panel">
              <div className="git-info-grid">
                <div className="git-info-item">
                  <span className="git-label">分支</span>
                  <span className="git-value num">{gitInfo.branch}</span>
                </div>
                <div className="git-info-item">
                  <span className="git-label">未暂改</span>
                  <span className="git-value num">{gitInfo.changes}</span>
                </div>
                <div className="git-info-item">
                  <span className="git-label">领先/落后</span>
                  <span className="git-value num">+{gitInfo.ahead}/-{gitInfo.behind}</span>
                </div>
              </div>
              <div className="git-last-commit">
                <span className="git-label">最后提交</span>
                <span className="git-value">{gitInfo.last_commit}</span>
              </div>

              <div className="git-commit-row">
                <input
                  className="inline-input"
                  placeholder="Commit 信息..."
                  value={commitMessage}
                  onChange={(e) => setCommitMessage(e.target.value)}
                  onKeyDown={(e) => e.key === 'Enter' && handleCommitPush()}
                />
                <button className="btn btn-primary btn-sm" onClick={handleCommitPush} disabled={pushing}>
                  {pushing ? '推送中...' : '📤 Commit & Push'}
                </button>
              </div>
              {pushResult && (
                <pre className="git-result">{pushResult}</pre>
              )}
            </div>
          ) : (
            <p className="settings-hint">未检测到 Git 仓库。请在项目根目录初始化 Git。</p>
          )}
        </div>

        {/* ── Save ── */}
        <div className="settings-save-row">
          <button className="btn btn-primary" onClick={handleSave} disabled={saving}>
            {saving ? '保存中...' : '💾 保存配置'}
          </button>
          {saveMsg && <span className="save-msg">{saveMsg}</span>}
        </div>
      </div>
    </section>
  );
}
