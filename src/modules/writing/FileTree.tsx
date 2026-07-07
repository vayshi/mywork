import { useState } from 'react';
import {
  createDirectory,
  writeTextFile,
  deleteFileOrDir,
  renameFile,
} from '@/services/tauri';
import type { FsEntry } from '@/types';
import { useNotify } from '@/hooks/useNotify';

interface FileTreeProps {
  tree: FsEntry[];
  rootPath: string;
  activeFile: string | null;
  onFileSelect: (path: string, name: string) => void;
  onRefresh: () => void;
}

export default function FileTree({ tree, rootPath, activeFile, onFileSelect, onRefresh }: FileTreeProps) {
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  const [newItemParent, setNewItemParent] = useState<string | null>(null);
  const [newItemName, setNewItemName] = useState('');
  const [newItemIsDir, setNewItemIsDir] = useState(false);
  const [renamingPath, setRenamingPath] = useState<string | null>(null);
  const [renameValue, setRenameValue] = useState('');
  const { notify } = useNotify();

  function toggleCollapse(path: string) {
    setCollapsed((prev) => {
      const next = new Set(prev);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  }

  async function handleCreate() {
    if (!newItemParent || !newItemName.trim()) return;
    const fullPath = `${newItemParent}/${newItemName.trim()}`;
    try {
      if (newItemIsDir) {
        await createDirectory(fullPath);
      } else {
        const finalPath = fullPath.endsWith('.md') ? fullPath : `${fullPath}.md`;
        await writeTextFile(finalPath, `# ${newItemName.trim()}\n\n`);
      }
      setNewItemParent(null);
      setNewItemName('');
      onRefresh();
      notify(newItemIsDir ? '文件夹已创建' : '文件已创建', 'success');
    } catch (e) {
      notify(`创建失败: ${e}`);
    }
  }

  async function handleDelete(path: string) {
    const name = path.split('/').pop() || path;
    if (!confirm(`确定删除「${name}」吗？此操作不可恢复。`)) return;
    try {
      await deleteFileOrDir(path);
      onRefresh();
      notify(`已删除「${name}」`, 'success');
    } catch (e) {
      notify(`删除失败: ${e}`);
    }
  }

  async function handleRename(path: string) {
    if (!renameValue.trim()) return;
    const parts = path.split('/');
    parts.pop();
    parts.push(renameValue.trim());
    const newPath = parts.join('/');
    try {
      await renameFile(path, newPath);
      setRenamingPath(null);
      setRenameValue('');
      onRefresh();
      notify('已重命名', 'success');
    } catch (e) {
      notify(`重命名失败: ${e}`);
    }
  }

  function renderEntry(entry: FsEntry, depth: number): React.ReactNode {
    const isCollapsed = collapsed.has(entry.path);
    const isActive = entry.path === activeFile;
    const indent = depth * 16;

    return (
      <div key={entry.path}>
        <div
          className={`tree-file${isActive ? ' active' : ''}`}
          style={{ paddingLeft: 8 + indent }}
          onClick={() => {
            if (entry.is_dir) {
              toggleCollapse(entry.path);
            } else {
              onFileSelect(entry.path, entry.name);
            }
          }}
          onContextMenu={(e) => {
            e.preventDefault();
            const action = prompt(`操作: rename / delete (${entry.name})`);
            if (action === 'delete') handleDelete(entry.path);
            else if (action === 'rename') {
              setRenamingPath(entry.path);
              setRenameValue(entry.name);
            }
          }}
        >
          <span className="tree-icon">{entry.is_dir ? (isCollapsed ? '📁' : '📂') : '📄'}</span>
          <span className="tree-name">{entry.name}</span>
        </div>

        {entry.is_dir && !isCollapsed && entry.children.map((child) => renderEntry(child, depth + 1))}
      </div>
    );
  }

  return (
    <div className="file-tree-panel">
      <div className="file-tree-header">
        <span className="file-tree-title">文件浏览器</span>
        <div className="file-tree-actions">
          <button className="btn-icon-sm" onClick={onRefresh} title="刷新">🔄</button>
          <button className="btn-icon-sm" onClick={() => setNewItemParent(rootPath)} title="新建">+</button>
        </div>
      </div>

      {/* New item form */}
      {newItemParent && (
        <div className="tree-new-form">
          <input
            className="inline-input small"
            placeholder={newItemIsDir ? '文件夹名' : '文件名'}
            value={newItemName}
            onChange={(e) => setNewItemName(e.target.value)}
            onKeyDown={(e) => e.key === 'Enter' && handleCreate()}
            autoFocus
          />
          <div className="tree-new-options">
            <label>
              <input type="checkbox" checked={newItemIsDir} onChange={() => setNewItemIsDir(!newItemIsDir)} />
              文件夹
            </label>
            <button className="btn btn-primary btn-xs" onClick={handleCreate}>确定</button>
            <button className="btn btn-secondary btn-xs" onClick={() => setNewItemParent(null)}>取消</button>
          </div>
        </div>
      )}

      {/* Rename form */}
      {renamingPath && (
        <div className="tree-new-form">
          <input
            className="inline-input small"
            value={renameValue}
            onChange={(e) => setRenameValue(e.target.value)}
            onKeyDown={(e) => e.key === 'Enter' && handleRename(renamingPath)}
            autoFocus
          />
          <div className="tree-new-options">
            <button className="btn btn-primary btn-xs" onClick={() => handleRename(renamingPath)}>重命名</button>
            <button className="btn btn-secondary btn-xs" onClick={() => setRenamingPath(null)}>取消</button>
          </div>
        </div>
      )}

      {/* Tree */}
      <div className="file-tree-scroll">
        {tree.length === 0 ? (
          <div className="tree-empty">空目录</div>
        ) : (
          tree.map((entry) => renderEntry(entry, 0))
        )}
      </div>
    </div>
  );
}
