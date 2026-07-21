import { describe, it, expect, vi, beforeEach } from 'vitest';

// Mock Tauri 的底层 invoke，只验证「命令名 + 参数」映射是否正确对齐 lib.rs。
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}));

import { invoke } from '@tauri-apps/api/core';
import {
  createKnowledgeNote,
  readKnowledgeNote,
  updateKnowledgeNote,
  deleteKnowledgeNote,
  rebuildKnowledgeIndex,
  searchKnowledge,
} from '@/services/tauri';

const mockInvoke = vi.mocked(invoke);

describe('knowledge service command mapping', () => {
  beforeEach(() => {
    mockInvoke.mockReset();
    mockInvoke.mockResolvedValue(undefined);
  });

  it('create_knowledge_note carries body (+ optional notebook)', async () => {
    await createKnowledgeNote('# Hello');
    expect(mockInvoke).toHaveBeenCalledWith('create_knowledge_note', { body: '# Hello', notebook: undefined });

    mockInvoke.mockClear();
    await createKnowledgeNote('# Hi', 'kb_default');
    expect(mockInvoke).toHaveBeenCalledWith('create_knowledge_note', { body: '# Hi', notebook: 'kb_default' });
  });

  it('read_knowledge_note carries id', async () => {
    await readKnowledgeNote('note-123');
    expect(mockInvoke).toHaveBeenCalledWith('read_knowledge_note', { id: 'note-123' });
  });

  it('update_knowledge_note carries id + body', async () => {
    await updateKnowledgeNote('note-123', '# Updated');
    expect(mockInvoke).toHaveBeenCalledWith('update_knowledge_note', { id: 'note-123', body: '# Updated' });
  });

  it('delete_knowledge_note carries id', async () => {
    await deleteKnowledgeNote('note-123');
    expect(mockInvoke).toHaveBeenCalledWith('delete_knowledge_note', { id: 'note-123' });
  });

  it('rebuild_knowledge_index has no args', async () => {
    await rebuildKnowledgeIndex();
    expect(mockInvoke).toHaveBeenCalledWith('rebuild_knowledge_index', undefined);
  });

  it('search_knowledge carries query (+ optional limit)', async () => {
    await searchKnowledge('复盘');
    expect(mockInvoke).toHaveBeenCalledWith('search_knowledge', { query: '复盘', limit: undefined });

    mockInvoke.mockClear();
    await searchKnowledge('复盘', 10);
    expect(mockInvoke).toHaveBeenCalledWith('search_knowledge', { query: '复盘', limit: 10 });
  });
});
