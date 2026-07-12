import { useState, useEffect, useRef } from 'react';
import { IconSearch } from '@/components/icons';
import { globalSearch } from '@/services/tauri';
import { logger } from '../../utils/logger';

interface SearchResult {
  id: string;
  title: string;
  subtitle: string;
  category: 'project' | 'task' | 'file' | 'skill' | 'command';
  action?: () => void;
}

interface GlobalSearchProps {
  onClose: () => void;
  /** Callback to navigate to a module */
  onNavigate?: (module: string, id?: string) => void;
}

export default function GlobalSearch({ onClose, onNavigate }: GlobalSearchProps) {
  const [query, setQuery] = useState('');
  const [results, setResults] = useState<SearchResult[]>([]);
  const [selectedIdx, setSelectedIdx] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  // Auto-focus
  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  // 搜索逻辑：250ms 防抖 + cancelled 标志防止竞态（U6）
  useEffect(() => {
    if (!query.trim()) {
      // 空查询：展示默认快捷命令
      loadDefaultResults();
      return;
    }
    let cancelled = false;
    const timer = setTimeout(async () => {
      const ql = query.toLowerCase();
      const items: SearchResult[] = [];

      // 本地命令匹配
      const commands = [
        { id: 'cmd-new', title: '新建项目', keywords: ['新建', '项目', 'create', 'new'] },
        { id: 'cmd-task', title: '新建任务', keywords: ['新建', '任务', 'task', 'todo'] },
        { id: 'cmd-note', title: '新建笔记', keywords: ['新建', '笔记', 'note', '写作', 'write'] },
        { id: 'cmd-search', title: '跳转到项目计划', keywords: ['项目', '计划', 'project', 'module'] },
        { id: 'cmd-skill', title: '跳转到 Skill 管理', keywords: ['skill', '技能', 'sop'] },
      ];
      for (const cmd of commands) {
        if (cmd.keywords.some((kw) => kw.includes(ql) || ql.includes(kw))) {
          items.push({
            id: cmd.id,
            title: cmd.title,
            subtitle: '快捷命令',
            category: 'command',
          });
        }
      }

      // 后端搜索（SQLite + filesystem）
      try {
        const hits = await globalSearch(query);
        if (cancelled) return;
        for (const hit of hits) {
          items.push({
            id: `${hit.category}-${hit.id}`,
            title: hit.title,
            subtitle: hit.subtitle,
            category: hit.category as SearchResult['category'],
          });
        }
      } catch (e) {
        // 后端不可用 — 保留本地命令匹配结果
        logger.warn('[search] globalSearch skipped:', e);
      }

      if (!cancelled) {
        setResults(items);
        setSelectedIdx(0);
      }
    }, 250);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, [query]);

  async function loadDefaultResults() {
    const items: SearchResult[] = [
      { id: 'cmd-new', title: '新建项目', subtitle: '快速创建一个新项目', category: 'command', action: () => onNavigate?.('projects') },
      { id: 'cmd-task', title: '新建任务', subtitle: '切换到项目计划添加任务', category: 'command', action: () => onNavigate?.('projects') },
      { id: 'cmd-note', title: '新建笔记', subtitle: '切换到写作室创建新文件', category: 'command', action: () => onNavigate?.('writing') },
    ];
    setResults(items);
    setSelectedIdx(0);
  }

  function handleKeyDown(e: React.KeyboardEvent) {
    if (e.key === 'Escape') {
      onClose();
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      setSelectedIdx((prev) => Math.min(prev + 1, results.length - 1));
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      setSelectedIdx((prev) => Math.max(prev - 1, 0));
    } else if (e.key === 'Enter' && results[selectedIdx]) {
      handleSelect(results[selectedIdx]);
    }
  }

  function handleSelect(result: SearchResult) {
    if (result.category === 'command') {
      // Execute built-in command
      if (result.id === 'cmd-search' || result.id === 'cmd-skill') {
        const moduleMap: Record<string, string> = {
          'cmd-search': 'projects',
          'cmd-skill': 'skills',
        };
        onNavigate?.(moduleMap[result.id] || 'projects');
      }
      // Other commands trigger their action
      result.action?.();
    }
    onClose();
  }

  const categoryLabel: Record<string, string> = {
    project: '项目',
    task: '任务',
    file: '文件',
    skill: 'Skill',
    command: '快捷命令',
  };

  return (
    <div className="global-search-overlay" onClick={onClose}>
      <div className="global-search-modal" onClick={(e) => e.stopPropagation()} role="dialog" aria-modal="true" aria-label="全局搜索">
        <div className="global-search-input-wrapper">
          <IconSearch size={18} />
          <input
            ref={inputRef}
            type="text"
            className="global-search-input"
            placeholder="搜索项目、任务、文件、命令..."
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={handleKeyDown}
          />
          <kbd className="search-kbd">ESC</kbd>
        </div>

        {results.length > 0 && (
          <div className="global-search-results">
            {results.map((item, idx) => (
              <button
                key={item.id}
                className={`global-search-item${idx === selectedIdx ? ' selected' : ''}`}
                onClick={() => handleSelect(item)}
                onMouseEnter={() => setSelectedIdx(idx)}
              >
                <div className="gs-item-main">
                  <span className="gs-item-title">{item.title}</span>
                  <span className="gs-item-subtitle">{item.subtitle}</span>
                </div>
                <span className={`gs-category-tag tag-${item.category}`}>
                  {categoryLabel[item.category]}
                </span>
              </button>
            ))}
          </div>
        )}

        {query.trim() && results.length === 0 && (
          <div className="global-search-empty">
            没有找到匹配「{query}」的结果
          </div>
        )}

        <div className="global-search-footer">
          <span><kbd>↑↓</kbd> 导航</span>
          <span><kbd>Enter</kbd> 选择</span>
          <span><kbd>Esc</kbd> 关闭</span>
        </div>
      </div>
    </div>
  );
}
