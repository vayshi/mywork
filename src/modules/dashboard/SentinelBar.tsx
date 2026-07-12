import { useEffect, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import {
  getRiskFindings,
  dismissFinding,
  rescanSentinel,
  getSentinelEnabled,
  setSentinelEnabled,
} from '@/services/tauri';
import type { RiskFinding, RiskType } from '@/types';
import { useNotify } from '@/hooks/useNotify';

const RISK_LABELS: Record<RiskType, string> = {
  overdue: '逾期',
  near_due: '临期',
  conflict: '受阻',
  stagnant: '停滞',
  overload: '过载',
  priority: '未排期',
};

/**
 * 哨兵条（P0-2）：挂载于 Dashboard 顶部，展示跨模块风险扫描结果。
 * 数据来源：启动拉取 get_risk_findings + 订阅后端 'sentinel-findings' 事件（Rust 端 3s 防抖后推送）。
 * 哨兵总开关由用户手动控制（默认关闭，避免盲目扫描）；关闭时零后台活动。
 */
export default function SentinelBar() {
  const [findings, setFindings] = useState<RiskFinding[]>([]);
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

  // 开关开启时订阅扫描结果；关闭时不订阅（后端也不会扫描）
  useEffect(() => {
    if (!enabled) {
      setFindings([]);
      setLoading(false);
      return;
    }

    let cancelled = false;
    let unlisten: (() => void) | undefined;

    setLoading(true);
    getRiskFindings()
      .then((f) => { if (!cancelled) setFindings(f); })
      .catch((e) => { if (!cancelled) notify(`哨兵加载失败: ${e}`); })
      .finally(() => { if (!cancelled) setLoading(false); });

    listen<RiskFinding[]>('sentinel-findings', (event) => {
      if (!cancelled) setFindings(event.payload);
    })
      .then((fn) => {
        // 组件在 listen resolve 前已卸载，立即取消订阅
        if (cancelled) fn();
        else unlisten = fn;
      })
      .catch(() => {});

    return () => {
      cancelled = true;
      if (unlisten) unlisten();
    };
  }, [enabled, notify]);

  const handleToggle = async () => {
    const next = !enabled;
    setToggling(true);
    try {
      await setSentinelEnabled(next);
      setEnabled(next);
      if (!next) setFindings([]); // 关闭后清空展示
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

      {enabled && findings.length > 0 && (
        <ul className="sentinel-list">
          {findings.slice(0, 6).map((f) => (
            <li key={f.id} className={`sentinel-item sev-${f.severity}`}>
              <span className={`sentinel-badge risk-${f.risk_type}`}>{RISK_LABELS[f.risk_type]}</span>
              <div className="sentinel-item-body">
                <div className="sentinel-item-title">{f.title}</div>
                <div className="sentinel-item-detail">{f.detail}</div>
              </div>
              <button className="sentinel-dismiss" onClick={() => handleDismiss(f.id)} title="忽略此提醒">
                ✕
              </button>
            </li>
          ))}
          {findings.length > 6 && <li className="sentinel-more">…还有 {findings.length - 6} 项</li>}
        </ul>
      )}
    </div>
  );
}
