import { useState, useEffect } from 'react';
import { useAppStore } from '@/stores/appStore';
import { conciergePlan, createProjectFromPlan, detectCliTool } from '@/services/tauri';
import type { ConciergePlan, PlanSelection } from '@/types';
import PlanCard from './PlanCard';
import KnowledgeView from './KnowledgeView';
import './concierge.css';

type View = 'plan' | 'kb';
type CliStatus = 'checking' | 'ok' | 'missing';

// 已知本地 AI CLI 候选（与 adapter 一致）
const PROVIDERS = ['claude', 'codex', 'opencode', 'gemini'];

export default function ConciergeModule() {
  const [view, setView] = useState<View>('plan');
  const [input, setInput] = useState('');
  const [plan, setPlan] = useState<ConciergePlan | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');
  const [adopting, setAdopting] = useState(false);
  const [cli, setCli] = useState<CliStatus>('checking');
  const setActiveModule = useAppStore((s) => s.setActiveModule);

  // 进入模块时检测 CLI 可用状态（顶部状态条）
  useEffect(() => {
    let alive = true;
    Promise.all(
      PROVIDERS.map((p) =>
        detectCliTool(p)
          .then(() => true)
          .catch(() => false),
      ),
    )
      .then((res) => {
        if (alive) setCli(res.some(Boolean) ? 'ok' : 'missing');
      })
      .catch(() => {
        if (alive) setCli('missing');
      });
    return () => {
      alive = false;
    };
  }, []);

  const send = async () => {
    if (!input.trim()) return;
    setLoading(true);
    setError('');
    setPlan(null);
    try {
      const p = await conciergePlan(input.trim());
      setPlan(p);
    } catch (e) {
      setError(typeof e === 'string' ? e : '生成计划失败，请重试');
    }
    setLoading(false);
  };

  const adopt = async (selection?: PlanSelection) => {
    if (!plan) return;
    setAdopting(true);
    try {
      await createProjectFromPlan(plan, selection);
      setActiveModule('projects');
    } catch (e) {
      setError(typeof e === 'string' ? e : '创建项目失败');
    }
    setAdopting(false);
  };

  return (
    <section className="module-view active concierge">
      <div className="content-header concierge-header">
        <div className="concierge-tabs">
          <button
            className={`module-tab${view === 'plan' ? ' active' : ''}`}
            onClick={() => setView('plan')}
          >
            对话规划
          </button>
          <button
            className={`module-tab${view === 'kb' ? ' active' : ''}`}
            onClick={() => setView('kb')}
          >
            知识库检索
          </button>
        </div>
        <div className={`cli-status cli-${cli}`}>
          {cli === 'checking'
            ? '检测本地 AI CLI…'
            : cli === 'ok'
              ? '● 本地 AI CLI 可用'
              : '○ 未检测到本地 AI CLI'}
        </div>
      </div>

      {view === 'plan' && (
        <div className="concierge-plan">
          <div className="chat-input-wrapper concierge-input">
            <input
              placeholder="描述你的目标，回车生成计划，如「筹备一次线下技术分享」"
              value={input}
              onChange={(e) => setInput(e.target.value)}
              onKeyDown={(e) => e.key === 'Enter' && send()}
            />
            <button className="btn-primary" onClick={send} disabled={loading}>
              {loading ? '生成中…' : '发送'}
            </button>
          </div>

          {cli === 'missing' && !plan && (
            <div className="concierge-degrade">
              ⚠ 未检测到本地 AI CLI（claude / codex / opencode / gemini）。请安装其中之一后重试；
              CLI 可用时即可在此用自然语言生成结构化计划并一键落库为项目。
            </div>
          )}
          {error && <div className="concierge-error">{error}</div>}
          {plan && <PlanCard plan={plan} onAdopt={adopt} adopting={adopting} />}
        </div>
      )}

      {view === 'kb' && <KnowledgeView />}
    </section>
  );
}
