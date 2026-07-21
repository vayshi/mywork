import { useEffect, useMemo, useState, useCallback } from 'react';
import {
  listKnowledgeNotes,
  createKnowledgeNote,
  readKnowledgeNote,
  updateKnowledgeNote,
  deleteKnowledgeNote,
  rebuildKnowledgeIndex,
  searchKnowledge,
} from '@/services/tauri';
import type { KnowledgeNoteListItem, KnowledgeSearchHit } from '@/types';
import { splitFrontmatter, buildNoteBody } from '@/utils/knowledgeMarkdown';
import { useNotify } from '@/hooks/useNotify';
import { useConfirm } from '@/hooks/useConfirm';
import { useCodeMirrorEditor } from '@/hooks/useCodeMirror';
import { logger } from '@/utils/logger';
import './knowledge.css';

/** 当前正在编辑的笔记：id（= frontmatter key）+ frontmatter 字段 + 编辑器 Markdown 正文。 */
interface ActiveNote {
  id: string;
  fields: Record<string, string>;
  body: string;
}

export default function KnowledgeModule() {
  const { notify } = useNotify();
  const { confirm, dialog } = useConfirm();

  // ── 列表 / 搜索状态 ──
  const [notes, setNotes] = useState<KnowledgeNoteListItem[]>([]);
  const [loadingList, setLoadingList] = useState(true);
  const [query, setQuery] = useState('');
  const [searchHits, setSearchHits] = useState<KnowledgeSearchHit[] | null>(null);
  const [searching, setSearching] = useState(false);

  // ── 编辑状态 ──
  const [active, setActive] = useState<ActiveNote | null>(null);
  const [editorBody, setEditorBody] = useState('');
  const [loadingNote, setLoadingNote] = useState(false);
  const [saving, setSaving] = useState(false);
  const [dirty, setDirty] = useState(false);

  // ── 新建表单 ──
  const [creating, setCreating] = useState(false);
  const [newTitle, setNewTitle] = useState('');

  // ── 重建索引报告 ──
  const [rebuildReport, setRebuildReport] = useState<string | null>(null);

  // ── CodeMirror 编辑器（Markdown 源码模式，与写作室统一）──
  const { editorRef, viewRef, insertMd, setContent } = useCodeMirrorEditor({
    initialContent: '',
    onContentChange: () => setDirty(true),
  });

  /** 加载笔记清单（左侧列表）。 */
  const loadNotes = useCallback(async () => {
    setLoadingList(true);
    try {
      const list = await listKnowledgeNotes();
      setNotes(list);
    } catch (e) {
      logger.warn('[knowledge] listKnowledgeNotes failed:', e);
      setNotes([]);
    }
    setLoadingList(false);
  }, []);

  useEffect(() => {
    loadNotes();
  }, [loadNotes]);

  /** 选中一篇笔记：读取完整 body → 拆 frontmatter → 正文注入编辑器。 */
  const selectNote = useCallback(
    async (id: string) => {
      setLoadingNote(true);
      setSearchHits(null);
      try {
        const content = await readKnowledgeNote(id);
        const { fields, body } = splitFrontmatter(content.body);
        setActive({ id, fields, body });
        setEditorBody(body);
        setDirty(false);
      } catch (e) {
        logger.error('[knowledge] readKnowledgeNote failed:', e);
        notify(`读取失败：${e}`, 'error');
      }
      setLoadingNote(false);
    },
    [notify],
  );

  /** 笔记切换 / 正文变化时，把 Markdown 正文载入 CodeMirror 编辑器。 */
  useEffect(() => {
    if (!active) return;
    setContent(editorBody);
    setDirty(false);
  }, [active, editorBody, setContent]);

  /** 搜索：非空 query 走 search_knowledge；清空则回到完整清单。 */
  const runSearch = useCallback(async () => {
    const q = query.trim();
    if (!q) {
      setSearchHits(null);
      return;
    }
    setSearching(true);
    try {
      const res = await searchKnowledge(q);
      setSearchHits(res.hits);
    } catch (e) {
      logger.warn('[knowledge] searchKnowledge failed:', e);
      setSearchHits([]);
    }
    setSearching(false);
  }, [query]);

  /** 新建笔记：以标题生成初始 Markdown，调用 create 后直接选中进入编辑。 */
  const handleCreate = async () => {
    const title = newTitle.trim();
    if (!title) return;
    try {
      const created = await createKnowledgeNote(`# ${title}\n\n`);
      setCreating(false);
      setNewTitle('');
      await loadNotes();
      setActive({ id: created.id, fields: { key: created.id }, body: '' });
      setEditorBody('');
      setDirty(false);
      notify('已新建笔记', 'success');
    } catch (e) {
      logger.error('[knowledge] createKnowledgeNote failed:', e);
      notify(`新建失败：${e}`, 'error');
    }
  };

  /** 保存：取编辑器 Markdown → 拼回 frontmatter（保留 key）→ 写回 .md（真值）。 */
  const handleSave = async () => {
    if (!active) return;
    setSaving(true);
    try {
      // 直接从 CodeMirror 视图取当前 Markdown 源码（单一真源）
      const md = viewRef.current
        ? viewRef.current.state.doc.toString()
        : editorBody;
      const full = buildNoteBody(md, active.fields);
      await updateKnowledgeNote(active.id, full);
      setDirty(false);
      notify('已保存', 'success');
      // 刷新列表项的预览（文件名/标题可能随正文首行变化）
      await loadNotes();
    } catch (e) {
      logger.error('[knowledge] updateKnowledgeNote failed:', e);
      notify(`保存失败：${e}`, 'error');
    }
    setSaving(false);
  };

  /** 删除：二次确认后调用 delete。 */
  const handleDelete = async () => {
    if (!active) return;
    const ok = await confirm({
      title: '删除笔记',
      message: `确定删除「${active.fields['title'] || active.id}」吗？此操作不可撤销（磁盘 .md 会被删除）。`,
      danger: true,
      confirmLabel: '删除',
    });
    if (!ok) return;
    try {
      await deleteKnowledgeNote(active.id);
      setActive(null);
      setEditorBody('');
      await loadNotes();
      notify('已删除', 'success');
    } catch (e) {
      logger.error('[knowledge] deleteKnowledgeNote failed:', e);
      notify(`删除失败：${e}`, 'error');
    }
  };

  /** 重建索引。 */
  const handleRebuild = async () => {
    try {
      const report = await rebuildKnowledgeIndex();
      setRebuildReport(`重建完成：新增 ${report.added}，移除 ${report.removed}`);
      await loadNotes();
      notify('索引已重建', 'success');
    } catch (e) {
      logger.error('[knowledge] rebuildKnowledgeIndex failed:', e);
      setRebuildReport(`重建失败：${e}`);
      notify(`重建失败：${e}`, 'error');
    }
  };

  // 列表数据：搜索态用 searchHits，否则用全量 notes
  const listItems = useMemo(() => {
    if (searchHits) {
      return searchHits.map<KnowledgeNoteListItem>((h) => ({
        id: h.id,
        filename: h.filename,
        preview: h.snippet.replace(/[\x01\x02]/g, ''),
        tags: [],
        updatedAt: h.updatedAt,
      }));
    }
    return notes;
  }, [searchHits, notes]);

  const isSearching = searchHits !== null;

  return (
    <section className="module-view active">
      <div className="kb3-shell">
        {/* 左侧：搜索 + 列表 */}
        <aside className="kb3-sidebar">
          <div className="kb3-sidebar-header">
            <input
              className="kb3-search"
              placeholder="搜索知识笔记…"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => e.key === 'Enter' && runSearch()}
            />
            <button className="btn btn-secondary btn-sm" onClick={runSearch} disabled={searching}>
              {searching ? '搜索中…' : '搜索'}
            </button>
          </div>
          <div className="kb3-sidebar-actions">
            {!creating ? (
              <button className="btn btn-primary btn-sm" onClick={() => { setCreating(true); setNewTitle(''); }}>
                ＋ 新建笔记
              </button>
            ) : (
              <div className="kb3-create-form">
                <input
                  autoFocus
                  className="kb3-search"
                  placeholder="输入标题…"
                  value={newTitle}
                  onChange={(e) => setNewTitle(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') handleCreate();
                    if (e.key === 'Escape') setCreating(false);
                  }}
                />
                <div className="kb3-create-actions">
                  <button className="btn btn-primary btn-sm" onClick={handleCreate}>确认</button>
                  <button className="btn btn-secondary btn-sm" onClick={() => setCreating(false)}>取消</button>
                </div>
              </div>
            )}
            <button className="btn btn-secondary btn-sm" onClick={handleRebuild}>重建索引</button>
          </div>

          {rebuildReport && <div className="kb3-rebuild">{rebuildReport}</div>}

          <div className="kb3-list">
            {loadingList && !isSearching && <div className="kb3-list-empty">加载中…</div>}
            {!loadingList && !isSearching && notes.length === 0 && (
              <div className="kb3-list-empty">
                还没有知识笔记。<br />点击「＋ 新建笔记」开始记录。
              </div>
            )}
            {isSearching && listItems.length === 0 && (
              <div className="kb3-list-empty">未找到匹配内容，可尝试更换关键词或「重建索引」。</div>
            )}
            {listItems.map((item) => (
              <div
                key={item.id}
                className={`kb3-list-item${active?.id === item.id ? ' active' : ''}`}
                onClick={() => selectNote(item.id)}
              >
                <div className="kb3-list-title">{item.filename}</div>
                {item.preview && <div className="kb3-list-preview">{item.preview}</div>}
                {item.tags.length > 0 && (
                  <div className="kb3-list-tags">
                    {item.tags.map((t) => (
                      <span key={t} className="kb3-tag">#{t}</span>
                    ))}
                  </div>
                )}
              </div>
            ))}
          </div>
        </aside>

        {/* 右侧：编辑器 */}
        <main className="kb3-editor-pane">
          {!active ? (
            <div className="kb3-empty">
              <div className="kb3-empty-icon">📝</div>
              <div className="kb3-empty-title">选择左侧笔记开始编辑</div>
              <div className="kb3-empty-hint">或点击「＋ 新建笔记」创建一篇</div>
            </div>
          ) : loadingNote ? (
            <div className="kb3-empty">加载中…</div>
          ) : (
            <>
              <div className="kb3-toolbar">
                <button
                  className="btn btn-icon"
                  title="加粗"
                  onClick={() => insertMd('**', '**')}
                >B</button>
                <button
                  className="btn btn-icon"
                  title="斜体"
                  onClick={() => insertMd('*', '*')}
                ><i>I</i></button>
                <button
                  className="btn btn-icon"
                  title="标题 1"
                  onClick={() => insertMd('# ')}
                >H1</button>
                <button
                  className="btn btn-icon"
                  title="标题 2"
                  onClick={() => insertMd('## ')}
                >H2</button>
                <button
                  className="btn btn-icon"
                  title="标题 3"
                  onClick={() => insertMd('### ')}
                >H3</button>
                <button
                  className="btn btn-icon"
                  title="无序列表"
                  onClick={() => insertMd('- ')}
                >• 列表</button>
                <button
                  className="btn btn-icon"
                  title="有序列表"
                  onClick={() => insertMd('1. ')}
                >1. 列表</button>
                <button
                  className="btn btn-icon"
                  title="引用"
                  onClick={() => insertMd('> ')}
                >❝ 引用</button>
                <button
                  className="btn btn-icon"
                  title="代码块"
                  onClick={() => insertMd('```\n', '\n```')}
                >{'</> 代码'}</button>

                <div className="kb3-toolbar-spacer" />

                {active.fields['key'] && (
                  <span className="kb3-key" title="内部主键（frontmatter key，不可编辑）">
                    key: {active.fields['key']}
                  </span>
                )}
                <button className="btn btn-secondary btn-sm" onClick={handleDelete}>删除</button>
                <button
                  className="btn btn-primary btn-sm"
                  onClick={handleSave}
                  disabled={saving || !dirty}
                >
                  {saving ? '保存中…' : dirty ? '保存' : '已保存'}
                </button>
              </div>

              <div className="kb3-editor-wrap">
                <div ref={editorRef} className="kb3-editor" />
              </div>
            </>
          )}
        </main>
      </div>

      {dialog}
    </section>
  );
}
