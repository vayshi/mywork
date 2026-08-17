import { describe, it, expect, vi, beforeEach } from 'vitest';

// kbNoteList 用 Tauri fs 命令（read_directory_tree / read_text_file）+ path API 扫描 vault。
// 此处 mock 底层 invoke 与 path，验证「扫描 → 拆 frontmatter → 取 key」的列表逻辑。
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/path', () => ({
  appDataDir: vi.fn(),
  join: vi.fn(),
}));

import { invoke } from '@tauri-apps/api/core';
import { appDataDir, join } from '@tauri-apps/api/path';
import { kbNoteList } from '@/services/tauri';
import type { FsEntry } from '@/types';

const mockInvoke = vi.mocked(invoke) as unknown as ReturnType<typeof vi.fn>;
const mockAppDataDir = vi.mocked(appDataDir);
const mockJoin = vi.mocked(join);

const VAULT = 'C:/data/knowledge/vault';

/** 构造一个 .md 文件条目。 */
function fileEntry(name: string): FsEntry {
  return { name, path: `${VAULT}/${name}`, is_dir: false, children: [] };
}

describe('kbNoteList', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockAppDataDir.mockResolvedValue('C:/data');
    mockJoin.mockImplementation(async (...parts) => parts.join('/'));
  });

  it('collects .md notes, reading frontmatter key as id', async () => {
    mockInvoke.mockImplementation(async (cmd) => {
      if (cmd === 'read_directory_tree') {
        return [
          fileEntry('a.md'),
          fileEntry('note.txt'), // 非 .md → 跳过
          { name: 'sub', path: `${VAULT}/sub`, is_dir: true, children: [] }, // 目录 → 跳过
        ];
      }
      if (cmd === 'read_text_file') {
        return '---\nkey: memo-1\ntags: ["x"]\n---\n\n# 标题';
      }
      return undefined;
    });

    const notes = await kbNoteList();

    expect(mockAppDataDir).toHaveBeenCalled();
    expect(mockInvoke).toHaveBeenCalledWith('read_directory_tree', { path: VAULT, depth: 1 });
    expect(notes).toEqual([
      { id: 'memo-1', filename: 'a.md', preview: '# 标题', tags: ['x'], updatedAt: 0 },
    ]);
  });

  it('skips files without a frontmatter key', async () => {
    mockInvoke.mockImplementation(async (cmd) => {
      if (cmd === 'read_directory_tree') return [fileEntry('a.md')];
      if (cmd === 'read_text_file') return 'no frontmatter here';
      return undefined;
    });

    const notes = await kbNoteList();
    expect(notes).toEqual([]);
  });

  it('silently skips a file whose read fails', async () => {
    mockInvoke.mockImplementation(async (cmd, args) => {
      if (cmd === 'read_directory_tree') return [fileEntry('a.md'), fileEntry('b.md')];
      if (cmd === 'read_text_file') {
        if (args.path === `${VAULT}/a.md`) return '---\nkey: a\n---\n\nbody';
        throw new Error('io error');
      }
      return undefined;
    });

    const notes = await kbNoteList();
    expect(notes).toHaveLength(1);
    expect(notes[0].id).toBe('a');
    expect(notes[0].filename).toBe('a.md');
  });

  it('returns an empty list for an empty vault', async () => {
    mockInvoke.mockImplementation(async (cmd) => {
      if (cmd === 'read_directory_tree') return [];
      return undefined;
    });

    const notes = await kbNoteList();
    expect(notes).toEqual([]);
  });
});
