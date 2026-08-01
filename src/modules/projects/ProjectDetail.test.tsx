import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import ProjectDetail from '@/modules/projects/ProjectDetail';
import { NotifyProvider } from '@/hooks/useNotify';

const mockGetProjectProgress = vi.fn();
const mockGetPhases = vi.fn();
const mockGetTaskMains = vi.fn();
const mockGetTaskSubs = vi.fn();
const mockGetFocusSeconds = vi.fn();
const mockCreatePhase = vi.fn();
const mockDeletePhase = vi.fn();
const mockCreateTaskMain = vi.fn();
const mockDeleteTaskMain = vi.fn();
const mockCreateTaskSub = vi.fn();
const mockDeleteTaskSub = vi.fn();
const mockBulkToggleTaskSubs = vi.fn();
const mockMoveTaskSub = vi.fn();
const mockGetTaskRelations = vi.fn();
const mockCreateTaskRelation = vi.fn();
const mockDeleteTaskRelation = vi.fn();
const mockUpdatePhase = vi.fn();
const mockUpdateTaskMain = vi.fn();
const mockUpdateTaskSub = vi.fn();
const mockGetTaskActivity = vi.fn();

vi.mock('@/services/tauri', () => ({
  getProjectProgress: (...args: unknown[]) => mockGetProjectProgress(...args),
  getPhases: (...args: unknown[]) => mockGetPhases(...args),
  getTaskMains: (...args: unknown[]) => mockGetTaskMains(...args),
  getTaskSubs: (...args: unknown[]) => mockGetTaskSubs(...args),
  getFocusSeconds: (...args: unknown[]) => mockGetFocusSeconds(...args),
  createPhase: (...args: unknown[]) => mockCreatePhase(...args),
  deletePhase: (...args: unknown[]) => mockDeletePhase(...args),
  createTaskMain: (...args: unknown[]) => mockCreateTaskMain(...args),
  deleteTaskMain: (...args: unknown[]) => mockDeleteTaskMain(...args),
  createTaskSub: (...args: unknown[]) => mockCreateTaskSub(...args),
  deleteTaskSub: (...args: unknown[]) => mockDeleteTaskSub(...args),
  bulkToggleTaskSubs: (...args: unknown[]) => mockBulkToggleTaskSubs(...args),
  moveTaskSub: (...args: unknown[]) => mockMoveTaskSub(...args),
  getTaskRelations: (...args: unknown[]) => mockGetTaskRelations(...args),
  createTaskRelation: (...args: unknown[]) => mockCreateTaskRelation(...args),
  deleteTaskRelation: (...args: unknown[]) => mockDeleteTaskRelation(...args),
  updatePhase: (...args: unknown[]) => mockUpdatePhase(...args),
  updateTaskMain: (...args: unknown[]) => mockUpdateTaskMain(...args),
  updateTaskSub: (...args: unknown[]) => mockUpdateTaskSub(...args),
  getTaskActivity: (...args: unknown[]) => mockGetTaskActivity(...args),
}));

vi.mock('@/utils/logger', () => ({
  logger: {
    debug: vi.fn(),
    info: vi.fn(),
    warn: vi.fn(),
    error: vi.fn(),
  },
}));

function renderDetail(projectId = 'p1') {
  return render(
    <NotifyProvider>
      <ProjectDetail projectId={projectId} onBack={() => {}} />
    </NotifyProvider>,
  );
}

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

const sub = {
  id: 's1',
  main_id: 'm1',
  title: '子任务',
  assignee: 'alice',
  start_date: '',
  due_date: '2026-12-31',
  completed: false,
  status: 'todo' as const,
  priority: 'normal' as const,
  tags: '[]',
  sort_order: 0,
};

