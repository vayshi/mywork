import { useEffect, useMemo, useState, createElement, type ReactElement } from 'react';
import { searchKb, rebuildKbIndex, wikiGetIndex, wikiIngestWithStream, readTextFile, writeTextFile, wikiLint, createDirectory, readDirectoryTree } from '@/services/tauri';
import type { KbHit, KbSourceType, WikiIndex, WikiPageInfo, IngestResult } from '@/types';
import { useAppStore } from '@/stores/appStore';
import { useNotify } from '@/hooks/useNotify';

const TYPE_LABEL: Record<KbSourceType, string> = {
  project: '项目',
  task: '任务',
  note: '笔记',
  skill: '技能',
  bookmark: '书签',
  learning: '学习',
  decision: '决策',
  strategy: '战略',
  note_file: '笔记文件',
};

/** snippet 中命中词以 [ … ] 包裹，渲染为高亮 <mark>。 */
function renderSnippet(snippet: string) {
  const parts = snippet.split(/[\[\]]/);
  return parts.map((p, i) =>
    i % 2 === 1 ? <mark key={i}>{p}</mark> : <span key={i}>{p}</span>,
  );
}

/** 轻量 Markdown 渲染：标题 / 粗体斜体 / 列表 / 链接 / 代码块 / 引用 / 分割线。
 *
 * @param md Markdown 原文
 * @param onWikilinkClick wikilink 点击回调，参数为链接目标（去前后空格）
 */
function renderMarkdown(
  md: string,
  onWikilinkClick?: (target: string) => void,
  embedContent?: Map<string, string>,
): ReactElement {
  const lines = md.split('\n');
  const blocks: ReactElement[] = [];
  let inCode = false;
  let codeBuf: string[] = [];
  let inQuote = false;
  let quoteBuf: string[] = [];
  let inUl = false;
  let ulBuf: ReactElement[] = [];
  let key = 0;

  const flushUl = () => {
    if (inUl && ulBuf.length > 0) {
      blocks.push(<ul key={key++}>{ulBuf}</ul>);
      ulBuf = [];
      inUl = false;
    }
  };
  const flushQuote = () => {
    if (inQuote && quoteBuf.length > 0) {
      blocks.push(
        <blockquote key={key++}>
          {quoteBuf.map((q, i) => (
            <p key={i}>{renderInline(q, onWikilinkClick)}</p>
          ))}
        </blockquote>,
      );
      quoteBuf = [];
      inQuote = false;
    }
  };

  for (const raw of lines) {
    const line = raw.replace(/\r$/, '');

    // 代码块
    if (line.startsWith('```')) {
      if (inCode) {
        blocks.push(
          <pre key={key++}>
            <code>{codeBuf.join('\n')}</code>
          </pre>,
        );
        codeBuf = [];
        inCode = false;
      } else {
        flushUl();
        flushQuote();
        inCode = true;
      }
      continue;
    }
    if (inCode) {
      codeBuf.push(line);
      continue;
    }

    // 分割线
    if (/^---+$/.test(line.trim())) {
      flushUl();
      flushQuote();
      blocks.push(<hr key={key++} />);
      continue;
    }

    // Obsidian 嵌入语法 ![[页面名]] 或 ![[页面名#章节]]
    const embedMatch = line.match(/^!\[\[([^\]]+)\]\]\s*$/);
    if (embedMatch) {
      flushUl();
      flushQuote();
      const raw = embedMatch[1].trim();
      const hashIdx = raw.indexOf('#');
      const target = hashIdx >= 0 ? raw.slice(0, hashIdx).trim() : raw;
      const embedKey = target.toLowerCase();
      const embedded = embedContent?.get(embedKey);

      if (embedded) {
        // 有缓存内容 → 渲染嵌入内容
        blocks.push(
          <div key={key++} className="md-embed">
            <div className="md-embed-title">📎 {target}</div>
            <div className="md-embed-body">
              {renderMarkdown(embedded, onWikilinkClick, embedContent)}
            </div>
          </div>,
        );
      } else {
        // 无缓存 → 显示占位符
        blocks.push(
          <div key={key++} className="md-embed md-embed-placeholder">
            <span>📎 嵌入：[[{target}]]</span>
            <span className="md-embed-hint">（内容未加载，可点击打开页面）</span>
          </div>,
        );
      }
      continue;
    }

    // 标题
    const h = line.match(/^(#{1,6})\s+(.*)$/);
    if (h) {
      flushUl();
      flushQuote();
      const level = h[1].length;
      const text = h[2];
      const Tag = `h${level}` as const;
      const slug = text
        .toLowerCase()
        .replace(/[^\w\u4e00-\u9fa5\s-]/g, '')
        .replace(/\s+/g, '-');
      blocks.push(
        createElement(
          Tag,
          { key: key++, id: slug, className: 'md-heading' },
          renderInline(text, onWikilinkClick),
        ),
      );
      continue;
    }

    // 引用
    if (line.startsWith('> ')) {
      flushUl();
      inQuote = true;
      quoteBuf.push(line.slice(2));
      continue;
    } else {
      flushQuote();
    }

    // 无序列表
    if (/^\s*[-*+]\s+/.test(line)) {
      inUl = true;
      const text = line.replace(/^\s*[-*+]\s+/, '');
      ulBuf.push(<li key={ulBuf.length}>{renderInline(text, onWikilinkClick)}</li>);
      continue;
    } else {
      flushUl();
    }

    // 空行
    if (line.trim() === '') {
      flushUl();
      flushQuote();
      blocks.push(<p key={key++}>&nbsp;</p>);
      continue;
    }

    // 普通段落
    blocks.push(<p key={key++}>{renderInline(line, onWikilinkClick)}</p>);
  }

  flushUl();
  flushQuote();
  if (inCode && codeBuf.length > 0) {
    blocks.push(
      <pre key={key++}>
        <code>{codeBuf.join('\n')}</code>
      </pre>,
    );
  }

  return <div className="md-render">{blocks}</div>;
}

/** 行内元素渲染：粗体 / 斜体 / 行内代码 / wikilink / 普通链接。 */
function renderInline(text: string, onWikilinkClick?: (target: string) => void): ReactElement {
  // 依次处理：行内代码 → wikilink → 粗体 → 斜体 → 普通链接
  // 简单起见，用分段渲染
  const parts: (string | ReactElement)[] = [text];
  let id = 0;

  // 行内代码 `xxx`
  const codePattern = /`([^`]+)`/g;
  const parts2: (string | ReactElement)[] = [];
  for (const p of parts) {
    if (typeof p !== 'string') {
      parts2.push(p);
      continue;
    }
    let last = 0;
    let m: RegExpExecArray | null;
    while ((m = codePattern.exec(p)) !== null) {
      if (m.index > last) parts2.push(p.slice(last, m.index));
      parts2.push(<code key={`c-${id++}`}>{m[1]}</code>);
      last = m.index + m[0].length;
    }
    if (last < p.length) parts2.push(p.slice(last));
  }

  // wikilink [[目标]] / [[目标#章节]] / [[目标|显示文本]]（Obsidian 语法）
  const wlPattern = /\[\[([^\]]+)\]\]/g;
  const parts3: (string | ReactElement)[] = [];
  for (const p of parts2) {
    if (typeof p !== 'string') {
      parts3.push(p);
      continue;
    }
    let last = 0;
    let m: RegExpExecArray | null;
    while ((m = wlPattern.exec(p)) !== null) {
      if (m.index > last) parts3.push(p.slice(last, m.index));
      const raw = m[1].trim();
      const pipeIdx = raw.indexOf('|');
      const targetFull = pipeIdx >= 0 ? raw.slice(0, pipeIdx).trim() : raw;
      const display = pipeIdx >= 0 ? raw.slice(pipeIdx + 1).trim() : raw;
      // 拆分页面和章节锚点
      const hashIdx = targetFull.indexOf('#');
      const target = hashIdx >= 0 ? targetFull.slice(0, hashIdx).trim() : targetFull;
      const section = hashIdx >= 0 ? targetFull.slice(hashIdx + 1).trim() : '';
      const fullTarget = section ? `${target}#${section}` : target;
      parts3.push(
        <span
          key={`w-${id++}`}
          className="wikilink"
          onClick={() => onWikilinkClick?.(fullTarget)}
          title={onWikilinkClick ? `跳转到「${fullTarget}」` : fullTarget}
        >
          {display}
        </span>,
      );
      last = m.index + m[0].length;
    }
    if (last < p.length) parts3.push(p.slice(last));
  }

  // 粗体 **xxx**
  const boldPattern = /\*\*([^*]+)\*\*/g;
  const parts4: (string | ReactElement)[] = [];
  for (const p of parts3) {
    if (typeof p !== 'string') {
      parts4.push(p);
      continue;
    }
    let last = 0;
    let m: RegExpExecArray | null;
    while ((m = boldPattern.exec(p)) !== null) {
      if (m.index > last) parts4.push(p.slice(last, m.index));
      parts4.push(<strong key={`b-${id++}`}>{m[1]}</strong>);
      last = m.index + m[0].length;
    }
    if (last < p.length) parts4.push(p.slice(last));
  }

  // 斜体 *xxx*
  const italicPattern = /\*([^*]+)\*/g;
  const parts5: (string | ReactElement)[] = [];
  for (const p of parts4) {
    if (typeof p !== 'string') {
      parts5.push(p);
      continue;
    }
    let last = 0;
    let m: RegExpExecArray | null;
    while ((m = italicPattern.exec(p)) !== null) {
      if (m.index > last) parts5.push(p.slice(last, m.index));
      parts5.push(<em key={`i-${id++}`}>{m[1]}</em>);
      last = m.index + m[0].length;
    }
    if (last < p.length) parts5.push(p.slice(last));
  }

  return <>{parts5}</>;
}

