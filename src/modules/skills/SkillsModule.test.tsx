import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import SkillsModule from '@/modules/skills/SkillsModule';
import { NotifyProvider } from '@/hooks/useNotify';

const mockGetSkills = vi.fn();
const mockGetSkillCategories = vi.fn();
const mockCreateSkillCategory = vi.fn();
const mockGetSetting = vi.fn();

vi.mock('@/services/tauri', () => ({
  getSkills: () => mockGetSkills(),
  getSkillCategories: () => mockGetSkillCategories(),
  scanSkillsDirectory: vi.fn().mockResolvedValue([]),
  translateSkillExcerpts: vi.fn().mockResolvedValue(0),
  getSetting: (...args: unknown[]) => mockGetSetting(...args),
  readTextFile: vi.fn().mockResolvedValue(''),
  writeTextFile: vi.fn().mockResolvedValue(undefined),
  createSkillCategory: (...args: unknown[]) => mockCreateSkillCategory(...args),
  updateSkillCategory: vi.fn().mockResolvedValue(undefined),
  deleteSkillCategory: vi.fn().mockResolvedValue(undefined),
  moveSkillCategory: vi.fn().mockResolvedValue(undefined),
  reorderSkillCategories: vi.fn().mockResolvedValue(undefined),
  debugSkillsState: vi.fn().mockResolvedValue(''),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(() => Promise.resolve(() => {})),
}));

function renderSkills() {
  return render(
    <NotifyProvider>
      <SkillsModule />
    </NotifyProvider>,
  );
}

describe('SkillsModule', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockGetSkills.mockResolvedValue([]);
    mockGetSkillCategories.mockResolvedValue([]);
    mockCreateSkillCategory.mockResolvedValue({ id: 'cat1', name: '新分类', color: '', sort_order: 0 });
    mockGetSetting.mockResolvedValue('');
  });

  it('renders empty state and scan hint', async () => {
    renderSkills();
    await waitFor(() =>
      expect(screen.getByText('尚无 Skill 资产，点击右上角「扫描目录」开始添加。')).toBeTruthy(),
    );
  });

  it('renders skills grouped by category', async () => {
    mockGetSkills.mockResolvedValue([
      { id: 'sk1', title: 'Skill A', excerpt: '', tags: '[]', file_path: '', category: 'cat1', sort_order: 0 },
    ]);
    mockGetSkillCategories.mockResolvedValue([
      { id: 'cat1', name: '分类一', color: '#ff0000', sort_order: 0 },
    ]);
    renderSkills();
    await waitFor(() => expect(screen.getByText('分类一')).toBeTruthy());
    await waitFor(() => expect(screen.getByText('Skill A')).toBeTruthy());
  });

  it('creates a new category lane', async () => {
    mockGetSkills.mockResolvedValue([
      { id: 'sk1', title: 'Skill A', excerpt: '', tags: '[]', file_path: '', category: '_uncategorized', sort_order: 0 },
    ]);
    mockGetSkillCategories.mockResolvedValue([
      { id: '_uncategorized', name: '未分类', color: '', sort_order: 9999 },
    ]);
    renderSkills();
    await waitFor(() => expect(screen.getByText('新建分类')).toBeTruthy());
    fireEvent.click(screen.getByText('新建分类'));
    await waitFor(() => expect(mockCreateSkillCategory).toHaveBeenCalledWith('新分类', ''));
  });
});
