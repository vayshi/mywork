import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import SkillsModule from '@/modules/skills/SkillsModule';
import { NotifyProvider } from '@/hooks/useNotify';

const mockGetSkills = vi.fn();
const mockGetSkillCategories = vi.fn();
const mockCreateSkillCategory = vi.fn();
const mockGetSetting = vi.fn();
const mockGetSops = vi.fn();
const mockGenerateSopFromSkill = vi.fn();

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
  getSops: () => mockGetSops(),
  generateSopFromSkill: (skillId: string) => mockGenerateSopFromSkill(skillId),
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
    mockGetSops.mockResolvedValue([]);
    mockGenerateSopFromSkill.mockResolvedValue(null);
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

  // ── SOP 生成功能测试 ──

  /** 渲染含一个可生成 SOP 的 Skill 卡片的模块 */
  function setupSkillForSop() {
    mockGetSkills.mockResolvedValue([
      { id: 'sk1', title: '部署助手', excerpt: '', tags: '[]', file_path: '/x/SKILL.md', category: '_uncategorized', sort_order: 0 },
    ]);
    mockGetSkillCategories.mockResolvedValue([
      { id: '_uncategorized', name: '未分类', color: '', sort_order: 9999 },
    ]);
    renderSkills();
  }

  it('generates SOP from skill: invokes command, switches to SOP tab and shows template badge', async () => {
    setupSkillForSop();
    mockGenerateSopFromSkill.mockResolvedValue({
      id: 'sop_1',
      skill_id: 'sk1',
      title: '部署助手 操作手册',
      content: '# 部署助手 操作手册\n\n## 目标\n\n自动化部署',
      source: 'template',
      sort_order: 1,
      created_at: '2026-08-15T00:00:00',
      updated_at: '2026-08-15T00:00:00',
    });

    await waitFor(() => expect(screen.getByText('🔧 生成 SOP')).toBeTruthy());
    fireEvent.click(screen.getByText('🔧 生成 SOP'));

    // invoke 以正确 skillId 调用
    await waitFor(() => expect(mockGenerateSopFromSkill).toHaveBeenCalledWith('sk1'));
    // 自动切换到 SOP tab 且新 SOP 卡片渲染
    await waitFor(() => expect(screen.getByText('部署助手 操作手册')).toBeTruthy());
    // 模板来源徽章展示
    expect(screen.getByText('📋 模板')).toBeTruthy();
    // 空状态提示消失
    expect(screen.queryByText(/尚无 SOP/)).toBeNull();
  });

  it('shows SOP generate failure without switching tab content', async () => {
    setupSkillForSop();
    mockGenerateSopFromSkill.mockRejectedValue(new Error('Skill 文件内容为空，无法生成 SOP'));

    await waitFor(() => expect(screen.getByText('🔧 生成 SOP')).toBeTruthy());
    fireEvent.click(screen.getByText('🔧 生成 SOP'));

    // invoke 被调用但失败
    await waitFor(() => expect(mockGenerateSopFromSkill).toHaveBeenCalledWith('sk1'));
    // 失败后回到 skills tab（Skill 卡片仍可见），SOP 空列表未新增
    await waitFor(() => expect(screen.getByText('部署助手')).toBeTruthy());
  });
});
