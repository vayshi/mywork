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
 * 统一的 CodeMirror 编辑器 Hook，同时支持两种内容来源：
 *
 * - **文件模式**（`filePath` 提供）：挂载时从磁盘读取该文件内容；`filePath`
 *   变化（切换文件）时自动重载。适用于写作室等「任意文件」场景。
 * - **内容模式**（`content` + `contentKey`）：挂载时以 `content` 初始化；
 *   当 `contentKey` 变化（如切换笔记）时，将整篇文档重置为最新 `content`，
 *   且**不触发** `onContentChange`（避免把重置误判为脏编辑）。适用于知识笔记。
 *
 * 编辑器底层配置（扩展、主题）两者完全一致，仅内容来源不同；统一后
 * 知识笔记与写作室共用同一内核，消除重复。
 */
export function useUnifiedCodeMirror(options: {
  /** 文件模式：提供则从磁盘读取并写入该路径（null 时不进入文件模式）。 */
  filePath?: string | null;
  /** 内容模式：初始文档内容（仅在挂载 / contentKey 变化时作为重置目标）。 */
  content?: string;
  /** 内容模式：重置触发器（变化时把文档覆盖为最新 content）。 */
  contentKey?: string | number | null;
  /** 编辑器内容变更回调（用户编辑时调用，重置时不调用）。 */
  onContentChange?: (content: string) => void;
}): UseCodeMirrorResult {
  const { filePath, content = '', contentKey = null, onContentChange } = options;
  const editorRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const onContentChangeRef = useRef(onContentChange);
  onContentChangeRef.current = onContentChange;
  const contentRef = useRef(content);
  contentRef.current = content;
  // 重置文档期间抑制 updateListener，避免误触发 onContentChange → dirty
  const suppressRef = useRef(false);

  const buildState = useCallback(
    (doc: string) =>
      EditorState.create({
        doc,
        extensions: [
          basicSetup,
          markdown({ base: markdownLanguage }),
          keymap.of([...defaultKeymap, ...historyKeymap]),
          editorTheme,
          EditorView.updateListener.of((update) => {
            if (update.docChanged && !suppressRef.current) {
              onContentChangeRef.current?.(update.state.doc.toString());
            }
          }),
          history(),
          EditorView.lineWrapping,
        ],
      }),
    [],
  );

  useEffect(() => {
    if (!editorRef.current) return;
    let cancelled = false;
    // 销毁前一个编辑器实例
    if (viewRef.current) {
      viewRef.current.destroy();
      viewRef.current = null;
    }

    const mount = (doc: string) => {
      if (cancelled || !editorRef.current) return;
      viewRef.current = new EditorView({ state: buildState(doc), parent: editorRef.current });
    };

    if (filePath) {
      // 文件模式：异步读盘后挂载
      (async () => {
        let text = '';
        try {
          text = await readTextFile(filePath);
        } catch (e) {
          logger.warn('[useUnifiedCodeMirror] file read failed:', filePath, e);
          text = '';
        }
        mount(text);
      })();
    } else {
      // 内容模式：直接以初始内容挂载（首次或 contentKey 变化导致的重载）
      mount(contentRef.current);
    }

    return () => {
      cancelled = true;
      if (viewRef.current) {
        viewRef.current.destroy();
        viewRef.current = null;
      }
    };
  }, [filePath, contentKey, buildState]);

  const insertMd = useCallback((before: string, after = '') => {
    insertMarkdown(viewRef.current, before, after);
  }, []);

  return { editorRef, viewRef, insertMd };
}
