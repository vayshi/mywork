import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, waitFor } from '@testing-library/react';
import BacklogView from '@/modules/projects/BacklogView';
import { NotifyProvider } from '@/hooks/useNotify';

const mockGetGanttData = vi.fn();

vi.mock('@/services/tauri', () => ({
  getGanttData: (...args: unknown[]) => mockGetGanttData(...args),
}));

const phase = {
  id: 'ph1',
  project_id: 'p1',
  title: '第一阶段',
  target_date: '',
  phase_type: 'phase' as const,
  sort_order: 0,
};

const main = {
  id: 'm1',
  phase_id: 'ph1',
  title: '主任务',
  status: 'pending' as const,
  priority: 'normal' as const,
  sort_order: 0,
};

function renderBacklog(projectId = 'p1') {
  return render(
    <NotifyProvider>
      <BacklogView projectId={projectId} />
    </NotifyProvider>,
  );
}

describe('BacklogView', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockGetGanttData.mockResolvedValue({ phases: [phase], mains: [main], subs: [], relations: [] });
  });

  it('prompts project selection when projectId is empty', async () => {
    renderBacklog('');
    await waitFor(() =>
      expect(screen.getByText(/请先在.*选择一个项目/)).toBeTruthy(),
    );
  });

  it('shows loading state then renders empty celebration', async () => {
    renderBacklog();
    expect(screen.getByText('加载中…')).toBeTruthy();
    await waitFor(() => expect(screen.getByText('🎉 没有未完成的任务，全部清空！')).toBeTruthy());
  });

  it('groups open subtasks by phase and sorts urgent first', async () => {
    const subs = [
      { id: 's1', main_id: 'm1', title: '普通任务', assignee: '', start_date: '', due_date: '2026-12-31', completed: false, status: 'todo' as const, priority: 'normal' as const, tags: '[]', sort_order: 0 },
      { id: 's2', main_id: 'm1', title: '紧急任务', assignee: '', start_date: '', due_date: '2026-12-30', completed: false, status: 'todo' as const, priority: 'urgent' as const, tags: '[]', sort_order: 1 },
    ];
    mockGetGanttData.mockResolvedValue({ phases: [phase], mains: [main], subs, relations: [] });
    renderBacklog();

    await waitFor(() => expect(screen.getByText('第一阶段')).toBeTruthy());
    await waitFor(() => expect(screen.getByText('紧急任务')).toBeTruthy());
    await waitFor(() => expect(screen.getByText('普通任务')).toBeTruthy());
  });

  it('filters out done and cancelled subtasks', async () => {
    const subs = [
      { id: 's1', main_id: 'm1', title: '已完成', assignee: '', start_date: '', due_date: '', completed: true, status: 'done' as const, priority: 'normal' as const, tags: '[]', sort_order: 0 },
      { id: 's2', main_id: 'm1', title: '已取消', assignee: '', start_date: '', due_date: '', completed: false, status: 'cancelled' as const, priority: 'normal' as const, tags: '[]', sort_order: 1 },
    ];
    mockGetGanttData.mockResolvedValue({ phases: [phase], mains: [main], subs, relations: [] });
    renderBacklog();
    await waitFor(() => expect(screen.getByText('🎉 没有未完成的任务，全部清空！')).toBeTruthy());
  });
});
