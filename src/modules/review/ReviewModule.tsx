import { useState, useEffect, useCallback, useRef } from 'react';
import { getSetting, readDirectoryTree, readTextFile, writeTextFile } from '@/services/tauri';
import { generateDailyReview } from '@/services/tauri';
import type { FsEntry } from '@/types';
import { EditorView, basicSetup } from 'codemirror';
import { markdown, markdownLanguage } from '@codemirror/lang-markdown';
import { EditorState } from '@codemirror/state';
import { keymap } from '@codemirror/view';
import { defaultKeymap, history, historyKeymap } from '@codemirror/commands';
import { useNotify } from '@/hooks/useNotify';
import './review.css';

const reviewTheme = EditorView.theme({
  '&': { backgroundColor: 'transparent', color: 'var(--fg)', height: '100%' },
  '.cm-scroller': { fontFamily: "'SF Mono', 'JetBrains Mono', ui-monospace, monospace", fontSize: '14px', lineHeight: '1.6' },
  '.cm-content': { padding: '24px 32px' },
  '.cm-gutters': { display: 'none' },
  '.cm-activeLine': { backgroundColor: 'color-mix(in oklch, var(--fg) 4%, transparent)' },
  '.cm-selectionBackground, .cm-focused .cm-selectionBackground': { backgroundColor: 'var(--accent-soft) !important' },
  '&.cm-focused .cm-cursor': { borderLeftColor: 'var(--accent)' },
});

export default function ReviewModule() {
  const [reviewRoot, setReviewRoot] = useState('');
  const [tree, setTree] = useState<FsEntry[]>([]);
  const [activeFile, setActiveFile] = useState<string | null>(null);
  const [, setEditorState] = useState('');
  const editorContainerRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const [generating, setGenerating] = useState(false);
  const { notify } = useNotify();

  useEffect(() => {
    initWorkspace();
  }, []);

  useEffect(() => {
    if (!editorContainerRef.current || !activeFile) return;

    let cancelled = false;
    if (viewRef.current) viewRef.current.destroy();

    async function init() {
      let text = '';
      try {
        text = await readTextFile(activeFile!);
      } catch { text = ''; }
      if (cancelled) return;

      setEditorState(text);

      const updateListener = EditorView.updateListener.of((update) => {
        if (update.docChanged) {
          const newContent = update.state.doc.toString();
          setEditorState(newContent);
          debounceSave(newContent);
        }
      });

      const state = EditorState.create({
        doc: text,
        extensions: [
          basicSetup,
          markdown({ base: markdownLanguage }),
          keymap.of([...defaultKeymap, ...historyKeymap]),
          reviewTheme,
          updateListener,
          history(),
          EditorView.lineWrapping,
        ],
      });
      const view = new EditorView({ state, parent: editorContainerRef.current! });
      viewRef.current = view;
    }

    init();

    return () => { cancelled = true; };
  }, [activeFile]);

  async function initWorkspace() {
    try {
      const root = await getSetting('review_root').catch(() => '');
      const dir = root || './reviews';
      setReviewRoot(dir);
      const t = await readDirectoryTree(dir, 3).catch(() => []);
      setTree(t);
    } catch { /* ignore */ }
  }

  const debounceSave = useCallback(
    ((content: string) => {
      const debounceTimer = setTimeout(async () => {
        if (activeFile) {
          try { await writeTextFile(activeFile, content); } catch { notify('自动保存失败'); }
        }
      }, 1500);
      return () => clearTimeout(debounceTimer);
    }) as (content: string) => void,
    [activeFile],
  );

  async function handleFileSelect(path: string) {
    setActiveFile(path);
    try {
      const content = await readTextFile(path);
      setEditorState(content);
    } catch { setEditorState(''); }
  }

  async function handleGenerate() {
    setGenerating(true);
    try {
      const path = await generateDailyReview(reviewRoot);
      setActiveFile(path);
      const content = await readTextFile(path);
      setEditorState(content);
      // Refresh tree
      const t = await readDirectoryTree(reviewRoot, 3).catch(() => []);
      setTree(t);
      notify('复盘模板已生成', 'success');
    } catch (e) {
      notify(`生成失败: ${e}`);
    }
    setGenerating(false);
  }

  // ── Toolbar format helpers ──
  function formatInsert(before: string, after = '') {
    const view = viewRef.current;
    if (!view) return;
    const { from, to } = view.state.selection.main;
    const selected = view.state.sliceDoc(from, to);
    view.dispatch({
      changes: { from, to, insert: `${before}${selected}${after}` },
      selection: { anchor: from + before.length },
    });
    view.focus();
  }

  function renderTree(entries: FsEntry[], depth = 0): React.ReactNode {
    return entries.map((entry) => (
      <div key={entry.path}>
        <div
          className={`review-tree-item${entry.path === activeFile ? ' active' : ''}`}
          style={{ paddingLeft: 8 + depth * 16 }}
          onClick={() => !entry.is_dir && handleFileSelect(entry.path)}
        >
          <span>{entry.is_dir ? '📂' : '📄'}</span>
          <span className="review-tree-name">{entry.name}</span>
        </div>
        {entry.is_dir && entry.children.length > 0 && renderTree(entry.children, depth + 1)}
      </div>
    ));
  }

  return (
    <section className="module-view active">
      <div className="review-layout">
        {/* Left: Review file tree */}
        <div className="review-sidebar">
          <div className="review-sidebar-header">
            <span className="review-sidebar-title">复盘记录</span>
            <button
              className="btn btn-primary btn-sm"
              onClick={handleGenerate}
              disabled={generating}
            >
              {generating ? '生成中...' : '✨ 生成今日模板'}
            </button>
          </div>
          <div className="review-tree-scroll">
            {tree.length === 0 ? (
              <div className="review-tree-empty">暂无复盘记录</div>
            ) : (
              renderTree(tree)
            )}
          </div>
        </div>

        {/* Right: Editor */}
        <div className="review-editor">
          {activeFile ? (
            <div className="review-toolbar">
              <button title="Bold" onClick={() => formatInsert('**', '**')}><b>B</b></button>
              <button title="Italic" onClick={() => formatInsert('*', '*')}><i>I</i></button>
              <button title="Heading" onClick={() => formatInsert('## ')}>H</button>
              <button title="Link" onClick={() => formatInsert('[', '](url)')}>🔗</button>
              <div style={{ flex: 1 }} />
              <span className="review-file-name">{activeFile.split('/').pop()}</span>
            </div>
          ) : (
            <div className="review-welcome">
              <h3>每日复盘</h3>
              <p>点击「生成今日模板」开始，或从左侧选择历史记录</p>
            </div>
          )}
          {activeFile && (
            <div className="review-cm-container" ref={editorContainerRef} />
          )}
        </div>
      </div>
    </section>
  );
}
