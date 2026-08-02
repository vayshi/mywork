import { useState, useEffect } from 'react';
import {
  listLearnings, createLearning, updateLearning, deleteLearning,
  listDecisions, createDecision, updateDecision, deleteDecision,
  listStrategyDocs, createStrategyDoc, updateStrategyDoc, deleteStrategyDoc,
} from '@/services/tauri';
import type { Learning, Decision, StrategyDoc } from '@/types';
import { useNotify } from '@/hooks/useNotify';
import { useConfirm } from '@/hooks/useConfirm';
import { useDebounceSave, type SaveState } from '@/hooks/useDebounceSave';
import KnowledgeView from './KnowledgeView';
import KnowledgeAssets from './KnowledgeAssets';
import { logger } from '../../utils/logger';
import './memory.css';

/** 四个记忆库分类标签页（含知识库检索）。 */
type TabId = 'learnings' | 'decisions' | 'strategy_docs' | 'knowledge';
type AnyItem = Learning | Decision | StrategyDoc;

/** 各 tab 的草稿（编辑缓冲区）形态。 */
interface LearningDraft { title: string; content: string; tags: string; }
interface DecisionDraft { title: string; rationale: string; alternatives: string; status: string; }
interface StrategyDraft { title: string; content: string; category: string; }

/** schedule 调用参数：携带选中项 ID + 草稿，供 useDebounceSave 闭包捕获。 */
interface SavePayload<D> { id: string; draft: D; }

/** tab 元数据：标题、空状态文案、新增按钮文案。 */
const TAB_META: Record<TabId, { label: string; empty: string; create: string }> = {
  learnings: { label: '学习记录', empty: '还没有学习记录，点击「+ 新建」开始记录', create: '+ 新建学习' },
  decisions: { label: '决策记录', empty: '还没有决策记录，点击「+ 新建」开始记录', create: '+ 新建决策' },
  strategy_docs: { label: '战略文档', empty: '还没有战略文档，点击「+ 新建」开始记录', create: '+ 新建文档' },
  knowledge: { label: '知识库', empty: '', create: '' },
};

/**
 * 将 JSON 数组字符串转换为可读文本（按指定分隔符拼接）。
 * tags 用逗号，alternatives 用换行。解析失败时回退为原字符串。
 */
function jsonArrayToText(json: string, sep: string): string {
  if (!json) return '';
  try {
    const arr = JSON.parse(json);
    if (Array.isArray(arr)) return arr.join(sep);
  } catch {
    /* 非 JSON，按原字符串返回 */
  }
  return json;
}

/**
 * 将可读文本转换回 JSON 数组字符串。
 * 按分隔符切分、去空白、过滤空项后 JSON.stringify。
 */
function textToJsonArray(text: string, sep: string): string {
  const arr = text.split(sep).map((s) => s.trim()).filter(Boolean);
  return JSON.stringify(arr);
}

/** 安全地从列表项中提取标题（三类条目均有 title 字段）。 */
function getItemTitle(item: AnyItem): string {
  return item.title;
}

