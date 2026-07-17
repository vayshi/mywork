import { useRef, useEffect, useCallback } from 'react';
import { EditorView, basicSetup } from 'codemirror';
import { markdown, markdownLanguage } from '@codemirror/lang-markdown';
import { EditorState } from '@codemirror/state';
import { keymap } from '@codemirror/view';
import { defaultKeymap, history, historyKeymap } from '@codemirror/commands';
import { readTextFile } from '@/services/tauri';
import { logger } from '@/utils/logger';

/** CodeMirror 共享主题：匹配项目 CSS 变量 */
export const editorTheme = EditorView.theme(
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

/** 向编辑器插入 Markdown 格式（加粗/斜体/标题等），操作当前选区 */
export function insertMarkdown(view: EditorView | null, before: string, after = '') {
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

export interface UseCodeMirrorResult {
  editorRef: React.RefObject<HTMLDivElement | null>;
  viewRef: React.RefObject<EditorView | null>;
  /** 插入 Markdown 格式 */
  insertMd: (before: string, after?: string) => void;
}

/**
 * CodeMirror 编辑器 Hook：加载文件、初始化编辑器、提供插入工具。
 * 调用方通过 onContentChange 接收内容变更，自行处理保存逻辑。
 * @param filePath 文件路径（null 时不初始化编辑器）
 * @param onContentChange 内容变更回调（内容变化时调用）
 */
export function useCodeMirror(
  filePath: string | null,
  onContentChange?: (content: string) => void,
): UseCodeMirrorResult {
  const editorRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  // 用 ref 存储最新回调，避免回调变化导致编辑器重建
  const onContentChangeRef = useRef(onContentChange);
  onContentChangeRef.current = onContentChange;

  useEffect(() => {
    if (!filePath || !editorRef.current) return;

    let cancelled = false;
    // 销毁前一个编辑器实例
    if (viewRef.current) {
      viewRef.current.destroy();
      viewRef.current = null;
    }

    async function init() {
      let text = '';
      try {
        text = await readTextFile(filePath!);
      } catch (e) {
        logger.warn('[useCodeMirror] file read failed:', filePath, e);
        text = '';
      }
      if (cancelled) return;

      const updateListener = EditorView.updateListener.of((update) => {
        if (update.docChanged) {
          const newContent = update.state.doc.toString();
          onContentChangeRef.current?.(newContent);
        }
      });

      const state = EditorState.create({
        doc: text,
        extensions: [
          basicSetup,
          markdown({ base: markdownLanguage }),
          keymap.of([...defaultKeymap, ...historyKeymap]),
          editorTheme,
          updateListener,
          history(),
          EditorView.lineWrapping,
        ],
      });
      const view = new EditorView({ state, parent: editorRef.current! });
      if (!cancelled) {
        viewRef.current = view;
      } else {
        view.destroy();
      }
    }

    init();

    // 卸载或 filePath 变化时：取消异步初始化并销毁编辑器实例，避免内存泄漏
    return () => {
      cancelled = true;
      if (viewRef.current) {
        viewRef.current.destroy();
        viewRef.current = null;
      }
    };
  }, [filePath]);

  const insertMd = useCallback((before: string, after = '') => {
    insertMarkdown(viewRef.current, before, after);
  }, []);

  return { editorRef, viewRef, insertMd };
}
