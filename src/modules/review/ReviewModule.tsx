import { useState, useEffect, useCallback, useRef } from 'react';
import { getSetting, readDirectoryTree, writeTextFile } from '@/services/tauri';
import { generateDailyReview } from '@/services/tauri';
import type { FsEntry } from '@/types';
import { useCodeMirror } from '@/hooks/useCodeMirror';
import { useNotify } from '@/hooks/useNotify';
import './review.css';

/** 自动保存状态指示器：给写作一个「是否被记住」的确定感。 */
function SaveStatus({ state }: { state: 'idle' | 'saving' | 'saved' }) {
  if (state === 'saving') {
    return (
      <span className="save-status saving">
        <span className="save-spinner" aria-hidden="true" />
        保存中…
      </span>
    );
  }
  if (state === 'saved') {
    return <span className="save-status saved">✓ 已保存</span>;
  }
  return <span className="save-status idle">自动保存开启</span>;
}

export default function ReviewModule() {
  const [reviewRoot, setReviewRoot] = useState('');
  const [tree, setTree] = useState<FsEntry[]>([]);
  const [activeFile, setActiveFile] = useState<string | null>(null);
  const [generating, setGenerating] = useState(false);
  const [saveState, setSaveState] = useState<'idle' | 'saving' | 'saved'>('idle');
  const saveTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const savedClearRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const { notify } = useNotify();

  useEffect(() => {
    initWorkspace();
  }, []);

  /** 内容变更时触发防抖保存：1.5s 内无新输入则写入文件 */
  const handleContentChange = useCallback(
    (content: string) => {
      setSaveState('saving');
      if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
      saveTimerRef.current = setTimeout(async () => {
        if (!activeFile) {
          setSaveState('idle');
          return;
        }
        try {
          await writeTextFile(activeFile, content);
          setSaveState('saved');
          if (savedClearRef.current) clearTimeout(savedClearRef.current);
          savedClearRef.current = setTimeout(() => setSaveState('idle'), 2500);
        } catch {
          notify('自动保存失败');
          setSaveState('idle');
        }
      }, 1500);
    },
    [activeFile, notify],
  );

  // 共享 CodeMirror Hook：加载文件、初始化编辑器、内容变更回调
  const { editorRef, insertMd } = useCodeMirror(activeFile, handleContentChange);

  useEffect(() => {
    return () => {
      if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
      if (savedClearRef.current) clearTimeout(savedClearRef.current);
    };
  }, []);

  /** 初始化工作区：读取 review_root 设置并加载目录树 */
  async function initWorkspace() {
    try {
      const root = await getSetting('review_root').catch(() => '');
      const dir = root || './reviews';
      setReviewRoot(dir);
      const t = await readDirectoryTree(dir, 3).catch(() => []);
      setTree(t);
    } catch {
      /* ignore */
    }
  }

  async function handleFileSelect(path: string) {
    setActiveFile(path);
  }

  /** 生成今日复盘模板并刷新目录树 */
  async function handleGenerate() {
    setGenerating(true);
    try {
      const path = await generateDailyReview(reviewRoot);
      setActiveFile(path);
      const t = await readDirectoryTree(reviewRoot, 3).catch(() => []);
      setTree(t);
      notify('复盘模板已生成', 'success');
    } catch (e) {
      notify(`生成失败: ${e}`);
    }
    setGenerating(false);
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
              <div className="review-tree-empty">
                <span className="review-empty-emoji">📝</span>
                <p className="review-empty-title">还没有复盘记录</p>
                <p className="review-empty-hint">点击上方「生成今日模板」，开始记录你的一天</p>
              </div>
            ) : (
              renderTree(tree)
            )}
          </div>
        </div>

        {/* Right: Editor */}
        <div className="review-editor">
          {activeFile ? (
            <div className="review-toolbar">
              <button title="Bold" onClick={() => insertMd('**', '**')}><b>B</b></button>
              <button title="Italic" onClick={() => insertMd('*', '*')}><i>I</i></button>
              <button title="Heading" onClick={() => insertMd('## ')}>H</button>
              <button title="Link" onClick={() => insertMd('[', '](url)')}>🔗</button>
              <div style={{ flex: 1 }} />
              <SaveStatus state={saveState} />
              <span className="review-file-name">{activeFile.split('/').pop()}</span>
            </div>
          ) : (
            <div className="review-welcome">
              <h3>每日复盘</h3>
              <p>点击「生成今日模板」开始，或从左侧选择历史记录</p>
            </div>
          )}
          {activeFile && (
            <div className="review-cm-container" ref={editorRef} />
          )}
        </div>
      </div>
    </section>
  );
}