export default function MemoryModule() {
  const [tab, setTab] = useState<TabId>('learnings');
  const [loading, setLoading] = useState(true);

  // 三个 tab 各自的列表数据
  const [learnings, setLearnings] = useState<Learning[]>([]);
  const [decisions, setDecisions] = useState<Decision[]>([]);
  const [strategyDocs, setStrategyDocs] = useState<StrategyDoc[]>([]);

  // 各 tab 选中项 + 搜索关键字 + 新建表单状态
  const [selectedIds, setSelectedIds] = useState<Record<TabId, string | null>>({
    learnings: null, decisions: null, strategy_docs: null, knowledge: null,
  });
  const [searches, setSearches] = useState<Record<TabId, string>>({
    learnings: '', decisions: '', strategy_docs: '', knowledge: '',
  });
  const [creating, setCreating] = useState<Record<TabId, boolean>>({
    learnings: false, decisions: false, strategy_docs: false, knowledge: false,
  });
  const [newTitle, setNewTitle] = useState('');

  // 各 tab 的编辑草稿（独立保存，切换 tab 不丢失未保存内容）
  const [learningDraft, setLearningDraft] = useState<LearningDraft | null>(null);
  const [decisionDraft, setDecisionDraft] = useState<DecisionDraft | null>(null);
  const [strategyDraft, setStrategyDraft] = useState<StrategyDraft | null>(null);

  // Debounce 自动保存（各 tab 独立实例，状态隔离）
  const learningSave = useDebounceSave<SavePayload<LearningDraft>>(async ({ id, draft }) => {
    await updateLearning(id, draft.title, draft.content, undefined, textToJsonArray(draft.tags, ', '));
    setLearnings((prev) => prev.map((x) => x.id === id ? { ...x, title: draft.title, content: draft.content, tags: textToJsonArray(draft.tags, ', ') } : x));
  });
  const decisionSave = useDebounceSave<SavePayload<DecisionDraft>>(async ({ id, draft }) => {
    await updateDecision(id, draft.title, draft.rationale, textToJsonArray(draft.alternatives, '\n'), undefined, draft.status);
    setDecisions((prev) => prev.map((x) => x.id === id ? {
      ...x, title: draft.title, rationale: draft.rationale,
      alternatives: textToJsonArray(draft.alternatives, '\n'), status: draft.status,
    } : x));
  });
  const strategySave = useDebounceSave<SavePayload<StrategyDraft>>(async ({ id, draft }) => {
    await updateStrategyDoc(id, draft.title, draft.content, draft.category);
    setStrategyDocs((prev) => prev.map((x) => x.id === id ? {
      ...x, title: draft.title, content: draft.content, category: draft.category,
    } : x));
  });

  const { notify } = useNotify();
  const { confirm, dialog } = useConfirm();

  /** 初次挂载：并行加载三个分类的列表。 */
  useEffect(() => {
    loadAll();
  }, []);

  async function loadAll() {
    setLoading(true);
    try {
      const [l, d, s] = await Promise.all([
        listLearnings().catch((e) => { logger.warn('[memory] listLearnings skipped:', e); return [] as Learning[]; }),
        listDecisions().catch((e) => { logger.warn('[memory] listDecisions skipped:', e); return [] as Decision[]; }),
        listStrategyDocs().catch((e) => { logger.warn('[memory] listStrategyDocs skipped:', e); return [] as StrategyDoc[]; }),
      ]);
      setLearnings(l);
      setDecisions(d);
      setStrategyDocs(s);
      // 默认选中各列表首项，便于直接查看
      if (l[0]) setSelectedIds((p) => ({ ...p, learnings: l[0].id }));
      if (d[0]) setSelectedIds((p) => ({ ...p, decisions: d[0].id }));
      if (s[0]) setSelectedIds((p) => ({ ...p, strategy_docs: s[0].id }));
    } catch (e) {
      logger.error('[memory] loadAll failed:', e);
      notify(`加载失败: ${e}`);
    }
    setLoading(false);
  }

  // ── 选中项 -> 草稿同步：选中变化时从列表项加载草稿 ──
  useEffect(() => {
    const id = selectedIds.learnings;
    const item = learnings.find((x) => x.id === id);
    setLearningDraft(item ? {
      title: item.title,
      content: item.content,
      tags: jsonArrayToText(item.tags, ', '),
    } : null);
    learningSave.cancel();
  }, [selectedIds.learnings, learnings, learningSave]);

  useEffect(() => {
    const id = selectedIds.decisions;
    const item = decisions.find((x) => x.id === id);
    setDecisionDraft(item ? {
      title: item.title,
      rationale: item.rationale,
      alternatives: jsonArrayToText(item.alternatives, '\n'),
      status: item.status || 'active',
    } : null);
    decisionSave.cancel();
  }, [selectedIds.decisions, decisions, decisionSave]);

  useEffect(() => {
    const id = selectedIds.strategy_docs;
    const item = strategyDocs.find((x) => x.id === id);
    setStrategyDraft(item ? {
      title: item.title,
      content: item.content,
      category: item.category,
    } : null);
    strategySave.cancel();
  }, [selectedIds.strategy_docs, strategyDocs, strategySave]);

  // ── 草稿字段变更处理器（更新草稿 + 调度保存）──
  const patchLearning = (patch: Partial<LearningDraft>) => {
    const id = selectedIds.learnings;
    setLearningDraft((prev) => {
      if (!prev || !id) return prev;
      const next = { ...prev, ...patch };
      learningSave.schedule({ id, draft: next });
      return next;
    });
  };
  const patchDecision = (patch: Partial<DecisionDraft>) => {
    const id = selectedIds.decisions;
    setDecisionDraft((prev) => {
      if (!prev || !id) return prev;
      const next = { ...prev, ...patch };
      decisionSave.schedule({ id, draft: next });
      return next;
    });
  };
  const patchStrategy = (patch: Partial<StrategyDraft>) => {
    const id = selectedIds.strategy_docs;
    setStrategyDraft((prev) => {
      if (!prev || !id) return prev;
      const next = { ...prev, ...patch };
      strategySave.schedule({ id, draft: next });
      return next;
    });
  };

  /** 确认新增条目：调用对应 create 函数，成功后插入列表并选中。 */
  async function handleCreate() {
    const title = newTitle.trim();
    if (!title) return;
    try {
      if (tab === 'learnings') {
        const item = await createLearning(title, '');
        setLearnings((p) => [item, ...p]);
        setSelectedIds((p) => ({ ...p, learnings: item.id }));
      } else if (tab === 'decisions') {
        const item = await createDecision(title, '');
        setDecisions((p) => [item, ...p]);
        setSelectedIds((p) => ({ ...p, decisions: item.id }));
      } else {
        const item = await createStrategyDoc(title, '');
        setStrategyDocs((p) => [item, ...p]);
        setSelectedIds((p) => ({ ...p, strategy_docs: item.id }));
      }
      setNewTitle('');
      setCreating((p) => ({ ...p, [tab]: false }));
      notify('已创建', 'success');
    } catch (e) {
      logger.error('[memory] create failed:', e);
      notify(`创建失败: ${e}`);
    }
  }

  /** 删除当前选中条目：二次确认后调用 delete 函数。 */
  async function handleDelete() {
    const id = selectedIds[tab];
    if (!id) return;
    const ok = await confirm({
      title: '删除确认',
      message: '确定删除该条目吗？此操作不可撤销。',
      danger: true,
      confirmLabel: '删除',
    });
    if (!ok) return;
    try {
      if (tab === 'learnings') {
        await deleteLearning(id);
        setLearnings((p) => p.filter((x) => x.id !== id));
      } else if (tab === 'decisions') {
        await deleteDecision(id);
        setDecisions((p) => p.filter((x) => x.id !== id));
      } else {
        await deleteStrategyDoc(id);
        setStrategyDocs((p) => p.filter((x) => x.id !== id));
      }
      setSelectedIds((p) => ({ ...p, [tab]: null }));
      notify('已删除', 'success');
    } catch (e) {
      logger.error('[memory] delete failed:', e);
      notify(`删除失败: ${e}`);
    }
  }

  // ── 列表过滤（按标题搜索）──
  const filteredLearnings = learnings.filter((x) => x.title.toLowerCase().includes(searches.learnings.toLowerCase()));
  const filteredDecisions = decisions.filter((x) => x.title.toLowerCase().includes(searches.decisions.toLowerCase()));
  const filteredStrategyDocs = strategyDocs.filter((x) => x.title.toLowerCase().includes(searches.strategy_docs.toLowerCase()));

  /** 渲染左侧列表项。 */
  function renderList(items: AnyItem[], t: TabId) {
    if (items.length === 0) {
      return (
        <div className="memory-list-empty">
          <span className="memory-empty-emoji">🗂️</span>
          <p className="memory-empty-title">{TAB_META[t].label}为空</p>
          <p className="memory-empty-hint">{TAB_META[t].empty}</p>
        </div>
      );
    }
    return items.map((item) => (
      <div
        key={item.id}
        className={`memory-list-item${selectedIds[t] === item.id ? ' active' : ''}`}
        onClick={() => setSelectedIds((p) => ({ ...p, [t]: item.id }))}
      >
        <span className="memory-list-title">{getItemTitle(item) || '(无标题)'}</span>
        <span className="memory-list-time">{formatTime(item.updated_at)}</span>
      </div>
    ));
  }

  return (
    <section className="module-view active">
      <div className="content-header memory-header">
        <div className="memory-tabs">
          {(['learnings', 'decisions', 'strategy_docs', 'knowledge'] as TabId[]).map((t) => (
            <button
              key={t}
              className={`memory-tab${tab === t ? ' active' : ''}`}
              onClick={() => setTab(t)}
            >
              {TAB_META[t].label}
            </button>
          ))}
        </div>
      </div>

      <KnowledgeAssets learnings={learnings} decisions={decisions} />

      {tab === 'knowledge' ? (
        <div className="memory-knowledge-pane">
          <KnowledgeView />
        </div>
      ) : (
      <div className="memory-layout">
        {/* 左侧：搜索 + 新建 + 列表 */}
        <div className="memory-sidebar">
          <div className="memory-sidebar-header">
            <input
              className="memory-search"
              placeholder={`搜索${TAB_META[tab].label}…`}
              value={searches[tab]}
              onChange={(e) => setSearches((p) => ({ ...p, [tab]: e.target.value }))}
            />
            <button
              className="btn btn-primary btn-sm"
              onClick={() => { setCreating((p) => ({ ...p, [tab]: true })); setNewTitle(''); }}
            >
              {TAB_META[tab].create}
            </button>
          </div>

          {creating[tab] && (
            <div className="memory-form">
              <input
                autoFocus
                className="memory-form-input"
                placeholder="输入标题…"
                value={newTitle}
                onChange={(e) => setNewTitle(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') handleCreate();
                  if (e.key === 'Escape') setCreating((p) => ({ ...p, [tab]: false }));
                }}
              />
              <div className="memory-form-actions">
                <button className="btn btn-primary btn-sm" onClick={handleCreate}>确认</button>
                <button className="btn btn-secondary btn-sm" onClick={() => setCreating((p) => ({ ...p, [tab]: false }))}>取消</button>
              </div>
            </div>
          )}

          <div className="memory-list-scroll">
            {loading ? (
              <div className="memory-loading">加载中…</div>
            ) : tab === 'learnings' ? renderList(filteredLearnings, 'learnings')
              : tab === 'decisions' ? renderList(filteredDecisions, 'decisions')
              : renderList(filteredStrategyDocs, 'strategy_docs')}
          </div>
        </div>

        {/* 右侧：详情编辑面板 */}
        <div className="memory-detail">
          {tab === 'learnings' && learningDraft && (
            <DetailPanel
              saveState={learningSave.saveState}
              onDelete={handleDelete}
            >
              <Field label="标题">
                <input className="memory-input" value={learningDraft.title} onChange={(e) => patchLearning({ title: e.target.value })} />
              </Field>
              <Field label="内容">
                <textarea className="memory-textarea" rows={12} value={learningDraft.content} onChange={(e) => patchLearning({ content: e.target.value })} />
              </Field>
              <Field label="标签（逗号分隔）">
                <input className="memory-input" value={learningDraft.tags} onChange={(e) => patchLearning({ tags: e.target.value })} placeholder="react, typescript" />
              </Field>
            </DetailPanel>
          )}

          {tab === 'decisions' && decisionDraft && (
            <DetailPanel
              saveState={decisionSave.saveState}
              onDelete={handleDelete}
            >
              <Field label="标题">
                <input className="memory-input" value={decisionDraft.title} onChange={(e) => patchDecision({ title: e.target.value })} />
              </Field>
              <Field label="决策理由">
                <textarea className="memory-textarea" rows={8} value={decisionDraft.rationale} onChange={(e) => patchDecision({ rationale: e.target.value })} />
              </Field>
              <Field label="状态">
                <select className="memory-select" value={decisionDraft.status} onChange={(e) => patchDecision({ status: e.target.value })}>
                  <option value="active">active</option>
                  <option value="superseded">superseded</option>
                  <option value="archived">archived</option>
                </select>
              </Field>
              <Field label="备选方案（一行一个）">
                <textarea className="memory-textarea" rows={6} value={decisionDraft.alternatives} onChange={(e) => patchDecision({ alternatives: e.target.value })} />
              </Field>
            </DetailPanel>
          )}

          {tab === 'strategy_docs' && strategyDraft && (
            <DetailPanel
              saveState={strategySave.saveState}
              onDelete={handleDelete}
            >
              <Field label="标题">
                <input className="memory-input" value={strategyDraft.title} onChange={(e) => patchStrategy({ title: e.target.value })} />
              </Field>
              <Field label="分类">
                <input className="memory-input" value={strategyDraft.category} onChange={(e) => patchStrategy({ category: e.target.value })} placeholder="例如：产品 / 技术 / 运营" />
              </Field>
              <Field label="内容">
                <textarea className="memory-textarea" rows={14} value={strategyDraft.content} onChange={(e) => patchStrategy({ content: e.target.value })} />
              </Field>
            </DetailPanel>
          )}

          {/* 空选中态占位 */}
          {!((tab === 'learnings' && learningDraft) || (tab === 'decisions' && decisionDraft) || (tab === 'strategy_docs' && strategyDraft)) && (
            <div className="memory-detail-empty">
              <span className="memory-empty-emoji">🧠</span>
              <p className="memory-empty-title">选择左侧条目查看详情</p>
              <p className="memory-empty-hint">或点击「{TAB_META[tab].create}」创建新条目</p>
            </div>
          )}
        </div>
      </div>
      )}

      {/* 确认弹窗（useConfirm 必须渲染） */}
      {dialog}
    </section>
  );
}

