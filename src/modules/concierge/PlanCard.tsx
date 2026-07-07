import type { ConciergePlan } from '@/types';

interface Props {
  plan: ConciergePlan;
  onAdopt: () => void;
  adopting: boolean;
}

export default function PlanCard({ plan, onAdopt, adopting }: Props) {
  const taskCount = plan.phases.reduce((acc, p) => acc + p.tasks.length, 0);
  const subCount = plan.phases.reduce(
    (acc, p) => acc + p.tasks.reduce((a, t) => a + t.subs.length, 0),
    0,
  );

  return (
    <div className="plan-card">
      <div className="plan-card-head">
        <h3>{plan.title || '未命名计划'}</h3>
        {plan.description && <p className="plan-desc">{plan.description}</p>}
        <div className="plan-meta">
          {plan.phases.length} 阶段 · {taskCount} 主任务 · {subCount} 子任务
        </div>
      </div>

      <div className="plan-phases">
        {plan.phases.map((ph, i) => (
          <div className="plan-phase" key={i}>
            <div className="phase-title">▸ {ph.title}</div>
            <ul className="phase-tasks">
              {ph.tasks.map((t, j) => (
                <li key={j}>
                  <span className="task-title">{t.title}</span>
                  {t.subs.length > 0 && (
                    <span className="sub-count">（{t.subs.length} 子任务）</span>
                  )}
                </li>
              ))}
            </ul>
          </div>
        ))}
      </div>

      <button className="btn-primary plan-adopt" onClick={onAdopt} disabled={adopting}>
        {adopting ? '创建中…' : '✓ 创建为项目'}
      </button>
    </div>
  );
}
