import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import KnowledgeView from '@/modules/memory/KnowledgeView';
import { NotifyProvider } from '@/hooks/useNotify';
import type { WikiIndex, KbHit, LintResult, IngestResult } from '@/types';

const mockWikiGetIndex = vi.fn();
const mockSearchKb = vi.fn();
const mockRebuildKbIndex = vi.fn();
const mockWikiIngestWithStream = vi.fn();
const mockReadTextFile = vi.fn();
const mockWriteTextFile = vi.fn();
const mockWikiLint = vi.fn();
const mockCreateDirectory = vi.fn();
const mockReadDirectoryTree = vi.fn();
const mockSetActiveModule = vi.fn();

vi.mock('@/services/tauri', () => ({
  searchKb: (...args: unknown[]) => mockSearchKb(...args),
  rebuildKbIndex: (...args: unknown[]) => mockRebuildKbIndex(...args),
  wikiGetIndex: (...args: unknown[]) => mockWikiGetIndex(...args),
  wikiIngestWithStream: (...args: unknown[]) => mockWikiIngestWithStream(...args),
  readTextFile: (...args: unknown[]) => mockReadTextFile(...args),
  writeTextFile: (...args: unknown[]) => mockWriteTextFile(...args),
  wikiLint: (...args: unknown[]) => mockWikiLint(...args),
  createDirectory: (...args: unknown[]) => mockCreateDirectory(...args),
  readDirectoryTree: (...args: unknown[]) => mockReadDirectoryTree(...args),
}));

vi.mock('@/stores/appStore', () => ({
  useAppStore: () => mockSetActiveModule,
}));

vi.mock('@/hooks/useNotify', () => {
  const stableNotify = vi.fn();
  return {
    useNotify: () => ({ notify: stableNotify }),
    NotifyProvider: ({ children }: { children: React.ReactNode }) => children,
  };
});

/** 渲染 KnowledgeView 并包裹 NotifyProvider */
function renderKnowledgeView() {
  return render(
    <NotifyProvider>
      <KnowledgeView />
    </NotifyProvider>,
  );
}

/** 构造测试用 WikiIndex */
function makeWikiIndex(pages: { title: string; path: string }[] = []): WikiIndex {
  return {
    wiki_root: '/tmp/wiki',
    index_content: '',
    hot_content: '',
    tree: pages.map((p) => ({
      title: p.title,
      relative_path: p.path,
      absolute_path: `/tmp/wiki/${p.path}`,
      is_dir: false,
      children: [],
    })),
    total_pages: pages.length,
  };
}

