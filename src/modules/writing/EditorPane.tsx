import { useState, useEffect, useRef } from 'react';
import { readTextFile, writeTextFile } from '@/services/tauri';
import { EditorView, basicSetup } from 'codemirror';
import { markdown, markdownLanguage } from '@codemirror/lang-markdown';
import { EditorState } from '@codemirror/state';
import { keymap } from '@codemirror/view';
import { defaultKeymap, history, historyKeymap } from '@codemirror/commands';
import type { Notification } from '@/hooks/useNotify';

interface EditorPaneProps {
  filePath: string | null;
  fileName: string;
}

/// Custom theme matching our CSS variables
const personalOsTheme = EditorView.theme(
  {
    '&': {
      backgroundColor: 'transparent',
      color: 'var(--fg)',
      height: '100%',
    },
    '.cm-scroller': {
      fontFamily: `'SF Mono', 'JetBrains Mono', ui-monospace, monospace`,
      fontSize: '14px',
      lineHeight: '1.6',
    },
    '.cm-content': {
      padding: '24px 32px',
    },
    '.cm-gutters': {
      display: 'none',
    },
    '.cm-activeLine': {
      backgroundColor: 'color-mix(in oklch, var(--fg) 4%, transparent)',
    },
    '.cm-selectionBackground, .cm-focused .cm-selectionBackground': {
      backgroundColor: 'var(--accent-soft) !important',
    },
    '&.cm-focused .cm-cursor': {
      borderLeftColor: 'var(--accent)',
    },
  },
  { dark: false },
);

export default function EditorPane({ filePath, fileName }: EditorPaneProps) {
  const editorRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const [content, setContent] = useState('');
  const [isDirty, setIsDirty] = useState(false);
  const [wordCount, setWordCount] = useState(0);
  const saveTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  // Load file → initialize CodeMirror in one data flow
  const filePathRef = useRef(filePath);
  filePathRef.current = filePath;

  useEffect(() => {
    if (!filePath || !editorRef.current) return;

    let cancelled = false;

    async function init() {
      // 1. Load file content
      let text = '';
      try {
        text = await readTextFile(filePath!);
      } catch {
        text = '// Error loading file';
      }
      if (cancelled) return;

      setContent(text);
      updateWordCount(text);

      // 2. Destroy previous editor
      if (viewRef.current) viewRef.current.destroy();

      // 3. Create new CodeMirror view
      const updateListener = EditorView.updateListener.of((update) => {
        if (update.docChanged) {
          const newContent = update.state.doc.toString();
          setContent(newContent);
          setIsDirty(true);
          updateWordCount(newContent);

          if (saveTimer.current) clearTimeout(saveTimer.current);
          saveTimer.current = setTimeout(() => {
            writeTextFile(filePathRef.current!, newContent).catch(() => {});
            setIsDirty(false);
          }, 1500);
        }
      });

      const state = EditorState.create({
        doc: text,
        extensions: [
          basicSetup,
          markdown({ base: markdownLanguage }),
          keymap.of([...defaultKeymap, ...historyKeymap]),
          personalOsTheme,
          updateListener,
          history(),
          EditorView.lineWrapping,
        ],
      });

      const view = new EditorView({ state, parent: editorRef.current! });
      viewRef.current = view;
      setIsDirty(false);
    }

    init();

    return () => {
      cancelled = true;
      if (saveTimer.current) clearTimeout(saveTimer.current);
    };
  }, [filePath]);

  function updateWordCount(text: string) {
    const words = text
      .replace(/[#*_`>\[\]()\-|]/g, ' ')
      .split(/\s+/)
      .filter((w) => w.length > 0).length;
    setWordCount(words);
  }

  // ── Toolbar actions ──
  function insertMarkdown(before: string, after = '') {
    const view = viewRef.current;
    if (!view) return;
    const { from, to } = view.state.selection.main;
    const selected = view.state.sliceDoc(from, to);
    view.dispatch({
      changes: {
        from,
        to,
        insert: `${before}${selected}${after}`,
      },
      selection: { anchor: from + before.length },
    });
    view.focus();
  }

  function handleBold() { insertMarkdown('**', '**'); }
  function handleItalic() { insertMarkdown('*', '*'); }
  function handleHeading() { insertMarkdown('## '); }
  function handleLink() {
    const view = viewRef.current;
    if (!view) return;
    const { from, to } = view.state.selection.main;
    const selected = view.state.sliceDoc(from, to);
    const linkText = selected || '链接文本';
    view.dispatch({
      changes: {
        from,
        to,
        insert: `[${linkText}](url)`,
      },
      selection: { anchor: from + 1 },
    });
    view.focus();
  }

  if (!filePath) {
    return (
      <div className="editor-pane">
        <div className="editor-welcome">
          <h3>写作室</h3>
          <p>从左侧文件树选择一个文件开始编辑</p>
        </div>
      </div>
    );
  }

  return (
    <div className="editor-pane">
      {/* Toolbar */}
      <div className="editor-toolbar">
        <button title="Bold (Ctrl+B)" onClick={handleBold}><b>B</b></button>
        <button title="Italic (Ctrl+I)" onClick={handleItalic}><i>I</i></button>
        <button title="Heading" onClick={handleHeading}>H</button>
        <button title="Link (Ctrl+K)" onClick={handleLink}>🔗</button>
        <div className="editor-toolbar-divider" />
        <span className="editor-file-name">{fileName}</span>
        <div style={{ flex: 1 }} />
        {isDirty && <span className="editor-status unsaved">未保存</span>}
        <span className="editor-status">字数: {wordCount}</span>
      </div>

      {/* CodeMirror Container */}
      <div className="editor-cm-container" ref={editorRef} />
    </div>
  );
}
