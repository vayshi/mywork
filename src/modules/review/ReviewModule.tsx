import { useState, useEffect, useCallback } from 'react';
import { getSetting, readDirectoryTree, generateDailyReview } from '@/services/tauri';
import type { FsEntry } from '@/types';
import { useNotify } from '@/hooks/useNotify';
import FileTree from '../writing/FileTree';
import EditorPane from '../writing/EditorPane';
// 复盘复用写作室的编辑器与文件树组件，故引入其样式（布局/组件类定义在 writing.css）
import '../writing/writing.css';
import './review.css';

export default function ReviewModule() {
  const [reviewRoot, setReviewRoot] = useState('');
  const [tree, setTree] = useState<FsEntry[]>([]);
  const [activeFile, setActiveFile] = useState<string | null>(null);
  const [activeFileName, setActiveFileName] = useState('');
  const [generating, setGenerating] = useState(false);
  const { notify } = useNotify();

  useEffect(() => {
    initWorkspace();
  }, []);

  /** 读取 review_root 设置并加载目录树（默认 ./reviews） */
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

  /** 刷新目录树 */
  const handleRefresh = useCallback(async () => {
    if (!reviewRoot) return;
    const t = await readDirectoryTree(reviewRoot, 3).catch(() => []);
    setTree(t);
  }, [reviewRoot]);

  const handleFileSelect = useCallback((path: string, name: string) => {
    setActiveFile(path);
    setActiveFileName(name);
  }, []);

  /** 生成今日复盘模板并刷新目录树、自动选中 */
  async function handleGenerate() {
    setGenerating(true);
    try {
      const path = await generateDailyReview(reviewRoot);
      setActiveFile(path);
      setActiveFileName(path.split('/').pop() || path);
      await handleRefresh();
      notify('复盘模板已生成', 'success');
    } catch (e) {
      notify(`生成失败: ${e}`);
    }
    setGenerating(false);
  }

  return (
    <section className="module-view active">
      <div className="writing-split-view">
        <FileTree
          tree={tree}
          rootPath={reviewRoot}
          activeFile={activeFile}
          onFileSelect={handleFileSelect}
          onRefresh={handleRefresh}
          headerActions={
            <button
              className="btn btn-primary btn-sm"
              onClick={handleGenerate}
              disabled={generating}
            >
              {generating ? '生成中…' : '✨ 生成今日模板'}
            </button>
          }
        />
        <EditorPane
          filePath={activeFile}
          fileName={activeFileName}
          emptyTitle="每日复盘"
          emptyHint="点击「生成今日模板」开始，或从左侧选择历史记录"
        />
      </div>
    </section>
  );
}