/** 递归渲染目录树节点。 */
function TreeNode({
  node,
  depth,
  onSelect,
  selectedPath,
}: {
  node: WikiPageInfo;
  depth: number;
  onSelect: (node: WikiPageInfo) => void;
  selectedPath: string | null;
}) {
  const [expanded, setExpanded] = useState(depth < 2);
  const isSelected = selectedPath === node.relative_path;

  /** 选中节点变化时，如果当前目录是选中节点的祖先，自动展开。 */
  useEffect(() => {
    if (!node.is_dir || !selectedPath) return;
    if (selectedPath.startsWith(node.relative_path + '/')) {
      setExpanded(true);
    }
  }, [selectedPath, node.is_dir, node.relative_path]);

  if (node.is_dir) {
    return (
      <div className="wiki-tree-dir">
        <div
          className={`wiki-tree-label ${isSelected ? 'selected' : ''}`}
          style={{ paddingLeft: `${depth * 12 + 8}px` }}
          onClick={() => setExpanded(!expanded)}
        >
          <span className="wiki-tree-caret">{expanded ? '▾' : '▸'}</span>
          <span className="wiki-tree-icon">📁</span>
          <span className="wiki-tree-title">{node.title}</span>
        </div>
        {expanded && (
          <div className="wiki-tree-children">
            {node.children.map((child) => (
              <TreeNode
                key={child.relative_path}
                node={child}
                depth={depth + 1}
                onSelect={onSelect}
                selectedPath={selectedPath}
              />
            ))}
          </div>
        )}
      </div>
    );
  }

  return (
    <div
      className={`wiki-tree-file ${isSelected ? 'selected' : ''}`}
      style={{ paddingLeft: `${depth * 12 + 28}px` }}
      onClick={() => onSelect(node)}
    >
      <span className="wiki-tree-icon">📄</span>
      <span className="wiki-tree-title">{node.title}</span>
    </div>
  );
}

