import { useMemo, useState, useEffect } from 'react';
import type { ConciergePlan, PlanSelection } from '@/types';

interface Props {
  plan: ConciergePlan;
  onAdopt: (selection?: PlanSelection) => void;
  adopting: boolean;
}

export default function PlanCard({ plan, onAdopt, adopting }: Props) {
  const totalTasks = plan.phases.reduce((acc, p) => acc + p.tasks.length, 0);

  // 勾选状态：阶段 + 任务两级。任务从属于父阶段。
  const [phaseOn, setPhaseOn] = useState<boolean[]>(() => plan.phases.map(() => true));
  const [taskOn, setTaskOn] = useState<boolean[][]>(() =>
    plan.phases.map((p) => p.tasks.map(() => true)),
  );

  useEffect(() => {
    setPhaseOn(plan.phases.map(() => true));
    setTaskOn(plan.phases.map((p) => p.tasks.map(() => true)));
  }, [plan]);

  const allOn = useMemo(
    () => phaseOn.every(Boolean) && taskOn.every((row) => row.every(Boolean)),
    [phaseOn, taskOn],
  );

  const selectedCount = useMemo(() => {
    let n = 0;
    phaseOn.forEach((on, pi) => {
      if (!on) return;
      n += 1; // 阶段本身
      taskOn[pi].forEach((ton) => {
        if (ton) n += 1;
      });
    });
    return n;
  }, [phaseOn, taskOn]);

  const totalCount = plan.phases.length + totalTasks;

  const togglePhase = (pi: number) =>
    setPhaseOn((prev) => prev.map((v, i) => (i === pi ? !v : v)));

  const toggleTask = (pi: number, ti: number) =>
    setTaskOn((prev) => prev.map((row, i) => (i === pi ? row.map((v, j) => (j === ti ? !v : v)) : row)));

  const toggleAll = () => {
    const next = !allOn;
    setPhaseOn(plan.phases.map(() => next));
    setTaskOn(plan.phases.map((p) => p.tasks.map(() => next)));
  };

  // 构造 PlanSelection：无取消则传 undefined（后端按全选处理），否则只传仍勾选的部分
  const buildSelection = (): PlanSelection | undefined => {
    if (allOn) return undefined;
    const phases: number[] = [];
    const tasks: [number, number][] = [];
    phaseOn.forEach((on, pi) => {
      if (!on) return;
      phases.push(pi);
      taskOn[pi].forEach((ton, ti) => {
        if (ton) tasks.push([pi, ti]);
      });
    });
    return { phases, tasks };
  };

  const handleAdopt = () => onAdopt(buildSelection());

  return (
    <div className="plan-card">
      <div className="plan-card-head">
        <h3>{plan.title || '未命名计划'}</h3>
        {plan.description && <p className="plan-desc">{plan.description}</p>}
        <div className="plan-meta">
          {plan.phases.length} 阶段 · {totalTasks} 主任务
        </div>
      </div>

      {/* 选择工具条 */}
      <div className="plan-selbar">
        <button
          type="button"
          className={`sel-toggle${allOn ? ' on' : ''}`}
          onClick={toggleAll}
          aria-pressed={allOn}
        >
          <span className="sel-box">{allOn ? '✓' : ''}</span>
          {allOn ? '全选' : '全不选'}
        </button>
        <span className="plan-selcount">
          已选 <b>{selectedCount}</b> / {totalCount} 项
        </span>
        {!allOn && <span className="plan-selhint">部分采纳将只落库勾选项</span>}
      </div>

      <div className="plan-phases">
        {plan.phases.map((ph, pi) => {
          const pOn = phaseOn[pi];
          return (
            <div className={`plan-phase${pOn ? '' : ' off'}`} key={pi}>
              <div className="phase-row">
                <button
                  type="button"
                  className={`sel-toggle phase-toggle${pOn ? ' on' : ''}`}
                  onClick={() => togglePhase(pi)}
                  aria-pressed={pOn}
                >
                  <span className="sel-box">{pOn ? '✓' : ''}</span>
                </button>
                <div className="phase-title" onClick={() => togglePhase(pi)}>
                  ▸ {ph.title}
                </div>
              </div>
              {ph.tasks.length > 0 && (
                <ul className="phase-tasks">
                  {ph.tasks.map((t, ti) => {
                    const tOn = taskOn[pi][ti];
                    const disabled = !pOn;
                    return (
                      <li key={ti} className={disabled ? 'disabled' : ''}>
                        <button
                          type="button"
                          className={`sel-toggle task-toggle${tOn ? ' on' : ''}`}
                          onClick={() => !disabled && toggleTask(pi, ti)}
                          disabled={disabled}
                          aria-pressed={tOn}
                        >
                          <span className="sel-box">{tOn ? '✓' : ''}</span>
                        </button>
                        <span className="task-title" onClick={() => !disabled && toggleTask(pi, ti)}>
                          {t.title}
                        </span>
                        {t.subs.length > 0 && (
                          <span className="sub-count">（{t.subs.length} 子任务）</span>
                        )}
                      </li>
                    );
                  })}
                </ul>
              )}
            </div>
          );
        })}
      </div>

      <button
        className="btn-primary plan-adopt"
        onClick={handleAdopt}
        disabled={adopting || selectedCount === 0}
      >
        {adopting
          ? '创建中…'
          : allOn
            ? '✓ 创建为项目'
            : selectedCount === 0
              ? '请至少选择一项'
              : `✓ 创建选中 ${selectedCount} 项`}
      </button>
    </div>
  );
}