/** 详情面板外壳：工具栏（保存状态 + 删除）+ 字段区。 */
function DetailPanel({
  saveState, onDelete, children,
}: {
  saveState: SaveState;
  onDelete: () => void;
  children: React.ReactNode;
}) {
  return (
    <div className="memory-detail-inner">
      <div className="memory-detail-toolbar">
        <SaveBadge state={saveState} />
        <div style={{ flex: 1 }} />
        <button className="btn btn-secondary btn-sm memory-delete-btn" onClick={onDelete}>删除</button>
      </div>
      <div className="memory-fields">{children}</div>
    </div>
  );
}

/** 单个表单字段：label + 控件包装。 */
function Field({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <label className="memory-field">
      <span className="memory-field-label">{label}</span>
      {children}
    </label>
  );
}

/** 保存状态徽标。 */
function SaveBadge({ state }: { state: SaveState }) {
  if (state === 'saving') return <span className="save-status saving"><span className="save-spinner" aria-hidden="true" />保存中…</span>;
  if (state === 'saved') return <span className="save-status saved">✓ 已保存</span>;
  return <span className="save-status idle">自动保存开启</span>;
}

/** 时间格式化：取 YYYY-MM-DD 部分，无值时回退为空。 */
function formatTime(iso: string): string {
  if (!iso) return '';
  return iso.slice(0, 10);
}
