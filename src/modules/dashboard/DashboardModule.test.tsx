import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import DashboardModule from '@/modules/dashboard/DashboardModule';
import { NotifyProvider } from '@/hooks/useNotify';

const mockGetDashboardSections = vi.fn();
const mockCreateDashboardSection = vi.fn();

vi.mock('@/services/tauri', () => ({
  getDashboardSections: () => mockGetDashboardSections(),
  createDashboardSection: (...args: unknown[]) => mockCreateDashboardSection(...args),
  getDashboardCards: vi.fn().mockResolvedValue([]),
  getPomodoroStats: vi.fn().mockResolvedValue([0, 0]),
  getCountdowns: vi.fn().mockResolvedValue([]),
  getDashboardWeekTasks: vi.fn().mockResolvedValue([]),
  getHealthScores: vi.fn().mockResolvedValue([]),
  getRiskFindings: vi.fn().mockResolvedValue([]),
  getSentinelEnabled: vi.fn().mockResolvedValue(false),
  getDueTasks: vi.fn().mockResolvedValue([]),
  getReviews: vi.fn().mockResolvedValue([]),
  listLearnings: vi.fn().mockResolvedValue([]),
  getSelectableTaskSubs: vi.fn().mockResolvedValue([]),
  wikiGetIndex: vi.fn().mockResolvedValue({
    wiki_root: '/tmp/wiki',
    index_content: '',
    hot_content: '',
    tree: [],
    total_pages: 0,
  }),
  createDirectory: vi.fn().mockResolvedValue(undefined),
  readTextFile: vi.fn().mockResolvedValue(''),
  writeTextFile: vi.fn().mockResolvedValue(undefined),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(() => Promise.resolve(() => {})),
}));

function renderDashboard() {
  return render(
    <NotifyProvider>
      <DashboardModule />
    </NotifyProvider>,
  );
}

describe('DashboardModule', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockGetDashboardSections.mockResolvedValue([]);
    mockCreateDashboardSection.mockResolvedValue({
      id: 'sec1',
      title: '新分区',
      section_type: 'todo',
      sort_order: 0,
      collapsed: false,
    });
  });

  it('renders welcome empty state', async () => {
    renderDashboard();
    await waitFor(() => expect(screen.getByText('欢迎来到工作台')).toBeTruthy());
  });

  it('renders existing sections', async () => {
    mockGetDashboardSections.mockResolvedValue([
      { id: 'sec1', title: '待办', section_type: 'todo', sort_order: 0, collapsed: false },
    ]);
    renderDashboard();
    await waitFor(() => expect(screen.getByText('待办')).toBeTruthy());
  });

  it('creates a new section when title is provided', async () => {
    renderDashboard();
    await waitFor(() => expect(screen.getByPlaceholderText('新分区标题...')).toBeTruthy());

    const input = screen.getByPlaceholderText('新分区标题...') as HTMLInputElement;
    fireEvent.change(input, { target: { value: '我的分区' } });
    fireEvent.click(screen.getByText('+ 添加分区'));

    await waitFor(() => expect(mockCreateDashboardSection).toHaveBeenCalledWith('我的分区', 'todo'));
  });
});
