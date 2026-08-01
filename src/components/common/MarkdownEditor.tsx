import { useState, useRef, useEffect, useCallback, type ReactNode } from 'react';
import { useUnifiedCodeMirror } from '@/hooks/useCodeMirror';
import { renderMarkdownToHtml } from '@/utils/markdownPreview';
import { useNotify } from '@/hooks/useNotify';
import { logger } from '@/utils/logger';
import './MarkdownEditor.css';

/** 工具栏按钮类型；顺序即展示顺序。 */
export type ToolbarItem =
  | 'bold'
  | 'italic'
  | 'heading'
  | 'h1'
  | 'h2'
  | 'h3'
  | 'link'
  | 'ulist'
  | 'olist'
  | 'quote'
  | 'code';

const DEFAULT_TOOLBAR: ToolbarItem[] = ['bold', 'italic', 'heading', 'link', 'ulist', 'quote', 'code'];

export interface MarkdownEditorProps {
  /** 文件模式：提供则从磁盘读取并写入该路径。 */
  filePath?: string | null;
  /** 内容模式：初始文档内容。 */
  content?: string;
  /** 内容模式：重置触发器（变化时覆盖整篇为最新 content）。 */
  contentKey?: string | number | null;
  /** 父组件内容变更通知（用户编辑时）。 */
  onContentChange?: (content: string) => void;
  /** 保存回调（manual 模式由保存按钮触发；auto 模式防抖触发）。 */
  onSave?: (content: string) => void | Promise<void>;
  /** 保存模式：'manual' 显示保存按钮；'auto' 防抖自动保存。默认 'manual'。 */
  saveMode?: 'manual' | 'auto';
  /** 自动保存防抖毫秒，默认 1500。 */
  autoSaveDelay?: number;
  /** 工具栏按钮（顺序即展示顺序）。 */
  toolbar?: ToolbarItem[];
  /** 是否启用预览切换，默认 false。 */
  enablePreview?: boolean;
  /** 工具栏右侧自定义插槽（如文件名、key 芯片、删除按钮等模块专属控件）。 */
  headerSlot?: ReactNode;
}

