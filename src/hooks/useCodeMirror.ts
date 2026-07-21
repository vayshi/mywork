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
 * 内容驱动的 CodeMirror 核心 Hook（与文件加载解耦）。
 *
 * 适用于「内容由父组件通过 IPC / 状态注入」的场景（如知识库笔记），
 * 与按文件路径读盘的 `useCodeMirror` 互为补充。
 *
 * 生命周期：
 * - 挂载时以 `initialContent` 初始化一次编辑器；
 * - 之后内容变更通过返回的 `setContent` 显式写入（覆盖整篇）；
 * - 编辑器内每次改动经 `onContentChange` 上报（父组件据此标记 dirty）。
 */
export function useCodeMirrorEditor(options: {
  /** 初始文档内容（仅挂载时使用一次）。 */
  initialContent?: string;
  /** 编辑器内容变更回调。 */
  onContentChange?: (content: string) => void;
}): UseCodeMirrorResult & { setContent: (content: string) => void } {
  const { initialContent = '', onContentChange } = options;
  const editorRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const onContentChangeRef = useRef(onContentChange);
  onContentChangeRef.current = onContentChange;

  useEffect(() => {
    if (!editorRef.current) return;
    if (viewRef.current) {
      viewRef.current.destroy();
      viewRef.current = null;
    }

    const updateListener = EditorView.updateListener.of((update) => {
      if (update.docChanged) {
        onContentChangeRef.current?.(update.state.doc.toString());
      }
    });

    const state = EditorState.create({
      doc: initialContent,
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
    const view = new EditorView({ state, parent: editorRef.current });
    viewRef.current = view;

    return () => {
      view.destroy();
      if (viewRef.current === view) viewRef.current = null;
    };
    // 仅在挂载时初始化一次；initialContent 变化不应重建编辑器
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  /** 覆盖整篇文档内容（不触发 onContentChange 之外的状态重置由父组件负责）。 */
  const setContent = useCallback((content: string) => {
    const view = viewRef.current;
    if (!view) return;
    view.dispatch({
      changes: { from: 0, to: view.state.doc.length, insert: content },
    });
  }, []);

  const insertMd = useCallback((before: string, after = '') => {
    insertMarkdown(viewRef.current, before, after);
  }, []);

  return { editorRef, viewRef, insertMd, setContent };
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
