import { useState, useEffect, useMemo } from 'react';
import {
  getSetting, setSetting,
  gitStatus, gitCommitPush,
  getProviderConfig, setProviderConfig, testProviderConnection, listAiProviders,
  openExternalUrl,
  mcpListServers, mcpStartServer, mcpStopServer, mcpGetTools, mcpSetConfig, mcpGetConfig, mcpRemoveServer,
  getFeishuConfig, setFeishuConfig, testFeishuConnection,
  triggerDream, getDreamStatus, getDreamConfig, setDreamConfig,
  getCostSummary, getToolCallStats, getModelPricingConfig, setModelPricingConfig,
} from '@/services/tauri';
import type { GitStatus as GitStatusType, ProviderConfig, ProviderPreset } from '@/services/tauri';
import type {
  McpServerConfig,
  McpServerStatus,
  McpToolSpec,
  FeishuConfig,
  DreamConfig,
  DreamStatus,
  CostSummary,
  ToolCallStat,
  ModelPricing,
  CostPeriod,
} from '@/types';
import { open } from '@tauri-apps/plugin-dialog';
import { useConfirm } from '@/hooks/useConfirm';
import { useTimedMessage } from '@/hooks/useTimedMessage';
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
  const [saveMsg, setSaveMsg] = useTimedMessage();

  // AI Provider 配置状态
  const [providerList, setProviderList] = useState<ProviderPreset[]>([]);
  const [providerCfg, setProviderCfg] = useState<ProviderConfig>({
    provider: '', api_key: '', model: '', base_url: '',
  });
  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState('');
  const [providerSaving, setProviderSaving] = useState(false);
  const [providerMsg, setProviderMsg] = useTimedMessage();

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

        {/* ── MCP Server ── */}
        <McpServerPanel />

        {/* ── 飞书集成 ── */}
        <FeishuPanel />

        {/* ── Dream 记忆 ── */}
        <DreamPanel />

        {/* ── U5：成本与调用 ── */}
        <CostPanel />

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

// ═══════════════════════════════════════════════════════════
// 子组件：MCP Server 管理面板（U1）
// ═══════════════════════════════════════════════════════════

/**
 * 构造一个空白的 MCP Server 配置（用于"添加"按钮）。
 */
function createEmptyMcpConfig(): McpServerConfig {
  return {
    name: '',
    command: '',
    args: [],
    env: {},
    transport_type: 'stdio',
    url: '',
  };
}

/**
 * MCP Server 管理面板：列出已配置 server，支持添加/删除/启停/查看工具。
 */
