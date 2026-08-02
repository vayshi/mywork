import { useEffect, useState } from 'react';
import { getHealthScores } from '@/services/tauri';
import type { HealthScore } from '@/types';

const LEVEL_COLOR: Record<string, string> = {
  healthy: 'var(--db-success)',
  watch: 'var(--db-warning)',
  warning: 'var(--db-warning)',
  critical: 'var(--db-danger)',
};

/**
 * 工作健康度总览（创意 1 · 首屏智能体感）。
 * 数据源：get_health_scores —— 纯本地规则气压表，零 LLM、不依赖哨兵开关，
 * 因此即使哨兵关闭也常驻展示，让「有个东西在替我操心」成为首屏默认感知。
 */
export default function HealthOverview() {
  const [scores, setScores] = useState<HealthScore[]>([]);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    getHealthScores()
      .then(setScores)
      .catch(() => setScores([]))
      .finally(() => setLoading(false));
  }, []);

  if (loading) {
    return <div className="db-health db-health--loading">健康度计算中…</div>;
  }
  if (scores.length === 0) return null;

  const avg = Math.round(scores.reduce((s, h) => s + h.score, 0) / scores.length);
  const worst = scores.reduce((a, b) => (b.score < a.score ? b : a));
  const attention = scores.filter(
    (s) => s.level === 'warning' || s.level === 'critical',
  ).length;
  const color = LEVEL_COLOR[worst.level] ?? 'var(--db-text-muted)';

  return (
    <div className="db-health" style={{ borderColor: color }} title="本地规则气压表 · 跨项目工作健康度">
      <span className="db-health-score" style={{ color }}>{avg}</span>
      <div className="db-health-meta">
        <span className="db-health-label">工作健康度</span>
        <span className="db-health-sub">
          {attention > 0 ? (
            <>{attention} 个项目需关注<span className="db-health-dot" style={{ background: color }} /></>
          ) : (
            '一切平稳 ✓'
          )}
        </span>
      </div>
    </div>
  );
}
