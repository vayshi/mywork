import type { Learning, Decision } from '@/types';
import './memory-ka.css';

function monthKeyOf(iso: string): string {
  return iso.slice(0, 7); // YYYY-MM
}

/**
 * 知识资产概览（创意 3 · 知识复利可视化）。
 * 展示学习/决策存量 + 近 6 月学习沉淀趋势（内联 SVG 柱状图）+ Review→Learning→Decision 回流闭环。
 * 数据由 MemoryModule 传入（其已并行加载 learnings / decisions），不重复请求。
 */
export default function KnowledgeAssets({
  learnings,
  decisions,
}: {
  learnings: Learning[];
  decisions: Decision[];
}) {
  // 最近 6 个月 learnings 按月计数
  const now = new Date();
  const months: string[] = [];
  for (let i = 5; i >= 0; i--) {
    const d = new Date(now.getFullYear(), now.getMonth() - i, 1);
    months.push(`${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}`);
  }
  const counts = months.map(
    (m) => learnings.filter((l) => monthKeyOf(l.created_at) === m).length,
  );
  const max = Math.max(1, ...counts);
  const totalLearn = learnings.length;
  const activeDec = decisions.filter((d) => d.status === 'active').length;
  const aiLearn = learnings.filter((l) => l.source_file === 'dream').length;

  return (
    <section className="ka-panel" aria-label="知识资产概览">
      <div className="ka-stats">
        <div className="ka-stat">
          <span className="ka-stat-value">{totalLearn}</span>
          <span className="ka-stat-label">学习记录</span>
        </div>
        <div className="ka-stat">
          <span className="ka-stat-value">{decisions.length}</span>
          <span className="ka-stat-label">决策（{activeDec} 生效）</span>
        </div>
        <div className="ka-stat">
          <span className="ka-stat-value">{aiLearn}</span>
          <span className="ka-stat-label">AI 自动沉淀</span>
        </div>
      </div>

      <div className="ka-trend">
        <div className="ka-trend-title">近 6 月学习沉淀趋势</div>
        <svg
          className="ka-bars"
          viewBox="0 0 240 64"
          preserveAspectRatio="none"
          role="img"
          aria-label="学习记录月度趋势"
        >
          {counts.map((c, i) => {
            const h = (c / max) * 50;
            const x = 8 + i * 38;
            const y = 54 - h;
            return (
              <g key={i}>
                <rect x={x} y={y} width="24" height={Math.max(h, 0.5)} rx="3" className="ka-bar" />
                <text x={x + 12} y="62" className="ka-bar-label">
                  {months[i].slice(2)}
                </text>
              </g>
            );
          })}
        </svg>
      </div>

      <div className="ka-loop">
        <span className="ka-loop-node">复盘</span>
        <span className="ka-loop-arrow">→</span>
        <span className="ka-loop-node">学习</span>
        <span className="ka-loop-arrow">→</span>
        <span className="ka-loop-node">决策</span>
        <span className="ka-loop-arrow">→</span>
        <span className="ka-loop-node">规划</span>
        <span className="ka-loop-note">知识复利：每次工作都在降低下次成本</span>
      </div>
    </section>
  );
}