/** 统计字数（剔除 Markdown 语法符号）。 */
function countWords(text: string): number {
  return text
    .replace(/[#*_`>\[\]()\-|]/g, ' ')
    .split(/\s+/)
    .filter((w) => w.length > 0).length;
}

export default function MarkdownEditor({
  filePath,
  content = '',
  contentKey = null,
  onContentChange,
  onSave,
  saveMode = 'manual',
  autoSaveDelay = 1500,
  toolbar = DEFAULT_TOOLBAR,
  enablePreview = false,
  headerSlot,
}: MarkdownEditorProps) {
  const { notify } = useNotify();
  const { editorRef, viewRef, insertMd } = useUnifiedCodeMirror({
    filePath,
    content,
    contentKey,
    onContentChange: handleContentChange,
  });

  const [dirty, setDirty] = useState(false);
  const [wordCount, setWordCount] = useState(0);
  const [showPreview, setShowPreview] = useState(false);
  const [previewHtml, setPreviewHtml] = useState('');
  const [justSaved, setJustSaved] = useState(false);

  const saveTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const savedTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const dirtyRef = useRef(false);
  const saveFnRef = useRef(onSave);
  saveFnRef.current = onSave;

  /** 取当前文档内容（单一真源来自 CodeMirror）。 */
  const getCurrent = useCallback(
    () => (viewRef.current ? viewRef.current.state.doc.toString() : ''),
    [viewRef],
  );

  /** 执行保存：写盘/提交 + 清脏标记 + 自动模式显示「已保存」。 */
  const performSave = useCallback(async () => {
    const text = getCurrent();
    try {
      await saveFnRef.current?.(text);
      dirtyRef.current = false;
      setDirty(false);
      if (saveMode === 'auto') {
        setJustSaved(true);
        if (savedTimer.current) clearTimeout(savedTimer.current);
        savedTimer.current = setTimeout(() => setJustSaved(false), 2500);
      }
    } catch (e) {
      logger.error('[MarkdownEditor] save failed:', e);
      notify('保存失败', 'error');
    }
  }, [getCurrent, saveMode, notify]);

  /** 内容变更：标记脏 + 字数统计 + 自动模式防抖保存。 */
  function handleContentChange(text: string) {
    onContentChange?.(text);
    if (!dirtyRef.current) {
      dirtyRef.current = true;
      setDirty(true);
    }
    setWordCount(countWords(text));
    if (saveMode === 'auto') {
      if (saveTimer.current) clearTimeout(saveTimer.current);
      saveTimer.current = setTimeout(() => {
        void performSave();
      }, autoSaveDelay);
    }
  }

  // 卸载清理定时器，避免 setState on unmounted
  useEffect(() => {
    return () => {
      if (saveTimer.current) clearTimeout(saveTimer.current);
      if (savedTimer.current) clearTimeout(savedTimer.current);
    };
  }, []);

  /** 链接：用选区文本包裹为 [text](url)。 */
  const handleLink = useCallback(() => {
    const view = viewRef.current;
    if (!view) return;
    const { from, to } = view.state.selection.main;
    const selected = view.state.sliceDoc(from, to);
    const linkText = selected || '链接文本';
    view.dispatch({
      changes: { from, to, insert: `[${linkText}](url)` },
      selection: { anchor: from + 1 },
    });
    view.focus();
  }, [viewRef]);

  const togglePreview = useCallback(() => {
    if (!showPreview) {
      setPreviewHtml(renderMarkdownToHtml(getCurrent()));
    }
    setShowPreview((p) => !p);
  }, [showPreview, getCurrent]);

  const renderToolbarButton = (item: ToolbarItem) => {
    switch (item) {
      case 'bold':
        return <button key="bold" title="加粗 (Ctrl+B)" onClick={() => insertMd('**', '**')}><b>B</b></button>;
      case 'italic':
        return <button key="italic" title="斜体 (Ctrl+I)" onClick={() => insertMd('*', '*')}><i>I</i></button>;
      case 'heading':
        return <button key="heading" title="标题" onClick={() => insertMd('## ')}>H</button>;
      case 'h1':
        return <button key="h1" title="标题 1" onClick={() => insertMd('# ')}>H1</button>;
      case 'h2':
        return <button key="h2" title="标题 2" onClick={() => insertMd('## ')}>H2</button>;
      case 'h3':
        return <button key="h3" title="标题 3" onClick={() => insertMd('### ')}>H3</button>;
      case 'link':
        return <button key="link" title="链接 (Ctrl+K)" onClick={handleLink}>🔗</button>;
      case 'ulist':
        return <button key="ulist" title="无序列表" onClick={() => insertMd('- ')}>• 列表</button>;
      case 'olist':
        return <button key="olist" title="有序列表" onClick={() => insertMd('1. ')}>1. 列表</button>;
      case 'quote':
        return <button key="quote" title="引用" onClick={() => insertMd('> ')}>❝ 引用</button>;
      case 'code':
        return <button key="code" title="代码块" onClick={() => insertMd('```\n', '\n```')}>{'</> 代码'}</button>;
      default:
        return null;
    }
  };

  return (
    <div className="md-editor">
      <div className="md-toolbar">
        {toolbar.map(renderToolbarButton)}

        <div className="md-spacer" />

        {enablePreview && (
          <button
            className={showPreview ? 'active' : ''}
            title={showPreview ? '编辑模式' : '预览模式'}
            onClick={togglePreview}
          >
            {showPreview ? '✏️' : '👁'}
          </button>
        )}

        <span className="md-status">字数: {wordCount}</span>

        {headerSlot}

        {saveMode === 'manual' ? (
          <button
            className="btn btn-primary btn-sm"
            onClick={() => void performSave()}
            disabled={!dirty}
          >
            {dirty ? '保存' : '已保存'}
          </button>
        ) : (
          <span className={`md-status${dirty ? ' unsaved' : justSaved ? ' saved' : ''}`}>
            {dirty ? '未保存' : justSaved ? '✓ 已保存' : '已自动保存'}
          </span>
        )}
      </div>

      <div className="md-body">
        {showPreview ? (
          <div className="md-preview" dangerouslySetInnerHTML={{ __html: previewHtml }} />
        ) : (
          <div className="md-cm" ref={editorRef} />
        )}
      </div>
    </div>
  );
}
