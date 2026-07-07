import { useState } from 'react';
import { searchKb, rebuildKbIndex } from '@/services/tauri';
import type { KbHit, KbSourceType } from '@/types';
import { useAppStore } from '@/stores/appStore';

const TYPE_LABEL: Record<KbSourceType, string> = {
  project: '项目',
  task: '任务',
  note: '笔记',
  skill: '技能',
};

/** snippet 中命中词以 [ … ] 包裹，渲染为高亮 <mark>（不引组件库）。 */
function renderSnippet(snippet: string) {
  const parts = snippet.split(/[\[\]]/);
  return parts.map((p, i) =>
    i % 2 === 1 ? <mark key={i}>{p}</mark> : <span key={i}>{p}</span>,
  );
}

export default function KnowledgeView() {
  const [query, setQuery] = useState('');
  const [hits, setHits] = useState<KbHit[]>([]);
  const [loading, setLoading] = useState(false);
  const [rebuilt, setRebuilt] = useState<number | null>(null);
  const [searched, setSearched] = useState(false);
  const setActiveModule = useAppStore((s) => s.setActiveModule);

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
    }
  };

  return (
    <div className="kb-view">
      <div className="kb-toolbar">
        <input
          className="kb-input"
          placeholder="搜索知识库，如「复盘模板」"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && doSearch()}
        />
        <button className="btn-primary" onClick={doSearch} disabled={loading}>
          {loading ? '搜索中…' : '搜索'}
        </button>
        <button className="btn-ghost" onClick={doRebuild}>
          重建索引
        </button>
      </div>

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

      <ul className="kb-hits">
        {hits.map((h, i) => (
          <li className="kb-hit" key={i} onClick={() => navigate(h)}>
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
    </div>
  );
}