function McpServerPanel() {
  const [configs, setConfigs] = useState<McpServerConfig[]>([]);
  const [statuses, setStatuses] = useState<McpServerStatus[]>([]);
  const [tools, setTools] = useState<McpToolSpec[]>([]);
  const [loading, setLoading] = useState(true);
  const [acting, setActing] = useState<string | null>(null);
  const [showTools, setShowTools] = useState(false);
  const [msg, setMsg] = useTimedMessage();
  const [editing, setEditing] = useState<McpServerConfig | null>(null);
  const [argsText, setArgsText] = useState('');
  const [envText, setEnvText] = useState('');
  // MCP 配置可启动本地进程（stdio 传输），属于信任边界操作：保存/移除前二次确认
  const { confirm, dialog } = useConfirm();

  useEffect(() => {
    loadAll();
  }, []);

  /**
   * 加载配置列表 + 运行状态。
   */
  async function loadAll() {
    setLoading(true);
    try {
      const [cfgs, sts] = await Promise.all([
        mcpGetConfig().catch(() => [] as McpServerConfig[]),
        mcpListServers().catch(() => [] as McpServerStatus[]),
      ]);
      setConfigs(cfgs);
      setStatuses(sts);
    } finally {
      setLoading(false);
    }
  }

  /**
   * 根据 server 名字查询运行状态。
   */
  function isRunning(name: string): boolean {
    return statuses.find((s) => s.config.name === name)?.running ?? false;
  }

  /**
   * 启动/停止某个 server。
   */
  async function handleToggle(name: string) {
    setActing(name);
    setMsg('');
    try {
      if (isRunning(name)) {
        await mcpStopServer(name);
        setMsg(`⏹ 已停止 ${name}`);
      } else {
        await mcpStartServer(name);
        setMsg(`▶ 已启动 ${name}`);
      }
      await loadAll();
    } catch (e) {
      setMsg(`❌ 操作失败: ${e}`);
    }
    setActing(null);
  }

  /**
   * 移除某个 server。
   */
  async function handleRemove(name: string) {
    const ok = await confirm({
      title: '移除 MCP Server',
      message: `确认移除 MCP Server "${name}"？该操作会停止运行中的进程并删除配置。`,
      confirmLabel: '移除',
      danger: true,
    });
    if (!ok) return;
    setActing(name);
    setMsg('');
    try {
      await mcpRemoveServer(name);
      setMsg(`🗑 已移除 ${name}`);
      await loadAll();
    } catch (e) {
      setMsg(`❌ 移除失败: ${e}`);
    }
    setActing(null);
  }

  /**
   * 打开新增/编辑弹层。
   */
  function openEditor(cfg?: McpServerConfig) {
    const base = cfg ?? createEmptyMcpConfig();
    setEditing({ ...base });
    setArgsText(base.args.join('\n'));
    setEnvText(
      Object.entries(base.env)
        .map(([k, v]) => `${k}=${v}`)
        .join('\n'),
    );
  }

  /**
   * 保存编辑中的 server（新增或更新到 configs 并 set_config）。
   *
   * 安全契约：stdio 传输类型的 MCP 配置会启动本地进程（潜在 RCE 面），
   * 保存前必须经用户二次确认，提示信任边界风险。http/sse 类型仅网络请求，无需额外确认。
   */
  async function handleSaveEditing() {
    if (!editing) return;
    if (!editing.name.trim() || !editing.command.trim()) {
      setMsg('❌ 名称和 command 必填');
      return;
    }
    // 解析 args（每行一个）和 env（KEY=VALUE 每行一个）
    const newArgs = argsText.split('\n').map((s) => s.trim()).filter(Boolean);
    const newEnv: Record<string, string> = {};
    for (const line of envText.split('\n')) {
      const trimmed = line.trim();
      if (!trimmed) continue;
      const eqIdx = trimmed.indexOf('=');
      if (eqIdx <= 0) continue;
      const k = trimmed.slice(0, eqIdx).trim();
      const v = trimmed.slice(eqIdx + 1).trim();
      if (k) newEnv[k] = v;
    }
    const next: McpServerConfig = {
      ...editing,
      args: newArgs,
      env: newEnv,
    };
    // stdio 类型：保存即意味着未来会以该 command 启动本地子进程，需二次确认
    if (next.transport_type === 'stdio') {
      const isUpdate = configs.some((c) => c.name === next.name);
      const ok = await confirm({
        title: isUpdate ? '更新 MCP Server 配置' : '添加 MCP Server 配置',
        message: (
          <>
            <div>即将保存 MCP Server <b>{next.name}</b>，配置如下：</div>
            <div style={{ marginTop: 6, fontFamily: 'monospace', wordBreak: 'break-all' }}>
              command: {next.command}
              {newArgs.length > 0 && <div>args: {newArgs.join(' ')}</div>}
            </div>
            <div style={{ marginTop: 8, color: 'var(--color-warning, #d97706)' }}>
              ⚠️ stdio 传输类型的 MCP Server 会在启动时以该 command 运行本地子进程。
              请仅配置来自可信来源的服务器，恶意配置可能导致本地代码执行。
            </div>
          </>
        ),
        confirmLabel: '确认保存',
        danger: true,
      });
      if (!ok) return;
    }
    // 替换或追加
    const replaced = configs.findIndex((c) => c.name === next.name);
    const nextList = replaced >= 0
      ? configs.map((c, i) => (i === replaced ? next : c))
      : [...configs, next];
    setActing('__saving__');
    setMsg('');
    try {
      await mcpSetConfig(nextList);
      setConfigs(nextList);
      setEditing(null);
      setMsg(`✅ 已保存 ${next.name}`);
      await loadAll();
    } catch (e) {
      setMsg(`❌ 保存失败: ${e}`);
    }
    setActing(null);
  }

  /**
   * 加载并展示所有已连接 server 的工具列表。
   */
  async function handleLoadTools() {
    setShowTools(true);
    try {
      const list = await mcpGetTools();
      setTools(list);
    } catch (e) {
      setMsg(`❌ 工具加载失败: ${e}`);
    }
  }

  return (
    <div className="settings-group">
      <div className="settings-group-title">🔌 MCP Server 管理</div>
      <p className="settings-hint">
        管理 MCP Server 配置。stdio 类型会在启动时以配置的 command 运行本地子进程，
        请仅添加来自可信来源的服务器；保存配置后需手动启动；工具列表聚合自所有已连接 server。
      </p>

      {loading ? (
        <p className="settings-hint">加载中...</p>
      ) : configs.length === 0 ? (
        <p className="settings-hint">暂未配置 MCP Server。</p>
      ) : (
        <div className="mcp-server-list">
          {configs.map((c) => {
            const running = isRunning(c.name);
            const busy = acting === c.name;
            return (
              <div key={c.name} className="mcp-server-item">
                <div className="mcp-server-head">
                  <span className={`status-badge ${running ? 'success' : 'warning'}`}>
                    {running ? '运行中' : '已停止'}
                  </span>
                  <span className="mcp-server-name">{c.name}</span>
                  <span className="mcp-server-meta">
                    [{c.transport_type}] {c.command || c.url}
                  </span>
                </div>
                <div className="cli-row">
                  <button
                    className="btn btn-secondary btn-sm"
                    onClick={() => handleToggle(c.name)}
                    disabled={busy}
                  >
                    {busy ? '处理中...' : running ? '⏹ 停止' : '▶ 启动'}
                  </button>
                  <button
                    className="btn btn-secondary btn-sm"
                    onClick={() => openEditor(c)}
                    disabled={busy}
                  >
                    ✏ 编辑
                  </button>
                  <button
                    className="btn btn-secondary btn-sm"
                    onClick={() => handleRemove(c.name)}
                    disabled={busy}
                  >
                    🗑 删除
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      )}

      <div className="cli-row" style={{ marginTop: 12, marginBottom: 12 }}>
        <button className="btn btn-primary btn-sm" onClick={() => openEditor()}>
          ➕ 添加 Server
        </button>
        <button
          className="btn btn-secondary btn-sm"
          onClick={handleLoadTools}
          disabled={showTools}
        >
          🔧 查看工具列表
        </button>
        {msg && <span className="save-msg">{msg}</span>}
      </div>

      {showTools && (
        <div className="mcp-tools-panel">
          <div className="mcp-tools-head">
            <span className="git-label">已聚合工具（{tools.length}）</span>
            <button className="btn btn-secondary btn-sm" onClick={() => setShowTools(false)}>关闭</button>
          </div>
          {tools.length === 0 ? (
            <p className="settings-hint">暂无工具。请先启动 server。</p>
          ) : (
            <ul className="mcp-tools-list">
              {tools.map((t) => (
                <li key={t.name}>
                  <code className="mcp-tool-name">{t.name}</code>
                  <span className="mcp-tool-desc"> — {t.description || '(无描述)'}</span>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}

      {editing && (
        <div className="mcp-editor-overlay" onClick={() => setEditing(null)}>
          <div className="mcp-editor-modal" onClick={(e) => e.stopPropagation()}>
            <h3 className="mcp-editor-title">
              {configs.some((c) => c.name === editing.name) ? '编辑' : '新增'} MCP Server
            </h3>
            <div className="form-row">
              <label>名称（唯一标识）</label>
              <input
                type="text"
                value={editing.name}
                onChange={(e) => setEditing({ ...editing, name: e.target.value })}
                placeholder="filesystem"
              />
            </div>
            <div className="form-row">
              <label>传输类型</label>
              <select
                value={editing.transport_type}
                onChange={(e) =>
                  setEditing({ ...editing, transport_type: e.target.value as 'stdio' | 'sse' })
                }
              >
                <option value="stdio">stdio</option>
                <option value="sse">sse</option>
              </select>
            </div>
            {editing.transport_type === 'stdio' ? (
              <>
                <div className="form-row">
                  <label>Command（可执行文件名）</label>
                  <input
                    type="text"
                    value={editing.command}
                    onChange={(e) => setEditing({ ...editing, command: e.target.value })}
                    placeholder="npx"
                  />
                </div>
                <div className="form-row">
                  <label>Args（每行一个）</label>
                  <textarea
                    rows={3}
                    value={argsText}
                    onChange={(e) => setArgsText(e.target.value)}
                    placeholder={'-y\n@modelcontextprotocol/server-filesystem\n/path'}
                  />
                </div>
                <div className="form-row">
                  <label>Env（KEY=VALUE 每行一个）</label>
                  <textarea
                    rows={3}
                    value={envText}
                    onChange={(e) => setEnvText(e.target.value)}
                    placeholder={'API_KEY=sk-xxx\nNODE_ENV=production'}
                  />
                </div>
              </>
            ) : (
              <div className="form-row">
                <label>URL（SSE 端点）</label>
                <input
                  type="text"
                  value={editing.url}
                  onChange={(e) => setEditing({ ...editing, url: e.target.value })}
                  placeholder="http://localhost:8080/mcp"
                />
              </div>
            )}
            <div className="cli-row" style={{ marginTop: 8 }}>
              <button
                className="btn btn-primary btn-sm"
                onClick={handleSaveEditing}
                disabled={acting === '__saving__' || !editing.name.trim() || !editing.command.trim()}
              >
                {acting === '__saving__' ? '保存中...' : '💾 保存'}
              </button>
              <button className="btn btn-secondary btn-sm" onClick={() => setEditing(null)}>
                取消
              </button>
            </div>
          </div>
        </div>
      )}
      {dialog}
    </div>
  );
}

// ═══════════════════════════════════════════════════════════
// 子组件：飞书集成面板（U3/U4）
// ═══════════════════════════════════════════════════════════

/**
 * 构造空白飞书配置（所有字段为 null）。
 */
function createEmptyFeishuConfig(): FeishuConfig {
  return {
    app_id: null,
    app_secret: null,
    encrypt_key: null,
    verification_token: null,
  };
}

/**
 * 飞书集成面板：app_id/app_secret/encrypt_key/verification_token 配置 + 连接测试。
 */
function FeishuPanel() {
  const [config, setConfig] = useState<FeishuConfig>(createEmptyFeishuConfig());
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [testing, setTesting] = useState(false);
  const [showSecret, setShowSecret] = useState(false);
  const [msg, setMsg] = useTimedMessage();
  const [testResult, setTestResult] = useState('');

  useEffect(() => {
    loadConfig();
  }, []);

  /**
   * 加载飞书配置。
   */
  async function loadConfig() {
    setLoading(true);
    try {
      const cfg = await getFeishuConfig().catch(() => createEmptyFeishuConfig());
      setConfig(cfg);
    } finally {
      setLoading(false);
    }
  }

  /**
   * 保存飞书配置。
   */
  async function handleSave() {
    setSaving(true);
    setMsg('');
    try {
      await setFeishuConfig(config);
      setMsg('✅ 飞书配置已保存');
    } catch (e) {
      setMsg(`❌ 保存失败: ${e}`);
    }
    setSaving(false);
  }

  /**
   * 测试飞书连接（验证 app_id/app_secret 有效性）。
   */
  async function handleTest() {
    setTesting(true);
    setTestResult('');
    try {
      const result = await testFeishuConnection(config);
      setTestResult(`✅ ${result}`);
    } catch (e) {
      setTestResult(`❌ 连接失败: ${e}`);
    }
    setTesting(false);
  }

  /** app_secret 为空时禁用测试连接按钮（Edge case）。 */
  const canTest = !!config.app_id && !!config.app_secret;

  if (loading) {
    return (
      <div className="settings-group">
        <div className="settings-group-title">🐦 飞书集成</div>
        <p className="settings-hint">加载中...</p>
      </div>
    );
  }

  return (
    <div className="settings-group">
      <div className="settings-group-title">🐦 飞书集成</div>
      <p className="settings-hint">
        配置飞书应用凭据以启用消息推送、日程同步等能力。app_secret 为敏感字段，默认隐藏。
      </p>

      <div className="form-row">
        <label>App ID</label>
        <input
          type="text"
          value={config.app_id ?? ''}
          onChange={(e) => setConfig({ ...config, app_id: e.target.value || null })}
          placeholder="cli_xxx"
        />
      </div>

      <div className="form-row">
        <label>App Secret</label>
        <div className="path-input-row">
          <input
            type={showSecret ? 'text' : 'password'}
            value={config.app_secret ?? ''}
            onChange={(e) => setConfig({ ...config, app_secret: e.target.value || null })}
            placeholder="••••••••"
          />
          <button
            className="btn btn-secondary btn-sm"
            onClick={() => setShowSecret(!showSecret)}
          >
            {showSecret ? '🙈 隐藏' : '👁 显示'}
          </button>
        </div>
      </div>

      <div className="form-row">
        <label>Encrypt Key（可选，事件订阅加密密钥）</label>
        <input
          type="text"
          value={config.encrypt_key ?? ''}
          onChange={(e) => setConfig({ ...config, encrypt_key: e.target.value || null })}
          placeholder="留空表示不启用"
        />
      </div>

      <div className="form-row">
        <label>Verification Token（可选，事件订阅验证 token）</label>
        <input
          type="text"
          value={config.verification_token ?? ''}
          onChange={(e) => setConfig({ ...config, verification_token: e.target.value || null })}
          placeholder="留空表示不启用"
        />
      </div>

      <div className="cli-row">
        <button className="btn btn-primary btn-sm" onClick={handleSave} disabled={saving}>
          {saving ? '保存中...' : '💾 保存配置'}
        </button>
        <button
          className="btn btn-secondary btn-sm"
          onClick={handleTest}
          disabled={testing || !canTest}
          title={!canTest ? 'App ID 与 App Secret 均需填写' : undefined}
        >
          {testing ? '测试中...' : '🔌 测试连接'}
        </button>
        {msg && <span className="save-msg">{msg}</span>}
      </div>
      {testResult && <pre className="git-result">{testResult}</pre>}
    </div>
  );
}

// ═══════════════════════════════════════════════════════════
// 子组件：Dream 记忆整合面板（U5）
// ═══════════════════════════════════════════════════════════

/**
 * Dream 记忆整合面板：开关 + 间隔小时 + 手动触发 + 上次运行状态。
 */
function DreamPanel() {
  const [config, setConfig] = useState<DreamConfig>({ enabled: false, interval_hours: 6 });
  const [status, setStatus] = useState<DreamStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [triggering, setTriggering] = useState(false);
  const [msg, setMsg] = useTimedMessage();

  useEffect(() => {
    loadAll();
  }, []);

  /**
   * 加载 Dream 配置与运行状态。
   */
  async function loadAll() {
    setLoading(true);
    try {
      const [cfg, st] = await Promise.all([
        getDreamConfig().catch(() => ({ enabled: false, interval_hours: 6 }) as DreamConfig),
        getDreamStatus().catch(() => null),
      ]);
      setConfig(cfg);
      setStatus(st);
    } finally {
      setLoading(false);
    }
  }

  /**
   * 保存 Dream 配置。
   */
  async function handleSave() {
    setSaving(true);
    setMsg('');
    try {
      const safeConfig: DreamConfig = {
        enabled: config.enabled,
        interval_hours: config.interval_hours > 0 ? config.interval_hours : 6,
      };
      await setDreamConfig(safeConfig);
      setConfig(safeConfig);
      setMsg('✅ Dream 配置已保存');
      await loadAll();
    } catch (e) {
      setMsg(`❌ 保存失败: ${e}`);
    }
    setSaving(false);
  }

  /**
   * 手动触发一次 Dream 整合周期。
   */
  async function handleTrigger() {
    setTriggering(true);
    setMsg('');
    try {
      const st = await triggerDream();
      setStatus(st);
      setMsg(`✅ 已触发整合（处理 ${st.last_run_message_count ?? 0} 条消息）`);
    } catch (e) {
      setMsg(`❌ 触发失败: ${e}`);
    }
    setTriggering(false);
  }

  if (loading) {
    return (
      <div className="settings-group">
        <div className="settings-group-title">💤 Dream 记忆整合</div>
        <p className="settings-hint">加载中...</p>
      </div>
    );
  }

  return (
    <div className="settings-group">
      <div className="settings-group-title">💤 Dream 记忆整合</div>
      <p className="settings-hint">
        后台定时整合对话记忆为学习/决策/战略文档。关闭时 watcher 仍运行但跳过实际整合。
      </p>

      <div className="form-row">
        <label>启用后台定时整合</label>
        <div className="cli-row">
          <button
            className={`btn btn-sm ${config.enabled ? 'btn-primary' : 'btn-secondary'}`}
            onClick={() => setConfig({ ...config, enabled: !config.enabled })}
          >
            {config.enabled ? '✅ 已开启' : '◻ 已关闭'}
          </button>
        </div>
      </div>

      <div className="form-row">
        <label>触发间隔（小时，1-168）</label>
        <input
          type="number"
          min={1}
          max={168}
          value={config.interval_hours}
          onChange={(e) =>
            setConfig({ ...config, interval_hours: Number(e.target.value) || 0 })
          }
          placeholder="6"
        />
      </div>

      {status && (
        <div className="git-panel" style={{ marginBottom: 12 }}>
          <div className="git-info-grid">
            <div className="git-info-item">
              <span className="git-label">上次运行</span>
              <span className="git-value">
                {status.last_run_at ?? '从未运行'}
              </span>
            </div>
            <div className="git-info-item">
              <span className="git-label">处理消息数</span>
              <span className="git-value num">
                {status.last_run_message_count ?? '-'}
              </span>
            </div>
            <div className="git-info-item">
              <span className="git-label">已整合至 seq</span>
              <span className="git-value num">{status.last_seq}</span>
            </div>
          </div>
        </div>
      )}

      <div className="cli-row">
        <button className="btn btn-primary btn-sm" onClick={handleSave} disabled={saving}>
          {saving ? '保存中...' : '💾 保存配置'}
        </button>
        <button
          className="btn btn-secondary btn-sm"
          onClick={handleTrigger}
          disabled={triggering}
        >
          {triggering ? '整合中...' : '⚡ 手动触发'}
        </button>
        {msg && <span className="save-msg">{msg}</span>}
      </div>
    </div>
  );
}

// ═══════════════════════════════════════════════════════════
// 子组件：成本与调用面板（U5）
// ═══════════════════════════════════════════════════════════

/** period 选项配置（value → label）。 */
const PERIOD_OPTIONS: { value: CostPeriod; label: string }[] = [
  { value: 'today', label: '今日' },
  { value: 'week', label: '本周' },
  { value: 'month', label: '本月' },
  { value: 'all', label: '全部' },
];

/**
 * 格式化 token 数为易读字符串（>1k 显示 k 后缀，>1M 显示 M 后缀）。
 */
function formatTokens(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(2)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}k`;
  return String(n);
}

/**
 * 格式化 USD 金额（<0.01 显示 6 位小数，否则 4 位）。
 */
function formatUsd(n: number): string {
  if (n < 0.01) return `$${n.toFixed(6)}`;
  return `$${n.toFixed(4)}`;
}

/**
 * 成本与调用面板：展示 LLM token 用量、估算 USD 成本、工具调用统计。
 *
 * 数据源：U4 写入的 `tool_calls_log` 表（通过 get_cost_summary / get_tool_call_stats 命令查询）。
 * 单价表：通过 get_model_pricing_config / set_model_pricing_config 命令读写，
 * 首次访问自动初始化默认值（gpt-4o / claude-3-5-sonnet 等主流模型）。
 */
function CostPanel() {
  const [period, setPeriod] = useState<CostPeriod>('today');
  const [summary, setSummary] = useState<CostSummary | null>(null);
  const [stats, setStats] = useState<ToolCallStat[]>([]);
  const [loading, setLoading] = useState(true);
  const [msg, setMsg] = useTimedMessage();

  // 单价表编辑 Modal 状态
  const [pricingModalOpen, setPricingModalOpen] = useState(false);
  const [pricingDraft, setPricingDraft] = useState<Record<string, ModelPricing>>({});
  const [pricingSaving, setPricingSaving] = useState(false);

  useEffect(() => {
    loadAll(period);
  }, [period]);

  /**
   * 加载成本汇总与工具调用统计。
   */
  async function loadAll(p: CostPeriod) {
    setLoading(true);
    try {
      const [s, st] = await Promise.all([
        getCostSummary(p).catch(() => null),
        getToolCallStats(p).catch(() => [] as ToolCallStat[]),
      ]);
      setSummary(s);
      setStats(st);
    } finally {
      setLoading(false);
    }
  }

  /**
   * 打开单价表编辑 Modal，加载当前单价表。
   */
  async function openPricingModal() {
    setPricingModalOpen(true);
    try {
      const p = await getModelPricingConfig();
      setPricingDraft(p);
    } catch (e) {
      setMsg(`❌ 加载单价表失败: ${e}`);
      setPricingModalOpen(false);
    }
  }

  /**
   * 保存单价表后刷新成本汇总（让 by_model 立即按新单价估算）。
   */
  async function handleSavePricing() {
    setPricingSaving(true);
    try {
      await setModelPricingConfig(pricingDraft);
      setMsg('✅ 单价表已保存');
      setPricingModalOpen(false);
      await loadAll(period);
    } catch (e) {
      setMsg(`❌ 保存失败: ${e}`);
    }
    setPricingSaving(false);
  }

  /**
   * 在单价表中新增一条空白模型记录。
   */
  function addPricingEntry() {
    const newKey = `new-model-${Date.now()}`;
    setPricingDraft({ ...pricingDraft, [newKey]: { in_per_m: 0, out_per_m: 0 } });
  }

  /**
   * 删除单价表中的指定模型。
   */
  function removePricingEntry(key: string) {
    const next = { ...pricingDraft };
    delete next[key];
    setPricingDraft(next);
  }

  /**
   * 修改单价表中指定模型的字段。
   */
  function updatePricingEntry(key: string, field: keyof ModelPricing, value: number) {
    const entry = pricingDraft[key] ?? { in_per_m: 0, out_per_m: 0 };
    setPricingDraft({ ...pricingDraft, [key]: { ...entry, [field]: value } });
  }

  return (
    <div className="settings-group">
      <div className="settings-group-title">💰 成本与调用</div>
      <p className="settings-hint">
        展示 LLM token 用量、估算 USD 成本与工具调用统计。数据来自 tool_calls_log 表。
      </p>

      {/* period 切换 */}
      <div className="form-row">
        <label>时间范围</label>
        <div className="cli-row">
          {PERIOD_OPTIONS.map((opt) => (
            <button
              key={opt.value}
              className={`btn btn-sm ${period === opt.value ? 'btn-primary' : 'btn-secondary'}`}
              onClick={() => setPeriod(opt.value)}
            >
              {opt.label}
            </button>
          ))}
          <button
            className="btn btn-secondary btn-sm"
            onClick={openPricingModal}
            style={{ marginLeft: 'auto' }}
          >
            ✏️ 编辑单价表
          </button>
        </div>
      </div>

      {loading ? (
        <p className="settings-hint">加载中...</p>
      ) : summary === null ? (
        <p className="settings-hint">暂无数据</p>
      ) : (
        <>
          {/* 顶部大数字 */}
          <div className="git-panel" style={{ marginBottom: 12 }}>
            <div className="git-info-grid">
              <div className="git-info-item">
                <span className="git-label">总输入 token</span>
                <span className="git-value num">{formatTokens(summary.tokens_in)}</span>
              </div>
              <div className="git-info-item">
                <span className="git-label">总输出 token</span>
                <span className="git-value num">{formatTokens(summary.tokens_out)}</span>
              </div>
              <div className="git-info-item">
                <span className="git-label">LLM 调用次数</span>
                <span className="git-value num">{summary.call_count}</span>
              </div>
              <div className="git-info-item">
                <span className="git-label">估算 USD</span>
                <span className="git-value num">{formatUsd(summary.estimated_cost_usd)}</span>
              </div>
            </div>
          </div>

          {/* by_model 表格 */}
          <div className="form-row">
            <label>按模型分组</label>
            {summary.by_model.length === 0 ? (
              <p className="settings-hint">暂无调用</p>
            ) : (
              <table className="cost-table">
                <thead>
                  <tr>
                    <th>模型</th>
                    <th className="num">tokens_in</th>
                    <th className="num">tokens_out</th>
                    <th className="num">调用次数</th>
                    <th className="num">估算 USD</th>
                  </tr>
                </thead>
                <tbody>
                  {summary.by_model.map((m) => (
                    <tr key={m.model}>
                      <td>{m.model || '(unknown)'}</td>
                      <td className="num">{formatTokens(m.tokens_in)}</td>
                      <td className="num">{formatTokens(m.tokens_out)}</td>
                      <td className="num">{m.call_count}</td>
                      <td className="num">{formatUsd(m.cost_usd)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>

          {/* tool_call_stats 表格 */}
          <div className="form-row">
            <label>工具调用统计</label>
            {stats.length === 0 ? (
              <p className="settings-hint">暂无工具调用</p>
            ) : (
              <table className="cost-table">
                <thead>
                  <tr>
                    <th>工具名</th>
                    <th>capability</th>
                    <th className="num">成功</th>
                    <th className="num">失败</th>
                    <th className="num">平均耗时 (ms)</th>
                  </tr>
                </thead>
                <tbody>
                  {stats.map((s) => (
                    <tr key={s.tool_name}>
                      <td>{s.tool_name}</td>
                      <td>{s.capability || '-'}</td>
                      <td className="num">{s.success_count}</td>
                      <td className="num">{s.failure_count}</td>
                      <td className="num">{s.avg_duration_ms.toFixed(1)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>
        </>
      )}

      {msg && <span className="save-msg">{msg}</span>}

      {/* 单价表编辑 Modal */}
      {pricingModalOpen && (
        <div className="modal-overlay" onClick={() => setPricingModalOpen(false)}>
          <div className="modal-content" onClick={(e) => e.stopPropagation()} style={{ maxWidth: 640 }}>
            <div className="modal-header">
              <h3>编辑模型单价表</h3>
              <button className="btn btn-sm btn-secondary" onClick={() => setPricingModalOpen(false)}>
                ✕
              </button>
            </div>
            <p className="settings-hint">
              单位：USD / 1M tokens。修改后保存，已记录的成本数据将按新单价重新估算。
            </p>
            <div className="pricing-editor">
              <table className="cost-table">
                <thead>
                  <tr>
                    <th>模型名</th>
                    <th className="num">输入单价</th>
                    <th className="num">输出单价</th>
                    <th></th>
                  </tr>
                </thead>
                <tbody>
                  {Object.entries(pricingDraft).map(([key, p]) => (
                    <tr key={key}>
                      <td>
                        <input
                          type="text"
                          value={key}
                          readOnly
                          className="pricing-model-name"
                        />
                      </td>
                      <td className="num">
                        <input
                          type="number"
                          step="0.01"
                          min="0"
                          value={p.in_per_m}
                          onChange={(e) =>
                            updatePricingEntry(key, 'in_per_m', Number(e.target.value) || 0)
                          }
                        />
                      </td>
                      <td className="num">
                        <input
                          type="number"
                          step="0.01"
                          min="0"
                          value={p.out_per_m}
                          onChange={(e) =>
                            updatePricingEntry(key, 'out_per_m', Number(e.target.value) || 0)
                          }
                        />
                      </td>
                      <td>
                        <button
                          className="btn btn-sm btn-secondary"
                          onClick={() => removePricingEntry(key)}
                        >
                          删除
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
              <button className="btn btn-sm btn-secondary" onClick={addPricingEntry}>
                + 新增模型
              </button>
            </div>
            <div className="cli-row" style={{ marginTop: 12 }}>
              <button
                className="btn btn-primary btn-sm"
                onClick={handleSavePricing}
                disabled={pricingSaving}
              >
                {pricingSaving ? '保存中...' : '💾 保存单价表'}
              </button>
              <button
                className="btn btn-secondary btn-sm"
                onClick={() => setPricingModalOpen(false)}
              >
                取消
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
