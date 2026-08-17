import { describe, it, expect, vi, beforeEach } from 'vitest';

// Mock Tauri 的底层 invoke，只验证「命令名 + 参数」映射是否正确对齐 lib.rs。
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}));

import { invoke } from '@tauri-apps/api/core';
import {
  kbNoteCreate,
  kbNoteRead,
  kbNoteUpdate,
  kbNoteDelete,
  kbNoteRebuildIndex,
  kbNoteSearch,
} from '@/services/tauri';

const mockInvoke = vi.mocked(invoke);

describe('knowledge service command mapping', () => {
  beforeEach(() => {
    mockInvoke.mockReset();
    mockInvoke.mockResolvedValue(undefined);
  });

  it('kb_note_create carries body (+ optional notebook)', async () => {
    await kbNoteCreate('# Hello');
    expect(mockInvoke).toHaveBeenCalledWith('kb_note_create', { body: '# Hello', notebook: undefined });

    mockInvoke.mockClear();
    await kbNoteCreate('# Hi', 'kb_default');
    expect(mockInvoke).toHaveBeenCalledWith('kb_note_create', { body: '# Hi', notebook: 'kb_default' });
  });

  it('kb_note_read carries id', async () => {
    await kbNoteRead('note-123');
    expect(mockInvoke).toHaveBeenCalledWith('kb_note_read', { id: 'note-123' });
  });

  it('kb_note_update carries id + body', async () => {
    await kbNoteUpdate('note-123', '# Updated');
    expect(mockInvoke).toHaveBeenCalledWith('kb_note_update', { id: 'note-123', body: '# Updated' });
  });

  it('kb_note_delete carries id', async () => {
    await kbNoteDelete('note-123');
    expect(mockInvoke).toHaveBeenCalledWith('kb_note_delete', { id: 'note-123' });
  });

  it('kb_note_rebuild_index has no args', async () => {
    await kbNoteRebuildIndex();
    expect(mockInvoke).toHaveBeenCalledWith('kb_note_rebuild_index', undefined);
  });

  it('kb_note_search carries query (+ optional limit)', async () => {
    await kbNoteSearch('复盘');
    expect(mockInvoke).toHaveBeenCalledWith('kb_note_search', { query: '复盘', limit: undefined });

    mockInvoke.mockClear();
    await kbNoteSearch('复盘', 10);
    expect(mockInvoke).toHaveBeenCalledWith('kb_note_search', { query: '复盘', limit: 10 });
  });
});