describe('KnowledgeView', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockWikiGetIndex.mockResolvedValue(makeWikiIndex([]));
    mockSearchKb.mockResolvedValue([]);
    mockRebuildKbIndex.mockResolvedValue(0);
    mockWikiIngestWithStream.mockResolvedValue({
      source_path: 'raw/test.md',
      created_pages: ['entities/Test.md'],
      extracted_entities: [],
      extracted_concepts: [],
      links_added: 0,
      summary: 'ok',
    } as IngestResult);
    mockReadTextFile.mockResolvedValue('# Page');
    mockWriteTextFile.mockResolvedValue(undefined);
    mockWikiLint.mockResolvedValue({
      dead_links: [],
      orphan_pages: [],
      missing_tags: [],
      empty_pages: [],
    } as LintResult);
    mockCreateDirectory.mockResolvedValue(undefined);
    mockReadDirectoryTree.mockResolvedValue([]);
  });

  it('renders wiki tree from index', async () => {
    mockWikiGetIndex.mockResolvedValue(
      makeWikiIndex([
        { title: '页面A', path: 'page-a.md' },
        { title: '页面B', path: 'page-b.md' },
      ]),
    );
    renderKnowledgeView();

    await waitFor(() => {
      expect(screen.getByText('页面A')).toBeTruthy();
      expect(screen.getByText('页面B')).toBeTruthy();
    });
  });

  it('renders empty state when wiki tree empty', async () => {
    mockWikiGetIndex.mockResolvedValue(makeWikiIndex([]));
    renderKnowledgeView();

    await waitFor(() => {
      expect(screen.getByText('Wiki 目录为空')).toBeTruthy();
    });
  });

  it('renders error state when wiki load fails', async () => {
    mockWikiGetIndex.mockRejectedValue(new Error('no wiki dir'));
    renderKnowledgeView();

    await waitFor(() => {
      expect(screen.getByText('⚠️ 加载 Wiki 失败')).toBeTruthy();
    });
  });

  it('search displays hits and navigates on click', async () => {
    const hits: KbHit[] = [
      {
        source_type: 'project',
        source_id: 'p1',
        title: '复盘模板',
        snippet: '这是[复盘]模板',
        project_id: 'p1',
      },
    ];
    mockSearchKb.mockResolvedValue(hits);
    renderKnowledgeView();

    await waitFor(() => {
      expect(screen.getByPlaceholderText('搜索知识库，如「复盘模板」')).toBeTruthy();
    });

    const input = screen.getByPlaceholderText('搜索知识库，如「复盘模板」') as HTMLInputElement;
    fireEvent.change(input, { target: { value: '复盘' } });
    fireEvent.click(screen.getByText('搜索'));

    await waitFor(() => {
      expect(mockSearchKb).toHaveBeenCalledWith('复盘');
    });
    await waitFor(() => {
      expect(screen.getByText('复盘模板')).toBeTruthy();
    });

    // 点击搜索结果导航
    fireEvent.click(screen.getByText('复盘模板'));
    await waitFor(() => {
      expect(mockSetActiveModule).toHaveBeenCalledWith('projects');
    });
  });

  it('rebuild index button calls rebuildKbIndex', async () => {
    mockRebuildKbIndex.mockResolvedValue(42);
    renderKnowledgeView();

    await waitFor(() => {
      expect(screen.getByText('重建索引')).toBeTruthy();
    });

    fireEvent.click(screen.getByText('重建索引'));

    await waitFor(() => {
      expect(mockRebuildKbIndex).toHaveBeenCalled();
      expect(screen.getByText('已重建索引，写入 42 条')).toBeTruthy();
    });
  });

  it('ingest form opens and submits path', async () => {
    renderKnowledgeView();

    await waitFor(() => {
      expect(screen.getByText('➕ 导入到 Wiki')).toBeTruthy();
    });

    // 打开 ingest 表单
    fireEvent.click(screen.getByText('➕ 导入到 Wiki'));

    await waitFor(() => {
      expect(
        screen.getByPlaceholderText('原始资料路径（相对 workspace），如 raw/文章剪藏/xxx.md'),
      ).toBeTruthy();
    });

    // 输入路径并编译
    const input = screen.getByPlaceholderText(
      '原始资料路径（相对 workspace），如 raw/文章剪藏/xxx.md',
    ) as HTMLInputElement;
    fireEvent.change(input, { target: { value: 'raw/test.md' } });
    fireEvent.click(screen.getByText('编译'));

    await waitFor(() => {
      expect(mockWikiIngestWithStream).toHaveBeenCalledWith('raw/test.md', expect.any(Function));
    });
  });

  it('lint panel opens and runs check', async () => {
    mockWikiLint.mockResolvedValue({
      dead_links: [{ page: 'a.md', target: 'b.md' }],
      orphan_pages: ['c.md'],
      missing_tags: ['d.md'],
      empty_pages: [],
    } as LintResult);
    renderKnowledgeView();

    await waitFor(() => {
      expect(screen.getByText('🔍 健康检查')).toBeTruthy();
    });

    // 打开健康检查面板
    fireEvent.click(screen.getByText('🔍 健康检查'));

    await waitFor(() => {
      expect(screen.getByText('开始检查')).toBeTruthy();
    });

    // 运行检查
    fireEvent.click(screen.getByText('开始检查'));

    await waitFor(() => {
      expect(mockWikiLint).toHaveBeenCalled();
    });
  });

  it('wiki index refresh button reloads index', async () => {
    renderKnowledgeView();

    await waitFor(() => {
      expect(screen.getByText('🔄 刷新 Wiki')).toBeTruthy();
    });

    // 初始加载调用一次
    expect(mockWikiGetIndex).toHaveBeenCalledTimes(1);

    // 点击刷新
    fireEvent.click(screen.getByText('🔄 刷新 Wiki'));

    await waitFor(() => {
      expect(mockWikiGetIndex).toHaveBeenCalledTimes(2);
    });
  });
});
