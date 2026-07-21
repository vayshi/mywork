import { useState, useEffect, useRef, useCallback } from 'react';
import { readTextFile, writeTextFile } from '@/services/tauri';
import { useNotify } from '@/hooks/useNotify';
// 复用 useCodeMirror Hook，消除编辑器初始化/销毁/扩展配置的重复逻辑
import { useCodeMirror } from '@/hooks/useCodeMirror';
import { logger } from '../../utils/logger';

interface EditorPaneProps {
  filePath: string | null;
  fileName: string;
  /** 无选中文件时的空状态标题，复盘场景可覆盖为「每日复盘」 */
  emptyTitle?: string;
  /** 无选中文件时的空状态提示文案 */
  emptyHint?: string;
}

export default function EditorPane({
  filePath,
  fileName,
  emptyTitle = '写作室',
  emptyHint = '从左侧文件树选择一个文件开始编辑',
}: EditorPaneProps) {
  const [isDirty, setIsDirty] = useState(false);
  const [wordCount, setWordCount] = useState(0);
  const [showPreview, setShowPreview] = useState(false);
  const [previewHtml, setPreviewHtml] = useState('');
  const saveTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const savedTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [justSaved, setJustSaved] = useState(false);
  const { notify } = useNotify();

  // 保持最新 filePath 与内容，供异步保存回调读取
  const filePathRef = useRef(filePath);
  const fileContentRef = useRef('');
  filePathRef.current = filePath;

  /** 统计字数（剔除 Markdown 语法符号） */
  function updateWordCount(text: string) {
    const words = text
      .replace(/[#*_`>\[\]()\-|]/g, ' ')
      .split(/\s+/)
      .filter((w) => w.length > 0).length;
    setWordCount(words);
  }

  // 内容变更回调：更新脏标记/字数 + 防抖自动保存（由 useCodeMirror 在 docChanged 时调用）
  const handleContentChange = useCallback((content: string) => {
    fileContentRef.current = content;
    setIsDirty(true);
    updateWordCount(content);
    // 防抖自动保存
    if (saveTimer.current) clearTimeout(saveTimer.current);
    saveTimer.current = setTimeout(() => {
      const path = filePathRef.current;
      if (!path) return;
      writeTextFile(path, content)
        .then(() => {
          setIsDirty(false);
          setJustSaved(true);
          if (savedTimer.current) clearTimeout(savedTimer.current);
          savedTimer.current = setTimeout(() => setJustSaved(false), 2500);
        })
        .catch((e) => { logger.error('[writing] autoSave failed:', e); notify('自动保存失败'); });
    }, 1500);
  }, [notify]);

  // 复用 useCodeMirror：加载文件、初始化编辑器、销毁旧实例、内容变更回调
  const { editorRef, viewRef, insertMd } = useCodeMirror(filePath, handleContentChange);

  // 文件切换时：取消 pending save、重置脏标记、读取初始内容更新字数
  useEffect(() => {
    if (!filePath) return;
    // 取消上一个文件的 pending save 和 saved 指示器定时器
    if (saveTimer.current) {
      clearTimeout(saveTimer.current);
      saveTimer.current = null;
    }
    if (savedTimer.current) {
      clearTimeout(savedTimer.current);
      savedTimer.current = null;
    }
    setIsDirty(false);
    let cancelled = false;
    readTextFile(filePath)
      .then((text) => {
        if (cancelled) return;
        fileContentRef.current = text;
        updateWordCount(text);
      })
      .catch((e) => {
        if (cancelled) return;
        logger.error('[writing] loadFile failed:', e);
        notify('文件加载失败');
      });
    return () => {
      cancelled = true;
    };
  }, [filePath, notify]);

  // 卸载时清理定时器，避免 setState on unmounted
  useEffect(() => {
    return () => {
      if (saveTimer.current) clearTimeout(saveTimer.current);
      if (savedTimer.current) clearTimeout(savedTimer.current);
    };
  }, []);

  // ── Toolbar actions ──
  function handleBold() { insertMd('**', '**'); }
  function handleItalic() { insertMd('*', '*'); }
  function handleHeading() { insertMd('## '); }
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

  function togglePreview() {
    if (!showPreview) {
      const text = viewRef.current?.state.doc.toString() || '';
      setPreviewHtml(simpleMarkdownToHtml(text));
    }
    setShowPreview(!showPreview);
  }

  /** 将 Markdown 转为 HTML，先对全文做 HTML 实体转义防止 XSS，链接 URL 仅允许安全协议。
   *  逐行处理块级元素（标题/列表/引用/代码块/分割线），剩余非空行包裹 <p>。 */
  function simpleMarkdownToHtml(md: string): string {
    const escapeHtml = (s: string) =>
      s.replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;')
        .replace(/"/g, '&quot;')
        .replace(/'/g, '&#39;');

    /** 校验 URL 协议，只允许 http/https/mailto 及相对路径 */
    const isSafeUrl = (url: string): boolean => {
      const trimmed = url.trim().toLowerCase();
      if (trimmed.startsWith('http:') || trimmed.startsWith('https:') || trimmed.startsWith('mailto:')) return true;
      return !trimmed.includes(':') || trimmed.startsWith('#');
    };

    const escaped = escapeHtml(md);
    const lines = escaped.split('\n');
    const out: string[] = [];
    let inUl = false;
    let inCode = false;
    let codeBuf: string[] = [];

    /** 关闭当前无序列表（如果开着） */
    const closeUl = () => {
      if (inUl) { out.push('</ul>'); inUl = false; }
    };

    for (const raw of lines) {
      const line = raw.replace(/\r$/, '');

      // 代码块围栏
      if (line.startsWith('```')) {
        if (inCode) {
          out.push(`<pre><code>${codeBuf.join('\n')}</code></pre>`);
          codeBuf = [];
          inCode = false;
        } else {
          closeUl();
          inCode = true;
        }
        continue;
      }
      if (inCode) { codeBuf.push(line); continue; }

      // 分割线
      if (/^---+$/.test(line.trim())) { closeUl(); out.push('<hr>'); continue; }

      // 标题
      const h = line.match(/^(#{1,6})\s+(.*)$/);
      if (h) {
        closeUl();
        const level = h[1].length;
        out.push(`<h${level}>${h[2]}</h${level}>`);
        continue;
      }

      // 引用
      if (line.startsWith('&gt; ')) { closeUl(); out.push(`<blockquote><p>${line.slice(5)}</p></blockquote>`); continue; }

      // 无序列表
      if (/^\s*[-*+]\s+/.test(line)) {
        if (!inUl) { out.push('<ul>'); inUl = true; }
        out.push(`<li>${line.replace(/^\s*[-*+]\s+/, '')}</li>`);
        continue;
      }
      closeUl();

      // 空行跳过（段落间距由 CSS 控制）
      if (line.trim() === '') continue;

      // 普通段落
      let processed = line;
      // 粗体
      processed = processed.replace(/\*\*(.+?)\*\*/g, '<strong>$1</strong>');
      // 斜体
      processed = processed.replace(/\*(.+?)\*/g, '<em>$1</em>');
      // 行内代码
      processed = processed.replace(/`(.+?)`/g, '<code>$1</code>');
      // 链接 URL 校验
      processed = processed.replace(/\[(.+?)\]\((.+?)\)/g, (_m, p1, p2) =>
        isSafeUrl(p2) ? `<a href="${p2}">${p1}</a>` : `<a href="#" rel="noopener">${p1}</a>`,
      );
      out.push(`<p>${processed}</p>`);
    }

    closeUl();
    if (inCode && codeBuf.length > 0) {
      out.push(`<pre><code>${codeBuf.join('\n')}</code></pre>`);
    }
    return out.join('\n');
  }

  if (!filePath) {
    return (
      <div className="editor-pane">
        <div className="editor-welcome">
          <h3>{emptyTitle}</h3>
          <p>{emptyHint}</p>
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
        <button
          title={showPreview ? '编辑模式' : '预览模式'}
          onClick={togglePreview}
          className={showPreview ? 'active' : ''}
        >
          {showPreview ? '✏️' : '👁'}
        </button>
        <span className="editor-file-name">{fileName}</span>
        <div style={{ flex: 1 }} />
        {isDirty ? (
          <span className="editor-status unsaved">未保存</span>
        ) : justSaved ? (
          <span className="editor-status saved">✓ 已保存</span>
        ) : (
          <span className="editor-status">已自动保存</span>
        )}
        <span className="editor-status">字数: {wordCount}</span>
      </div>

      {/* Content */}
      <div className="editor-content-area">
        {showPreview ? (
          <div className="editor-preview" dangerouslySetInnerHTML={{ __html: previewHtml }} />
        ) : (
          <div className="editor-cm-container" ref={editorRef} />
        )}
      </div>
    </div>
  );
}