/** Wiki 视图：左侧目录树 + 右侧 Markdown 内容 + 顶部工具栏。 */
export default function KnowledgeView() {
  // ── FTS 搜索状态（保留原有功能）──
  const [query, setQuery] = useState('');
  const [hits, setHits] = useState<KbHit[]>([]);
  const [loading, setLoading] = useState(false);
  const [rebuilt, setRebuilt] = useState<number | null>(null);
  const [searched, setSearched] = useState(false);

  // ── Wiki 浏览器状态 ──
  const [wikiIndex, setWikiIndex] = useState<WikiIndex | null>(null);
  const [selectedPage, setSelectedPage] = useState<WikiPageInfo | null>(null);
  const [pageContent, setPageContent] = useState('');
  const [pageLoading, setPageLoading] = useState(false);
  const [wikiError, setWikiError] = useState<string | null>(null);
  // wikilink 指向不存在的页面时，记录目标名供「创建新页面」使用
  const [missingPage, setMissingPage] = useState<string | null>(null);
  // 页面内容缓存：path → content（用于反向链接扫描）
  const [pageContentCache, setPageContentCache] = useState<Map<string, string>>(new Map());
  // 反向链接面板展开状态
  const [backlinksOpen, setBacklinksOpen] = useState(false);
  // 编辑器状态
  const [editing, setEditing] = useState(false);
  const [editContent, setEditContent] = useState('');
  // 待滚动的章节锚点（加载页面后自动滚动）
  const [pendingSection, setPendingSection] = useState<string | null>(null);
  // 健康检查面板
  const [lintOpen, setLintOpen] = useState(false);
  const [lintRunning, setLintRunning] = useState(false);
  const [lintResult, setLintResult] = useState<{
    dead_links: { page: string; target: string }[];
    orphan_pages: string[];
    missing_tags: string[];
    empty_pages: string[];
  } | null>(null);
  // 标签筛选
  const [selectedTag, setSelectedTag] = useState<string | null>(null);
  const [tagsPanelOpen, setTagsPanelOpen] = useState(false);
  // 历史版本
  const [historyOpen, setHistoryOpen] = useState(false);
  const [historyList, setHistoryList] = useState<{ name: string; path: string; time: string }[]>([]);

  // ── Ingest 状态 ──
  const [ingesting, setIngesting] = useState(false);
  const [ingestLog, setIngestLog] = useState<string[]>([]);
  const [ingestResult, setIngestResult] = useState<IngestResult | null>(null);
  // Ingest 输入表单状态（替代 window.prompt）
  const [ingestInputOpen, setIngestInputOpen] = useState(false);
  const [ingestPath, setIngestPath] = useState('');

  const setActiveModule = useAppStore((s) => s.setActiveModule);
  const { notify } = useNotify();

  /** 加载 Wiki 索引。 */
  const loadWikiIndex = async () => {
    setWikiError(null);
    try {
      const idx = await wikiGetIndex();
      setWikiIndex(idx);
    } catch (e) {
      setWikiError(String(e));
      setWikiIndex(null);
    }
  };

  /** 加载选中页面的内容。 */
  const loadPageContent = async (node: WikiPageInfo) => {
    setSelectedPage(node);
    setPageLoading(true);
    setEditing(false);
    try {
      const content = await readTextFile(node.absolute_path);
      setPageContent(content);
      // 写入缓存
      setPageContentCache((prev) => {
        const next = new Map(prev);
        next.set(node.relative_path, content);
        return next;
      });
    } catch {
      setPageContent('（无法加载页面内容）');
    }
    setPageLoading(false);
  };

  /** 页面内容更新后，如果有待滚动的章节锚点，滚动到对应标题。 */
  useEffect(() => {
    if (!pendingSection || !selectedPage || pageLoading) return;
    const slug = pendingSection
      .toLowerCase()
      .replace(/[^\w\u4e00-\u9fa5\s-]/g, '')
      .replace(/\s+/g, '-');
    // 延迟一帧，等 DOM 渲染完成
    const timer = setTimeout(() => {
      const el = document.getElementById(slug);
      if (el) {
        el.scrollIntoView({ behavior: 'smooth', block: 'start' });
      }
      setPendingSection(null);
    }, 50);
    return () => clearTimeout(timer);
  }, [pageContent, pendingSection, selectedPage, pageLoading]);

  /** 保存编辑后的页面内容。 */
  const saveEdit = async () => {
    if (!selectedPage || !wikiIndex) return;
    try {
      // 先备份旧版本到 .history 目录
      if (pageContent && pageContent.trim().length > 0) {
        const historyDir = `${wikiIndex.wiki_root}/.history`;
        try {
          await createDirectory(historyDir);
        } catch {
          // 目录已存在，忽略
        }
        const timestamp = new Date()
          .toISOString()
          .replace(/[:.]/g, '-')
          .replace('T', '_')
          .slice(0, 19);
        const fileName = selectedPage.relative_path.replace(/\//g, '__').replace(/\.md$/, '');
        const backupPath = `${historyDir}/${fileName}_${timestamp}.md`;
        await writeTextFile(backupPath, pageContent);
      }

      await writeTextFile(selectedPage.absolute_path, editContent);
      setPageContent(editContent);
      setPageContentCache((prev) => {
        const next = new Map(prev);
        next.set(selectedPage.relative_path, editContent);
        return next;
      });
      setEditing(false);
      notify('保存成功', 'success');
    } catch (e) {
      notify(`保存失败：${e}`, 'error');
    }
  };

  /** 打开 Ingest 输入表单。 */
  const openIngestInput = () => {
    setIngestPath('');
    setIngestInputOpen(true);
  };

  /** 执行 Ingest：根据表单输入的路径调用 wiki_ingest。 */
  const doIngest = async () => {
    const sourcePath = ingestPath.trim();
    if (!sourcePath) {
      notify('请输入原始资料路径');
      return;
    }

    setIngestInputOpen(false);
    setIngesting(true);
    setIngestLog([]);
    setIngestResult(null);

    try {
      const result = await wikiIngestWithStream(sourcePath, (line) => {
        setIngestLog((prev) => [...prev, line].slice(-200));
      });
      setIngestResult(result);
      await loadWikiIndex();
      notify(`编译完成：新增 ${result.created_pages.length} 个页面`, 'success');
    } catch (e) {
      setIngestLog((prev) => [...prev, `❌ 失败：${e}`]);
      notify(`编译失败：${e}`);
    }
    setIngesting(false);
  };

  // 初始化加载
  useEffect(() => {
    loadWikiIndex();
  }, []);

  const doSearch = async () => {
    if (!query.trim()) return;
    setLoading(true);
    try {
      const r = await searchKb(query.trim());
      setHits(r);
    } catch {
      setHits([]);
    }
    setSearched(true);
    setLoading(false);
  };

  const doRebuild = async () => {
    try {
      const n = await rebuildKbIndex();
      setRebuilt(n);
    } catch {
      setRebuilt(-1);
    }
  };

  const navigate = (hit: KbHit) => {
    if (hit.source_type === 'project' || hit.source_type === 'task') {
      setActiveModule('projects');
    } else if (hit.source_type === 'note') {
      setActiveModule('dashboard');
    } else if (hit.source_type === 'skill') {
      setActiveModule('skills');
    } else if (hit.source_type === 'bookmark') {
      setActiveModule('online-docs');
    } else if (hit.source_type === 'learning' || hit.source_type === 'decision' || hit.source_type === 'strategy') {
      setActiveModule('memory');
    }
  };

  const stats = useMemo(() => {
    if (!wikiIndex) return null;
    return {
      total: wikiIndex.total_pages,
      root: wikiIndex.wiki_root,
    };
  }, [wikiIndex]);

  /** 页面标题 → WikiPageInfo 的扁平映射（用于 wikilink 跳转）。 */
  const pageMap = useMemo(() => {
    const map = new Map<string, WikiPageInfo>();
    if (!wikiIndex) return map;
    const walk = (nodes: WikiPageInfo[]) => {
      for (const node of nodes) {
        if (node.is_dir) {
          walk(node.children);
        } else {
          map.set(node.title.toLowerCase(), node);
        }
      }
    };
    walk(wikiIndex.tree);
    return map;
  }, [wikiIndex]);

  /** 当前页面的反向链接列表（从缓存中扫描）。 */
  const backlinks = useMemo(() => {
    if (!selectedPage || !wikiIndex) return [];
    const results: { page: WikiPageInfo; snippet: string }[] = [];
    const targetTitle = selectedPage.title.toLowerCase();
    for (const [path, content] of pageContentCache) {
      if (path === selectedPage.relative_path) continue;
      const lower = content.toLowerCase();
      const idx = lower.indexOf(`[[${targetTitle}]]`);
      if (idx >= 0) {
        const page = findPageByPath(wikiIndex.tree, path);
        if (page) {
          const start = Math.max(0, idx - 20);
          const end = Math.min(content.length, idx + 40);
          const snippet = (start > 0 ? '…' : '') + content.slice(start, end) + (end < content.length ? '…' : '');
          results.push({ page, snippet });
        }
      }
    }
    return results;
  }, [selectedPage, pageContentCache, wikiIndex]);

  /** 嵌入内容映射：页面标题（小写） → 页面内容（用于 ![[嵌入]] 渲染）。 */
  const embedContent = useMemo(() => {
    const map = new Map<string, string>();
    if (!wikiIndex) return map;
    for (const [path, content] of pageContentCache) {
      const page = findPageByPath(wikiIndex.tree, path);
      if (page) {
        map.set(page.title.toLowerCase(), content);
      }
    }
    return map;
  }, [pageContentCache, wikiIndex]);

  /** 所有标签统计：标签名 → 包含该标签的页面列表。 */
  const tagStats = useMemo(() => {
    const map = new Map<string, WikiPageInfo[]>();
    if (!wikiIndex) return map;
    const tagRegex = /#(\S+)/g;
    for (const [path, content] of pageContentCache) {
      const page = findPageByPath(wikiIndex.tree, path);
      if (!page) continue;
      let m: RegExpExecArray | null;
      while ((m = tagRegex.exec(content)) !== null) {
        const tag = m[1];
        // 排除 Markdown 标题里的 #（比如 ### 标题）
        if (/^#+$/.test(tag)) continue;
        if (!map.has(tag)) map.set(tag, []);
        const list = map.get(tag)!;
        if (!list.find((p) => p.relative_path === page.relative_path)) {
          list.push(page);
        }
      }
    }
    return map;
  }, [pageContentCache, wikiIndex]);

  /** 按选中标签筛选后的目录树（保留原目录层级，但只显示匹配的页面）。 */
  const filteredTree = useMemo((): WikiPageInfo[] => {
    if (!wikiIndex || !selectedTag) return wikiIndex?.tree ?? [];
    const filter = (nodes: WikiPageInfo[]): WikiPageInfo[] => {
      const result: WikiPageInfo[] = [];
      for (const node of nodes) {
        if (node.is_dir) {
          const filtered = filter(node.children);
          if (filtered.length > 0) {
            result.push({ ...node, children: filtered });
          }
        } else {
          const content = pageContentCache.get(node.relative_path);
          if (content && content.includes(`#${selectedTag}`)) {
            result.push(node);
          }
        }
      }
      return result;
    };
    return filter(wikiIndex.tree);
  }, [wikiIndex, selectedTag, pageContentCache]);

  /** 扫描所有页面内容（用于完整反向链接）。 */
  const scanAllPages = async () => {
    if (!wikiIndex) return;
    notify('正在扫描所有页面，可能需要一点时间…', 'info');
    const allPages: WikiPageInfo[] = [];
    const walk = (nodes: WikiPageInfo[]) => {
      for (const n of nodes) {
        if (n.is_dir) walk(n.children);
        else allPages.push(n);
      }
    };
    walk(wikiIndex.tree);
    // 逐个加载，写入缓存
    for (const page of allPages) {
      if (pageContentCache.has(page.relative_path)) continue;
      try {
        const content = await readTextFile(page.absolute_path);
        setPageContentCache((prev) => {
          const next = new Map(prev);
          next.set(page.relative_path, content);
          return next;
        });
      } catch {
        // 忽略
      }
    }
    notify('扫描完成', 'success');
  };

  /** 根据路径在目录树中查找页面。 */
  function findPageByPath(nodes: WikiPageInfo[], path: string): WikiPageInfo | null {
    for (const n of nodes) {
      if (n.relative_path === path) return n;
      if (n.is_dir) {
        const r = findPageByPath(n.children, path);
        if (r) return r;
      }
    }
    return null;
  }

  /** 运行健康检查：死链 / 孤儿页面 / 缺失标签 / 空页面。 */
  const runLint = async () => {
    setLintRunning(true);
    try {
      const result = await wikiLint();
      setLintResult(result);
      notify(
        `检查完成：${result.dead_links.length} 死链，${result.orphan_pages.length} 孤儿，${result.missing_tags.length} 缺标签`,
        'success',
      );
    } catch (e) {
      notify(`检查失败：${e}`, 'error');
    } finally {
      setLintRunning(false);
    }
  };

  /** 加载当前页面的历史版本列表。 */
  const loadHistory = async () => {
    if (!selectedPage || !wikiIndex) return;
    const historyDir = `${wikiIndex.wiki_root}/.history`;
    const fileNamePrefix = selectedPage.relative_path.replace(/\//g, '__').replace(/\.md$/, '') + '_';
    try {
      const entries = await readDirectoryTree(historyDir, 1);
      const versions = entries
        .filter((e) => e.name.startsWith(fileNamePrefix) && e.name.endsWith('.md'))
        .map((e) => {
          // 备份文件名时间戳形如 2026-08-01_04-30-45（写入端 toISOString 后
          // 冒号转横线、T 转下划线）。这里还原为可读的 `YYYY-MM-DD HH:MM:SS`，
          // 注意只替换时间部分的横线，保留日期分隔符。
          const ts = e.name
            .replace(fileNamePrefix, '')
            .replace(/\.md$/, '')
            .replace(/^(\d{4}-\d{2}-\d{2})_(\d{2})-(\d{2})-(\d{2})$/, '$1 $2:$3:$4')
            .slice(0, 19);
          return { name: e.name, path: `${historyDir}/${e.name}`, time: ts };
        })
        .sort((a, b) => b.time.localeCompare(a.time));
      setHistoryList(versions);
    } catch {
      setHistoryList([]);
    }
  };

  /** 恢复到指定历史版本。 */
  const restoreVersion = async (versionPath: string) => {
    if (!selectedPage) return;
    try {
      const content = await readTextFile(versionPath);
      setEditContent(content);
      setHistoryOpen(false);
      notify('已载入历史版本，点击保存确认恢复', 'info');
    } catch (e) {
      notify(`载入失败：${e}`, 'error');
    }
  };

  /** 处理 wikilink 点击：查找目标页面并加载，未找到时提示并可创建。
   * 支持格式：[[页面名]] / [[页面名#章节]] / [[页面名#章节|显示文本]]
   */
  const handleWikilinkClick = (fullTarget: string) => {
    const hashIdx = fullTarget.indexOf('#');
    const pageName = hashIdx >= 0 ? fullTarget.slice(0, hashIdx).trim() : fullTarget;
    const section = hashIdx >= 0 ? fullTarget.slice(hashIdx + 1).trim() : '';
    const found = pageMap.get(pageName.toLowerCase());
    if (found) {
      setMissingPage(null);
      if (section) setPendingSection(section);
      loadPageContent(found);
    } else {
      setSelectedPage(null);
      setPageContent('');
      setMissingPage(pageName);
      notify(`未找到页面「${pageName}」，可点击下方按钮创建`);
    }
  };

  /** 创建缺失的 wiki 页面（默认放到 wiki/concepts/ 目录）。 */
  const createMissingPage = async () => {
    if (!missingPage || !wikiIndex) return;
    // 先捕获标题，避免后续 setMissingPage(null) 后闭包取到 null
    const pageTitle = missingPage;
    try {
      const safeName = pageTitle.replace(/[\\/:*?"<>|]/g, '_');
      const filePath = `${wikiIndex.wiki_root}/concepts/${safeName}.md`;
      const template = `# ${pageTitle}

> **一句话定义**：待补充
> **相关标签**：#待整理

---

## 核心内容
（待补充...）

---

## 个人关联
（这与我有什么关系？我的案例/思考/应用...）

---

## 相关链接
- [[]]
- [[]]
- [[]]
`;
      await writeTextFile(filePath, template);
      notify(`已创建页面：${pageTitle}`, 'success');
      setMissingPage(null);
      await loadWikiIndex();
      // 索引刷新后直接查找并打开新页面（无需 setTimeout 竞态）
      const idx = await wikiGetIndex();
      const find = (nodes: WikiPageInfo[]): WikiPageInfo | null => {
        for (const n of nodes) {
          if (n.is_dir) {
            const r = find(n.children);
            if (r) return r;
          } else if (n.title.toLowerCase() === pageTitle.toLowerCase()) {
            return n;
          }
        }
        return null;
      };
      const found = find(idx.tree);
      if (found) loadPageContent(found);
    } catch (e) {
      notify(`创建失败：${e}`, 'error');
    }
  };

  return (
    <div className="kb-view">
      {/* ── 顶部工具栏 ── */}
      <div className="kb-toolbar">
        <input
          className="kb-input"
          placeholder="搜索知识库，如「复盘模板」"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && doSearch()}
        />
        <button className="btn btn-primary btn-sm" onClick={doSearch} disabled={loading}>
          {loading ? '搜索中…' : '搜索'}
        </button>
        <button className="btn btn-secondary btn-sm" onClick={doRebuild}>
          重建索引
        </button>
        <div className="kb-toolbar-spacer" />
        <button className="btn btn-secondary btn-sm" onClick={loadWikiIndex} disabled={pageLoading}>
          🔄 刷新 Wiki
        </button>
        <button className="btn btn-secondary btn-sm" onClick={() => setLintOpen(!lintOpen)} disabled={lintRunning}>
          {lintRunning ? '检查中…' : '🔍 健康检查'}
        </button>
        <button className="btn btn-primary btn-sm" onClick={openIngestInput} disabled={ingesting}>
          {ingesting ? '编译中…' : '➕ 导入到 Wiki'}
        </button>
      </div>

      {/* Ingest 路径输入表单（替代 window.prompt） */}
      {ingestInputOpen && (
        <div className="kb-ingest-form">
          <input
            className="kb-input"
            placeholder="原始资料路径（相对 workspace），如 raw/文章剪藏/xxx.md"
            value={ingestPath}
            onChange={(e) => setIngestPath(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') doIngest();
              if (e.key === 'Escape') setIngestInputOpen(false);
            }}
            autoFocus
          />
          <button className="btn btn-primary btn-sm" onClick={doIngest}>编译</button>
          <button className="btn btn-secondary btn-sm" onClick={() => setIngestInputOpen(false)}>取消</button>
        </div>
      )}

      {/* ── FTS 搜索结果（保留原有功能）── */}
      {rebuilt !== null && (
        <div className="kb-rebuild">
          {rebuilt >= 0 ? `已重建索引，写入 ${rebuilt} 条` : '重建索引失败'}
        </div>
      )}

      {searched && hits.length === 0 && !loading && (
        <div className="kb-empty">
          未找到相关内容，可尝试更换关键词或「重建索引」。
        </div>
      )}

      {hits.length > 0 && (
        <ul className="kb-hits">
          {hits.map((h) => (
            <li
              className="kb-hit"
              key={`${h.source_type}-${h.source_id}`}
              onClick={() => navigate(h)}
            >
              <span className={`kb-badge kb-${h.source_type}`}>
                {TYPE_LABEL[h.source_type]}
              </span>
              <div className="kb-hit-body">
                <div className="kb-hit-title">{h.title}</div>
                <div className="kb-hit-snippet">{renderSnippet(h.snippet)}</div>
              </div>
            </li>
          ))}
        </ul>
      )}

      {/* ── Wiki 浏览器 ── */}
      <div className="wiki-browser">
        {/* 左侧：目录树 */}
        <aside className="wiki-sidebar">
          <div className="wiki-sidebar-header">
            <div className="wiki-sidebar-title">📚 Wiki 知识网络</div>
            {stats && (
              <div className="wiki-sidebar-stats">
                {stats.total} 个页面
              </div>
            )}
          </div>

          {wikiError && (
            <div className="wiki-error">
              <div>⚠️ 加载 Wiki 失败</div>
              <div className="wiki-error-msg">{wikiError}</div>
              <div className="wiki-error-hint">
                请确保工作区根目录下存在 <code>wiki/</code> 文件夹
              </div>
            </div>
          )}

          {wikiIndex && !wikiError && (
            <div className="wiki-tree">
              {/* 标签面板 */}
              <div className="wiki-tags">
                <div
                  className="wiki-tags-header"
                  onClick={() => setTagsPanelOpen(!tagsPanelOpen)}
                >
                  <span className="wiki-tree-caret">{tagsPanelOpen ? '▾' : '▸'}</span>
                  <span>🏷️ 标签</span>
                  {tagStats.size > 0 && (
                    <span className="wiki-backlinks-count">{tagStats.size}</span>
                  )}
                  {tagStats.size === 0 && (
                    <button
                      className="btn btn-secondary btn-sm wiki-backlinks-scan"
                      onClick={(e) => { e.stopPropagation(); scanAllPages(); }}
                    >
                      扫描
                    </button>
                  )}
                </div>
                {tagsPanelOpen && (
                  <div className="wiki-tags-list">
                    {tagStats.size === 0 ? (
                      <div className="wiki-tags-empty">暂无标签</div>
                    ) : (
                      <div className="wiki-tags-cloud">
                        {Array.from(tagStats.entries())
                          .sort((a, b) => b[1].length - a[1].length)
                          .map(([tag, pages]) => (
                          <span
                            key={tag}
                            className={`wiki-tag ${selectedTag === tag ? 'active' : ''}`}
                            onClick={() => setSelectedTag(selectedTag === tag ? null : tag)}
                          >
                            #{tag}
                            <span className="wiki-tag-count">{pages.length}</span>
                          </span>
                        ))}
                      </div>
                    )}
                  </div>
                )}
                {selectedTag && (
                  <div className="wiki-tag-filter">
                    <span>筛选：#{selectedTag}</span>
                    <button className="btn btn-secondary btn-sm" onClick={() => setSelectedTag(null)}>✕</button>
                  </div>
                )}
              </div>

              {filteredTree.length === 0 ? (
                <div className="wiki-empty">
                  {selectedTag ? '没有匹配的页面' : 'Wiki 目录为空'}
                </div>
              ) : (
                filteredTree.map((node) => (
                  <TreeNode
                    key={node.relative_path}
                    node={node}
                    depth={0}
                    onSelect={loadPageContent}
                    selectedPath={selectedPage?.relative_path ?? null}
                  />
                ))
              )}
            </div>
          )}

          {/* 渲染 index.md 和 hot.md 内容 */}
          {wikiIndex && (wikiIndex.index_content || wikiIndex.hot_content) && !selectedPage && (
            <div className="wiki-meta-content">
              {wikiIndex.index_content && (
                <div className="wiki-meta-section">
                  <div className="wiki-meta-title">📋 index.md</div>
                  <div className="wiki-meta-body">
                    {renderMarkdown(wikiIndex.index_content, handleWikilinkClick, embedContent)}
                  </div>
                </div>
              )}
              {wikiIndex.hot_content && (
                <div className="wiki-meta-section">
                  <div className="wiki-meta-title">🔥 hot.md</div>
                  <div className="wiki-meta-body">
                    {renderMarkdown(wikiIndex.hot_content, handleWikilinkClick, embedContent)}
                  </div>
                </div>
              )}
            </div>
          )}

          {/* Ingest 日志面板 */}
          {(ingesting || ingestResult || ingestLog.length > 0) && (
            <div className="wiki-ingest-panel">
              <div className="wiki-ingest-title">
                {ingesting ? '⚙️ 编译中…' : '📋 编译日志'}
              </div>
              {ingestResult && (
                <div className="wiki-ingest-result">
                  <div>✅ 编译完成</div>
                  <div>新增页面：{ingestResult.created_pages.length}</div>
                  <div>提取实体：{ingestResult.extracted_entities.length}</div>
                  <div>提取概念：{ingestResult.extracted_concepts.length}</div>
                  <div>新增链接：{ingestResult.links_added}</div>
                  <div className="wiki-ingest-summary">{ingestResult.summary}</div>
                </div>
              )}
              {ingestLog.length > 0 && (
                <div className="wiki-ingest-log">
                  {ingestLog.map((l, i) => (
                    <div key={i} className="wiki-ingest-log-line">
                      {l}
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}
        </aside>

        {/* 右侧：内容区 */}
        <main className="wiki-content">
          {!selectedPage && !missingPage && (
            <div className="wiki-content-empty">
              <div className="wiki-content-empty-icon">📖</div>
              <div className="wiki-content-empty-title">选择一个页面开始阅读</div>
              <div className="wiki-content-empty-hint">
                从左侧目录树中点击任意页面
              </div>
            </div>
          )}

          {/* wikilink 指向不存在的页面时，提供创建入口 */}
          {!selectedPage && missingPage && (
            <div className="wiki-missing-page">
              <div className="wiki-missing-icon">🔗</div>
              <div className="wiki-missing-title">页面「{missingPage}」尚不存在</div>
              <div className="wiki-missing-hint">点击下方按钮创建该页面</div>
              <button className="btn btn-primary btn-sm" onClick={createMissingPage}>
                ➕ 创建「{missingPage}」
              </button>
            </div>
          )}

          {selectedPage && pageLoading && (
            <div className="wiki-content-loading">加载中…</div>
          )}

          {selectedPage && !pageLoading && (
            <div className="wiki-page">
              <div className="wiki-page-header">
                <div className="wiki-page-path">{selectedPage.relative_path}</div>
                <div className="wiki-page-title">{selectedPage.title}</div>
                <div className="wiki-page-actions">
                  <button className="btn btn-secondary btn-sm" onClick={() => { setEditContent(pageContent); setEditing(true); }}>
                    ✏️ 编辑
                  </button>
                </div>
              </div>
              <div className="wiki-page-body">
                {editing ? (
                  <div className="wiki-editor">
                    <textarea
                      className="wiki-editor-textarea"
                      value={editContent}
                      onChange={(e) => setEditContent(e.target.value)}
                      spellCheck={false}
                    />
                    <div className="wiki-editor-actions">
                      <button
                        className="btn btn-secondary btn-sm"
                        onClick={() => {
                          setHistoryOpen(!historyOpen);
                          if (!historyOpen) loadHistory();
                        }}
                      >
                        📜 历史版本
                      </button>
                      <button className="btn btn-secondary btn-sm" onClick={() => setEditing(false)}>
                        取消
                      </button>
                      <button className="btn btn-primary btn-sm" onClick={saveEdit}>
                        保存
                      </button>
                    </div>
                    {historyOpen && (
                      <div className="wiki-history">
                        <div className="wiki-history-title">历史版本</div>
                        {historyList.length === 0 ? (
                          <div className="wiki-history-empty">暂无历史版本</div>
                        ) : (
                          <div className="wiki-history-list">
                            {historyList.map((h) => (
                              <div
                                key={h.name}
                                className="wiki-history-item"
                                onClick={() => restoreVersion(h.path)}
                              >
                                <span>🕐 {h.time}</span>
                                <span className="wiki-history-restore">恢复</span>
                              </div>
                            ))}
                          </div>
                        )}
                      </div>
                    )}
                  </div>
                ) : (
                  renderMarkdown(pageContent, handleWikilinkClick, embedContent)
                )}
              </div>

              {/* 反向链接面板 */}
              <div className="wiki-backlinks">
                <div
                  className="wiki-backlinks-header"
                  onClick={() => setBacklinksOpen(!backlinksOpen)}
                >
                  <span className="wiki-tree-caret">{backlinksOpen ? '▾' : '▸'}</span>
                  <span>🔗 反向链接</span>
                  <span className="wiki-backlinks-count">
                    {backlinks.length > 0 ? `${backlinks.length} 个` : ''}
                  </span>
                  {backlinks.length === 0 && (
                    <button
                      className="btn btn-secondary btn-sm wiki-backlinks-scan"
                      onClick={(e) => { e.stopPropagation(); scanAllPages(); }}
                    >
                      扫描全部
                    </button>
                  )}
                </div>
                {backlinksOpen && (
                  <div className="wiki-backlinks-list">
                    {backlinks.length === 0 ? (
                      <div className="wiki-backlinks-empty">
                        暂无反向链接
                        <div style={{ fontSize: 12, marginTop: 4, color: 'var(--muted)' }}>
                          点击「扫描全部」扫描所有页面
                        </div>
                      </div>
                    ) : (
                      backlinks.map((bl) => (
                        <div
                          key={bl.page.relative_path}
                          className="wiki-backlink-item"
                          onClick={() => loadPageContent(bl.page)}
                        >
                          <div className="wiki-backlink-title">{bl.page.title}</div>
                          <div className="wiki-backlink-snippet">{bl.snippet}</div>
                        </div>
                      ))
                    )}
                  </div>
                )}
              </div>
            </div>
          )}

          {missingPage && (
            <div className="wiki-missing">
              <div className="wiki-missing-icon">📄</div>
              <div className="wiki-missing-title">「{missingPage}」不存在</div>
              <div className="wiki-missing-desc">
                该页面尚未创建，是否立即创建？
              </div>
              <div className="wiki-missing-actions">
                <button className="btn btn-secondary btn-sm" onClick={() => setMissingPage(null)}>
                  取消
                </button>
                <button className="btn btn-primary btn-sm" onClick={createMissingPage}>
                  创建页面
                </button>
              </div>
            </div>
          )}

          {/* 健康检查面板 */}
          {lintOpen && (
            <div className="wiki-lint">
              <div className="wiki-lint-header">
                <span>🔍 健康检查</span>
                <div className="wiki-lint-actions">
                  <button className="btn btn-secondary btn-sm" onClick={runLint} disabled={lintRunning}>
                    {lintRunning ? '检查中…' : '开始检查'}
                  </button>
                  <button className="btn btn-secondary btn-sm" onClick={() => setLintOpen(false)}>
                    关闭
                  </button>
                </div>
              </div>
              {lintResult && (
                <div className="wiki-lint-body">
                  {/* 死链 */}
                  <div className="wiki-lint-section">
                    <div className="wiki-lint-section-title">
                      ❌ 死链（{lintResult.dead_links.length}）
                    </div>
                    {lintResult.dead_links.length === 0 ? (
                      <div className="wiki-lint-ok">没有死链 ✅</div>
                    ) : (
                      <ul className="wiki-lint-list">
                        {lintResult.dead_links.map((dl, i) => (
                          <li key={i} className="wiki-lint-item">
                            <span className="wiki-lint-page">{dl.page}</span>
                            <span className="wiki-lint-arrow">→</span>
                            <span className="wiki-lint-target">[[{dl.target}]]</span>
                          </li>
                        ))}
                      </ul>
                    )}
                  </div>
                  {/* 孤儿页面 */}
                  <div className="wiki-lint-section">
                    <div className="wiki-lint-section-title">
                      👤 孤儿页面（{lintResult.orphan_pages.length}）
                    </div>
                    {lintResult.orphan_pages.length === 0 ? (
                      <div className="wiki-lint-ok">没有孤儿页面 ✅</div>
                    ) : (
                      <ul className="wiki-lint-list">
                        {lintResult.orphan_pages.map((p, i) => (
                          <li key={i} className="wiki-lint-item">
                            <span className="wiki-lint-target">{p}</span>
                          </li>
                        ))}
                      </ul>
                    )}
                  </div>
                  {/* 缺失标签 */}
                  <div className="wiki-lint-section">
                    <div className="wiki-lint-section-title">
                      🏷️ 缺失标签（{lintResult.missing_tags.length}）
                    </div>
                    {lintResult.missing_tags.length === 0 ? (
                      <div className="wiki-lint-ok">所有页面都有标签 ✅</div>
                    ) : (
                      <ul className="wiki-lint-list">
                        {lintResult.missing_tags.map((p, i) => (
                          <li key={i} className="wiki-lint-item">
                            <span className="wiki-lint-target">{p}</span>
                          </li>
                        ))}
                      </ul>
                    )}
                  </div>
                  {/* 空页面 */}
                  <div className="wiki-lint-section">
                    <div className="wiki-lint-section-title">
                      📭 空页面（{lintResult.empty_pages.length}）
                    </div>
                    {lintResult.empty_pages.length === 0 ? (
                      <div className="wiki-lint-ok">没有空页面 ✅</div>
                    ) : (
                      <ul className="wiki-lint-list">
                        {lintResult.empty_pages.map((p, i) => (
                          <li key={i} className="wiki-lint-item">
                            <span className="wiki-lint-target">{p}</span>
                          </li>
                        ))}
                      </ul>
                    )}
                  </div>
                </div>
              )}
              {!lintResult && !lintRunning && (
                <div className="wiki-lint-empty">
                  点击「开始检查」扫描所有页面
                </div>
              )}
              {lintRunning && (
                <div className="wiki-lint-loading">
                  正在扫描所有页面…
                </div>
              )}
            </div>
          )}
        </main>
      </div>
    </div>
  );
}
