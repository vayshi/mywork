import { useState, useEffect, useMemo } from 'react';
import {
  getSetting, setSetting,
  gitStatus, gitCommitPush,
  getProviderConfig, setProviderConfig, testProviderConnection, listAiProviders,
  openExternalUrl,
} from '@/services/tauri';
import type { GitStatus as GitStatusType, ProviderConfig, ProviderPreset } from '@/services/tauri';
import { open } from '@tauri-apps/plugin-dialog';
import './settings.css';

/**
 * 设置模块：数据主权路由 / AI Provider 配置 / 主题 / Git 备份。
 */
export default function SettingsModule() {
  const [workspaceRoot, setWorkspaceRoot] = useState('');
  const [skillsRoot, setSkillsRoot] = useState('');
  const [reviewRoot, setReviewRoot] = useState('');
  const [theme, setTheme] = useState<'light' | 'dark'>(() => {
    return (document.documentElement.getAttribute('data-theme') as 'light' | 'dark') || 'light';
  });
  const [gitInfo, setGitInfo] = useState<GitStatusType | null>(null);
  const [commitMessage, setCommitMessage] = useState('');
  const [pushing, setPushing] = useState(false);
  const [pushResult, setPushResult] = useState('');
  const [saving, setSaving] = useState(false);
  const [saveMsg, setSaveMsg] = useState('');

  // AI Provider 配置状态
  const [providerList, setProviderList] = useState<ProviderPreset[]>([]);
  const [providerCfg, setProviderCfg] = useState<ProviderConfig>({
    provider: '', api_key: '', model: '', base_url: '',
  });
  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState('');
  const [providerSaving, setProviderSaving] = useState(false);
  const [providerMsg, setProviderMsg] = useState('');

  /** 当前选中的供应商预设（用于获取模型列表和申请 Key 链接）。 */
  const currentPreset = useMemo(
    () => providerList.find((p) => p.id === providerCfg.provider) || null,
    [providerList, providerCfg.provider],
  );

  useEffect(() => {
    loadSettings();
  }, []);

  /**
   * 加载设置项与 provider 配置。
   */
  async function loadSettings() {
    try {
      setWorkspaceRoot(await getSetting('workspace_root').catch(() => ''));
      setSkillsRoot(await getSetting('skills_root').catch(() => ''));
      setReviewRoot(await getSetting('review_root').catch(() => ''));
    } catch { /* ignore */ }
    try {
      setProviderList(await listAiProviders());
    } catch { /* ignore */ }
    try {
      const cfg = await getProviderConfig();
      setProviderCfg(cfg);
    } catch { /* ignore */ }
    checkGit();
  }

  /**
   * 选择供应商时自动带出 base_url，清空 model（让用户从推荐列表选）。
   */
  function handleProviderChange(providerId: string) {
    const preset = providerList.find((p) => p.id === providerId);
    setProviderCfg({
      ...providerCfg,
      provider: providerId,
      base_url: preset?.base_url || '',
      model: '',
    });
  }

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

  /**
   * 保存 AI provider 配置到 settings 表。
   */
  async function handleProviderSave() {
    setProviderSaving(true);
    setProviderMsg('');
    try {
      await setProviderConfig(providerCfg);
      setProviderMsg('✅ Provider 配置已保存');
    } catch (e) {
      setProviderMsg(`❌ 保存失败: ${e}`);
    }
    setProviderSaving(false);
    setTimeout(() => setProviderMsg(''), 3000);
  }

  /**
   * 测试当前 provider 配置的连通性。
   */
  async function handleTestConnection() {
    setTesting(true);
    setTestResult('');
    try {
      const result = await testProviderConnection(providerCfg);
      setTestResult(`✅ 连接成功: ${result}`);
    } catch (e) {
      setTestResult(`❌ 连接失败: ${e}`);
    }
    setTesting(false);
  }

  return (
    <section className="module-view active">
      <div className="settings-container">
        <h2 className="settings-page-title">系统与 AI 设置</h2>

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

        {/* ── AI Provider ── */}
        <div className="settings-group">
          <div className="settings-group-title">🤖 AI Provider 配置</div>
          <p className="settings-hint">
            选择供应商后自动带出访问地址和推荐模型。也可手动填写自定义 base_url 和模型名。
            {currentPreset && currentPreset.api_key_url && (
              <a
                className="api-key-link"
                onClick={() => openExternalUrl(currentPreset.api_key_url)}
              >
                → 前往 {currentPreset.name} 申请 API Key
              </a>
            )}
          </p>

          <div className="form-row">
            <label>Provider 类型</label>
            <select
              className="provider-select"
              value={providerCfg.provider}
              onChange={(e) => handleProviderChange(e.target.value)}
            >
              <option value="">— 请选择 —</option>
              {providerList.map((p) => (
                <option key={p.id} value={p.id}>{p.name}</option>
              ))}
            </select>
          </div>

          <div className="form-row">
            <label>API Key</label>
            <input
              type="password"
              value={providerCfg.api_key}
              onChange={(e) => setProviderCfg({ ...providerCfg, api_key: e.target.value })}
              placeholder="sk-..."
            />
          </div>

          <div className="form-row">
            <label>模型{currentPreset && currentPreset.models.length > 0 ? '（推荐列表）' : '名'}</label>
            {currentPreset && currentPreset.models.length > 0 ? (
              <select
                className="provider-select"
                value={providerCfg.model}
                onChange={(e) => setProviderCfg({ ...providerCfg, model: e.target.value })}
              >
                <option value="">— 默认（由供应商决定）—</option>
                {currentPreset.models.map((m) => (
                  <option key={m} value={m}>{m}</option>
                ))}
                {/* 允许当前值不在预设列表中（手动输入的情况） */}
                {providerCfg.model && !currentPreset.models.includes(providerCfg.model) && (
                  <option value={providerCfg.model}>{providerCfg.model}（自定义）</option>
                )}
              </select>
            ) : (
              <input
                type="text"
                value={providerCfg.model}
                onChange={(e) => setProviderCfg({ ...providerCfg, model: e.target.value })}
                placeholder="留空用默认值，或输入自定义模型名"
              />
            )}
          </div>

          <div className="form-row">
            <label>Base URL{currentPreset ? '（已自动填充，可修改）' : '（留空用官方端点）'}</label>
            <input
              type="text"
              value={providerCfg.base_url}
              onChange={(e) => setProviderCfg({ ...providerCfg, base_url: e.target.value })}
              placeholder="https://api.anthropic.com"
            />
          </div>

          <div className="cli-row">
            <button className="btn btn-primary btn-sm" onClick={handleProviderSave} disabled={providerSaving}>
              {providerSaving ? '保存中...' : '💾 保存 Provider'}
            </button>
            <button className="btn btn-secondary btn-sm" onClick={handleTestConnection} disabled={testing}>
              {testing ? '测试中...' : '🔌 测试连接'}
            </button>
            {providerMsg && <span className="save-msg">{providerMsg}</span>}
          </div>
          {testResult && (
            <pre className="git-result">{testResult}</pre>
          )}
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
