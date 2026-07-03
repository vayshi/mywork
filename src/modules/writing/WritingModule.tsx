import { useState, useEffect, useCallback } from 'react';
import { getSetting, readDirectoryTree } from '@/services/tauri';
import type { FsEntry } from '@/types';
import FileTree from './FileTree';
import EditorPane from './EditorPane';
import './writing.css';

export default function WritingModule() {
  const [rootPath, setRootPath] = useState('');
  const [tree, setTree] = useState<FsEntry[]>([]);
  const [activeFile, setActiveFile] = useState<string | null>(null);
  const [activeFileName, setActiveFileName] = useState('');

  useEffect(() => {
    loadWorkspace();
  }, []);

  async function loadWorkspace() {
    try {
      const root = await getSetting('workspace_root').catch(() => '');
      const dir = root || '.';
      setRootPath(dir);
      const t = await readDirectoryTree(dir, 4);
      setTree(t);
    } catch {
      // Fallback: empty tree
    }
  }

  const handleFileSelect = useCallback((path: string, name: string) => {
    setActiveFile(path);
    setActiveFileName(name);
  }, []);

  const handleRefreshTree = useCallback(async () => {
    if (rootPath) {
      const t = await readDirectoryTree(rootPath, 4).catch(() => []);
      setTree(t);
    }
  }, [rootPath]);

  return (
    <section className="module-view active">
      <div className="writing-split-view">
        {/* Left: File Tree */}
        <FileTree
          tree={tree}
          rootPath={rootPath}
          activeFile={activeFile}
          onFileSelect={handleFileSelect}
          onRefresh={handleRefreshTree}
        />

        {/* Right: Editor */}
        <EditorPane
          filePath={activeFile}
          fileName={activeFileName}
        />
      </div>
    </section>
  );
}