describe('ProjectDetail', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockGetProjectProgress.mockResolvedValue(0);
    mockGetPhases.mockResolvedValue([phase]);
    mockGetTaskMains.mockResolvedValue([main]);
    mockGetTaskSubs.mockResolvedValue([sub]);
    mockGetFocusSeconds.mockResolvedValue([]);
    mockCreatePhase.mockResolvedValue({ ...phase, id: 'ph2' });
    mockDeletePhase.mockResolvedValue(undefined);
    mockCreateTaskMain.mockResolvedValue({ ...main, id: 'm2' });
    mockDeleteTaskMain.mockResolvedValue(undefined);
    mockCreateTaskSub.mockResolvedValue({ ...sub, id: 's2' });
    mockDeleteTaskSub.mockResolvedValue(undefined);
    mockBulkToggleTaskSubs.mockResolvedValue(undefined);
    mockMoveTaskSub.mockResolvedValue(undefined);
    mockGetTaskRelations.mockResolvedValue([]);
    mockCreateTaskRelation.mockResolvedValue(undefined);
    mockDeleteTaskRelation.mockResolvedValue(undefined);
    mockUpdatePhase.mockResolvedValue(undefined);
    mockUpdateTaskMain.mockResolvedValue(undefined);
    mockUpdateTaskSub.mockResolvedValue(undefined);
    mockGetTaskActivity.mockResolvedValue([]);
  });

  it('renders empty state when no phases exist', async () => {
    mockGetPhases.mockResolvedValue([]);
    mockGetTaskMains.mockResolvedValue([]);
    renderDetail();
    await waitFor(() => expect(screen.getByText('还没有阶段，请先添加一个阶段来开始管理任务')).toBeTruthy());
  });

  it('renders project progress and phase tree', async () => {
    mockGetProjectProgress.mockResolvedValue(42);
    renderDetail();
    await waitFor(() => expect(screen.getByText('42%')).toBeTruthy());
    await waitFor(() => expect(screen.getAllByText('第一阶段')[0]).toBeTruthy());
    // 阶段默认折叠，需先展开才能看到任务
    fireEvent.click(screen.getByTitle('展开'));
    await waitFor(() => expect(screen.getByText('主任务')).toBeTruthy());
    await waitFor(() => expect(screen.getByText('子任务')).toBeTruthy());
  });

  it('creates a phase when title is provided', async () => {
    renderDetail();
    await waitFor(() => expect(screen.getByPlaceholderText('输入阶段名称（如：第一阶段 - 需求分析）')).toBeTruthy());

    const input = screen.getByPlaceholderText('输入阶段名称（如：第一阶段 - 需求分析）') as HTMLInputElement;
    fireEvent.change(input, { target: { value: '新阶段' } });
    fireEvent.click(screen.getByText('+ 添加阶段'));

    await waitFor(() => expect(mockCreatePhase).toHaveBeenCalledWith('p1', '新阶段'));
  });

  it('deletes a phase when delete button is clicked', async () => {
    renderDetail();
    await waitFor(() => expect(screen.getAllByText('第一阶段')[0]).toBeTruthy());

    const deleteBtn = screen.getByTitle('删除阶段');
    fireEvent.click(deleteBtn);

    await waitFor(() => expect(mockDeletePhase).toHaveBeenCalledWith('ph1'));
  });

  it('creates a main task under a phase', async () => {
    renderDetail();
    await waitFor(() => expect(screen.getAllByText('第一阶段')[0]).toBeTruthy());
    // 阶段默认折叠，先展开再操作主任务表单
    fireEvent.click(screen.getByTitle('展开'));
    await waitFor(() => expect(screen.getByPlaceholderText('+ 新建主任务...')).toBeTruthy());

    const input = screen.getByPlaceholderText('+ 新建主任务...') as HTMLInputElement;
    fireEvent.change(input, { target: { value: '新主任务' } });
    const addMainBtn = document.querySelector('.add-main-form button') as HTMLButtonElement;
    fireEvent.click(addMainBtn);

    await waitFor(() => expect(mockCreateTaskMain).toHaveBeenCalledWith('ph1', '新主任务'));
  });

  it('shows a notification when data loading fails', async () => {
    mockGetPhases.mockRejectedValue(new Error('network'));
    renderDetail();
    await waitFor(() => expect(screen.getByText(/加载项目数据失败/)).toBeTruthy());
  });
});
