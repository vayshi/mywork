import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import GlobalSearch from '@/components/common/GlobalSearch';

// Mock the backend search call so the component never hits Tauri.
vi.mock('@/services/tauri', () => ({
  globalSearch: vi.fn(),
}));

import { globalSearch } from '@/services/tauri';
const mockGlobalSearch = globalSearch as unknown as ReturnType<typeof vi.fn>;

describe('GlobalSearch', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockGlobalSearch.mockResolvedValue([]);
  });

  it('shows default quick commands when query is empty', async () => {
    render(<GlobalSearch onClose={() => {}} onNavigate={() => {}} />);

    await waitFor(() => expect(screen.getByText('新建项目')).toBeTruthy());
    expect(screen.getByText('新建任务')).toBeTruthy();
    expect(screen.getByText('新建笔记')).toBeTruthy();
  });

  it('matches the "新建项目" command when typing "项目"', async () => {
    render(<GlobalSearch onClose={() => {}} onNavigate={() => {}} />);

    const input = screen.getByPlaceholderText(
      '搜索项目、任务、文件、命令...',
    ) as HTMLInputElement;
    fireEvent.change(input, { target: { value: '项目' } });

    await waitFor(() => expect(screen.getAllByText('新建项目').length).toBeGreaterThan(0));
  });

  it('matches the "新建任务" command when typing "task"', async () => {
    render(<GlobalSearch onClose={() => {}} onNavigate={() => {}} />);

    const input = screen.getByPlaceholderText(
      '搜索项目、任务、文件、命令...',
    ) as HTMLInputElement;
    fireEvent.change(input, { target: { value: 'task' } });

    await waitFor(() => expect(screen.getAllByText('新建任务').length).toBeGreaterThan(0));
  });

  it('renders backend hits as result items', async () => {
    mockGlobalSearch.mockResolvedValue([
      { id: 'p1', title: '后端项目A', subtitle: '从数据库来', category: 'project' },
    ]);

    render(<GlobalSearch onClose={() => {}} onNavigate={() => {}} />);
    const input = screen.getByPlaceholderText(
      '搜索项目、任务、文件、命令...',
    ) as HTMLInputElement;
    fireEvent.change(input, { target: { value: '后端' } });

    await waitFor(() => expect(screen.getByText('后端项目A')).toBeTruthy());
    expect(mockGlobalSearch).toHaveBeenCalledWith('后端');
  });

  it('calls onClose when Escape is pressed', async () => {
    const onClose = vi.fn();
    render(<GlobalSearch onClose={onClose} onNavigate={() => {}} />);

    const input = screen.getByPlaceholderText(
      '搜索项目、任务、文件、命令...',
    ) as HTMLInputElement;
    fireEvent.keyDown(input, { key: 'Escape' });

    expect(onClose).toHaveBeenCalledTimes(1);
  });
});
