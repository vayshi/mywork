import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import ProjectList from '@/modules/projects/ProjectList';
import { NotifyProvider } from '@/hooks/useNotify';

// Mock the Tauri service layer — components never hit the real backend.
vi.mock('@/services/tauri', () => ({
  getProjects: vi.fn(),
  createProject: vi.fn(),
  deleteProject: vi.fn(),
  getHealthScores: vi.fn(),
}));

import { getProjects, createProject, getHealthScores } from '@/services/tauri';

const mockGetProjects = getProjects as unknown as ReturnType<typeof vi.fn>;
const mockCreateProject = createProject as unknown as ReturnType<typeof vi.fn>;
const mockGetHealthScores = getHealthScores as unknown as ReturnType<typeof vi.fn>;

function renderList() {
  return render(
    <NotifyProvider>
      <ProjectList onSelectProject={() => {}} />
    </NotifyProvider>,
  );
}

describe('ProjectList', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockGetProjects.mockResolvedValue([]);
    mockCreateProject.mockResolvedValue({});
    mockGetHealthScores.mockResolvedValue([]);
  });

  it('renders the empty state when no projects exist', async () => {
    renderList();
    await waitFor(() => expect(screen.getByText('还没有项目')).toBeTruthy());
  });

  it('blocks creation and shows an error when title is empty', async () => {
    renderList();
    await waitFor(() => expect(screen.getByText('+ 新建项目')).toBeTruthy());

    fireEvent.click(screen.getByText('+ 新建项目'));
    fireEvent.click(screen.getByText('创建项目'));

    expect(screen.getByText('请填写项目标题')).toBeTruthy();
    expect(mockCreateProject).not.toHaveBeenCalled();
  });

  it('creates a project when the title is provided', async () => {
    renderList();
    await waitFor(() => expect(screen.getByText('+ 新建项目')).toBeTruthy());

    fireEvent.click(screen.getByText('+ 新建项目'));

    const titleInput = screen.getByPlaceholderText('输入项目标题') as HTMLInputElement;
    fireEvent.change(titleInput, { target: { value: '我的新项目' } });
    fireEvent.click(screen.getByText('创建项目'));

    await waitFor(() => expect(mockCreateProject).toHaveBeenCalledTimes(1));
    expect(mockCreateProject).toHaveBeenCalledWith(
      '我的新项目',
      '',
      '',
      '',
    );
  });

  it('renders projects returned by getProjects', async () => {
    mockGetProjects.mockResolvedValue([
      {
        id: 'p1',
        title: '已存在项目',
        description: '描述',
        owner: 'alice',
        due_date: '',
        progress: 0,
      },
    ]);

    renderList();
    await waitFor(() => expect(screen.getByText('已存在项目')).toBeTruthy());
  });
});
