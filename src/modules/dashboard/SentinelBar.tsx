import { useEffect, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import {
  getRiskFindings,
  getSentinelReport,
  dismissFinding,
  rescanSentinel,
  getSentinelEnabled,
  setSentinelEnabled,
  applySentinelSuggestion,
} from '@/services/tauri';
import type { RiskFinding, RiskType, SentinelReport, RiskSuggestion } from '@/types';
import { useNotify } from '@/hooks/useNotify';

const RISK_LABELS: Record<RiskType, string> = {
  overdue: '逾期',
  near_due: '临期',
  conflict: '受阻',
  stagnant: '停滞',
  overload: '过载',
  priority: '未排期',
  dependency_cycle: '依赖环',
  blocking_chain: '阻塞链',
};

const PRIORITY_LABELS: Record<string, string> = {
  P0: '最急',
  P1: '较急',
  P2: '可缓',
};

/**
 * 哨兵条（P0-2）：挂载于 Dashboard 顶部，展示跨模块风险扫描结果 + AI 综合研判。
 * 数据来源：启动拉取 get_risk_findings + get_sentinel_report，并订阅后端
 *   'sentinel-findings'（Rust 3s 防抖后推送）与 'sentinel-report'（AI 研判，异步稍晚推送）。
 * 哨兵总开关由用户手动控制（默认关闭，避免盲目扫描）；关闭时零后台活动。
 */
export default function SentinelBar() {
  const [findings, setFindings] = useState<RiskFinding[]>([]);
  const [report, setReport] = useState<SentinelReport | null>(null);
  const [loading, setLoading] = useState(true);
  const [enabled, setEnabled] = useState(false);
  const [toggling, setToggling] = useState(false);
  const { notify } = useNotify();

  // 启动读取开关状态
  useEffect(() => {
    getSentinelEnabled()
      .then(setEnabled)
      .catch(() => setEnabled(false));
  }, []);

  // 开关开启时订阅扫描结果 + AI 研判；关闭时不订阅（后端也不会扫描）
  useEffect(() => {
    if (!enabled) {
      setFindings([]);
      setReport(null);
      setLoading(false);
      return;
    }

    let cancelled = false;
    let unlisten: (() => void) | undefined;
    let unlistenReport: (() => void) | undefined;

    setLoading(true);
    getRiskFindings()
      .then((f) => { if (!cancelled) setFindings(f); })
      .catch((e) => { if (!cancelled) notify(`哨兵加载失败: ${e}`); })
      .finally(() => { if (!cancelled) setLoading(false); });
    getSentinelReport()
      .then((r) => { if (!cancelled) setReport(r); })
      .catch((e) => { if (!cancelled) console.warn('[SentinelBar] report load failed:', e); });

    listen<RiskFinding[]>('sentinel-findings', (event) => {
      if (!cancelled) setFindings(event.payload);
    })
      .then((fn) => { if (cancelled) fn(); else unlisten = fn; })
      .catch((e) => { if (!cancelled) console.warn('[SentinelBar] findings listen failed:', e); });

    // 订阅 AI 综合研判事件：后端异步生成后推送
    listen<SentinelReport>('sentinel-report', (event) => {
      if (!cancelled) setReport(event.payload);
    })
      .then((fn) => { if (cancelled) fn(); else unlistenReport = fn; })
      .catch((e) => { if (!cancelled) console.warn('[SentinelBar] report listen failed:', e); });

    return () => {
      cancelled = true;
      if (unlisten) unlisten();
      if (unlistenReport) unlistenReport();
    };
  }, [enabled, notify]);

  const handleToggle = async () => {
    const next = !enabled;
    setToggling(true);
    try {
      await setSentinelEnabled(next);
      setEnabled(next);
      if (!next) { setFindings([]); setReport(null); }
    } catch (e) {
      notify(`哨兵开关失败: ${e}`);
    } finally {
      setToggling(false);
    }
  };

  const handleDismiss = async (id: string) => {
    try {
      await dismissFinding(id);
      setFindings((prev) => prev.filter((f) => f.id !== id));
    } catch (e) {
      notify(`忽略失败: ${e}`);
    }
  };

  const handleRescan = async () => {
    try {
      await rescanSentinel();
    } catch (e) {
      notify(`刷新失败: ${e}`);
    }
  };

  const handleAdopt = async (s: RiskSuggestion) => {
    try {
      await applySentinelSuggestion(s.target_task_id, s.action_type, s.payload);
      notify(`已采纳建议：${s.label}`);
    } catch (e) {
      notify(`采纳失败: ${e}`);
    }
  };

  // finding_id → brief 映射，O(n) 构建一次
  const briefMap = new Map<string, import('@/types').RiskBrief>();
  (report?.briefs ?? []).forEach((b) => briefMap.set(b.finding_id, b));

  const high = findings.filter((f) => f.severity === 'high').length;
  const medium = findings.filter((f) => f.severity === 'medium').length;

  return (
    <div className={`sentinel-bar${enabled ? '' : ' is-off'}`}>
      <div className="sentinel-summary">
        <span className="sentinel-icon">🛡️</span>
        <span className="sentinel-title">哨兵</span>

        {enabled ? (
          <>
            {loading ? (
              <span className="sentinel-status muted">加载中…</span>
            ) : findings.length === 0 ? (
              <span className="sentinel-status ok">全部清晰 ✓</span>
            ) : (
              <span className="sentinel-status warn">
                发现 {findings.length} 项风险
                {high > 0 && <span className="sentinel-count high"> 高 {high}</span>}
                {medium > 0 && <span className="sentinel-count medium"> 中 {medium}</span>}
              </span>
            )}
            <button className="sentinel-rescan" onClick={handleRescan} title="立即重新扫描">
              ↻ 扫描
            </button>
          </>
        ) : (
          <span className="sentinel-status muted">已关闭</span>
        )}

        <button
          className={`sentinel-toggle${enabled ? ' on' : ' off'}`}
          onClick={handleToggle}
          disabled={toggling}
          title={enabled ? '关闭哨兵（停止后台扫描）' : '开启哨兵（开始主动盯盘）'}
        >
          <span className="sentinel-toggle-knob" />
          <span className="sentinel-toggle-label">{enabled ? '开' : '关'}</span>
        </button>
      </div>

      {/* AI 综合研判摘要 */}
      {enabled && report && report.summary && (
        <div className="sentinel-ai-summary">
          <span className="sentinel-ai-icon">🧠</span>
          <span className="sentinel-ai-summary-text">{report.summary}</span>
        </div>
      )}

      {enabled && findings.length > 0 && (
        <ul className="sentinel-list">
          {findings.slice(0, 8).map((f) => {
            const brief = briefMap.get(f.id);
            return (
              <li key={f.id} className={`sentinel-item sev-${f.severity}`}>
                <span className={`sentinel-badge risk-${f.risk_type}`}>{RISK_LABELS[f.risk_type]}</span>
                <div className="sentinel-item-body">
                  <div className="sentinel-item-title">{f.title}</div>
                  <div className="sentinel-item-detail">{f.detail}</div>

                  {/* AI 研判：根因 + 优先级 + 可采纳建议 */}
                  {brief && (
                    <div className="sentinel-brief">
                      {brief.priority && (
                        <span className={`sentinel-prio prio-${brief.priority}`}>
                          {PRIORITY_LABELS[brief.priority] ?? brief.priority}
                        </span>
                      )}
                      {brief.root_cause && (
                        <div className="sentinel-brief-root">根因：{brief.root_cause}</div>
                      )}
                      {brief.suggestions.length > 0 && (
                        <div className="sentinel-suggestions">
                          {brief.suggestions.map((s, i) => (
                            <button
                              key={i}
                              className="sentinel-adopt"
                              onClick={() => handleAdopt(s)}
                              title={`采纳：${s.label}`}
                            >
                              ✓ {s.label}
                            </button>
                          ))}
                        </div>
                      )}
                    </div>
                  )}
                </div>
                <button className="sentinel-dismiss" onClick={() => handleDismiss(f.id)} title="忽略此提醒">
                  ✕
                </button>
              </li>
            );
          })}
          {findings.length > 8 && <li className="sentinel-more">…还有 {findings.length - 8} 项</li>}
        </ul>
      )}
    </div>
  );
}
