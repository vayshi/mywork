import { useState } from 'react';
import type { DashboardSection, DashboardSectionType } from '@/types';
import {
  getDashboardSections,
  createDashboardSection,
} from '@/services/tauri';
import { useAsyncData } from '@/hooks/useAsyncData';
import { useNotify } from '@/hooks/useNotify';
import Section from './Section';
import QuickActions from './QuickActions';
import InspirationWidget from './InspirationWidget';
import WeekCalendar from './widgets/WeekCalendar';
import Pomodoro from './widgets/Pomodoro';
import Countdown from './widgets/Countdown';
import SentinelBar from './SentinelBar';
import HealthOverview from './HealthOverview';
import TodayDigest from './TodayDigest';
import { logger } from '../../utils/logger';
import './dashboard.css';
import './dashboard-ai.css';

/** Section type options offered in the "add section" form. */
const SECTION_TYPES: { value: DashboardSectionType; label: string }[] = [
  { value: 'todo',     label: '待办' },
  { value: 'projects', label: '项目' },
  { value: 'memo',     label: 'Memo' },
  { value: 'notes',    label: '笔记' },
];

/**
 * Dashboard module — Apex Dashboard integration landing page.
 * Left sidebar: widgets (Week Calendar / Pomodoro / Countdown / Quick Actions).
 * Right main area: sections containing cards (P0+P1 scope).
 */
export default function DashboardModule() {
  const { data: sections, setData } = useAsyncData<DashboardSection[]>(
    () => getDashboardSections(),
    [],
    false,
    [],
  );
  const [newTitle, setNewTitle] = useState('');
  const [newType, setNewType] = useState<DashboardSectionType>('todo');
  const { notify } = useNotify();

  const handleAddSection = async () => {
    const title = newTitle.trim();
    if (!title) return;
    try {
      const created = await createDashboardSection(title, newType);
      setData((prev) => [...prev, created]);
      setNewTitle('');
    } catch (e) {
      logger.error('[dashboard] addSection failed:', e);
      notify(`添加分区失败: ${e}`);
    }
  };

  const handleSectionDeleted = (id: string) => {
    setData((prev) => prev.filter((s) => s.id !== id));
  };

  return (
    <section className="module-view active">
      <div className="dashboard-layout">
        {/* ── Left: Widgets sidebar ── */}
        <aside className="dashboard-widgets">
          <WeekCalendar />
          <Pomodoro />
          <Countdown />
          <QuickActions />
          <InspirationWidget />
        </aside>

        {/* ── Right: Sections + Cards ── */}
        <main className="dashboard-main">
          <div className="dashboard-header">
            <div>
              <div className="dashboard-title">工作台</div>
              <div className="dashboard-subtitle">
                {new Date().toLocaleDateString('zh-CN', {
                  year: 'numeric', month: 'long', day: 'numeric', weekday: 'long',
                })}
              </div>
            </div>
            <div className="dashboard-header-right">
              <HealthOverview />
              <SentinelBar />
            </div>
          </div>

          <TodayDigest />

          {sections.length === 0 && (
            <div className="dashboard-empty">
              <h3>欢迎来到工作台</h3>
              <p>从下方添加你的第一个分区，开始整合项目、待办与专注</p>
            </div>
          )}

          {sections.map((s) => (
            <Section key={s.id} section={s} onDeleted={handleSectionDeleted} />
          ))}

          <div className="dashboard-add-section">
            <input
              placeholder="新分区标题..."
              value={newTitle}
              onChange={(e) => setNewTitle(e.target.value)}
              onKeyDown={(e) => e.key === 'Enter' && handleAddSection()}
            />
            <select value={newType} onChange={(e) => setNewType(e.target.value as DashboardSectionType)}>
              {SECTION_TYPES.map((t) => (
                <option key={t.value} value={t.value}>{t.label}</option>
              ))}
            </select>
            <button onClick={handleAddSection}>+ 添加分区</button>
          </div>
        </main>
      </div>
    </section>
  );
}
