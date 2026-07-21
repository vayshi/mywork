import { useEffect, useRef, useState } from 'react';
import {
  wikiGetIndex,
  readTextFile,
  writeTextFile,
  createDirectory,
} from '@/services/tauri';
import { useNotify } from '@/hooks/useNotify';
import { useAppStore } from '@/stores/appStore';
import {
  parseInspirationFile,
  appendInspiration,
  currentMonthKey,
  type InspirationNote,
} from './inspirationUtils';
import { logger } from '../../utils/logger';

const INSPIRATIONS_DIR = 'inspirations';
const PREVIEW_COUNT = 4;

/**
 * 灵感便条 Widget — 工作台速记入口。
 * 便条以 md 形式存入 <wiki_root>/inspirations/YYYY-MM.md，
 * 因位于 wiki 目录下，天然被 wiki 的检索 / 标签 / 反向链接 / [[互链]] 纳入。
 */
export default function InspirationWidget() {
  const [month] = useState(() => currentMonthKey());
  const [notes, setNotes] = useState<InspirationNote[]>([]);
  const [draft, setDraft] = useState('');
  const [busy, setBusy] = useState(false);
  const wikiRootRef = useRef<string | null>(null);
  const { notify } = useNotify();
  const setActiveModule = useAppStore((s) => s.setActiveModule);

  // 初始化：拿 wiki_root → 建 inspirations 目录 → 读当月文档
  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const idx = await wikiGetIndex();
        if (cancelled) return;
        wikiRootRef.current = idx.wiki_root;
        const dir = `${idx.wiki_root}/${INSPIRATIONS_DIR}`;
        try {
          await createDirectory(dir);
        } catch {
          /* 目录已存在则忽略 */
        }
        const file = `${dir}/${month}.md`;
        let md = '';
        try {
          md = await readTextFile(file);
        } catch {
          /* 当月文档尚未创建 */
        }
        if (cancelled) return;
        setNotes(parseInspirationFile(md));
      } catch (e) {
        logger.error('[inspiration] init failed:', e);
        notify(`灵感便条初始化失败: ${e}`);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [month, notify]);

  const handleAdd = async () => {
    const text = draft.trim();
    if (!text || busy) return;
    const root = wikiRootRef.current;
    if (!root) {
      notify('灵感便条尚未就绪，请稍后再试');
      return;
    }
    setBusy(true);
    try {
      const file = `${root}/${INSPIRATIONS_DIR}/${month}.md`;
      let md = '';
      try {
        md = await readTextFile(file);
      } catch {
        /* 文件不存在 */
      }
      const { content, note } = appendInspiration(md, { title: text });
      await writeTextFile(file, content);
      setNotes((prev) => [...prev, note]);
      setDraft('');
    } catch (e) {
      logger.error('[inspiration] append failed:', e);
      notify(`保存失败: ${e}`);
    } finally {
      setBusy(false);
    }
  };

  const recent = [...notes].reverse().slice(0, PREVIEW_COUNT);

  return (
    <div className="dash-widget">
      <div className="dash-widget-title">
        <span>💡 灵感便条</span>
        <span style={{ fontSize: 10, opacity: 0.6 }}>
          {notes.length} · {month}
        </span>
      </div>

      <div className="dash-widget-body">
        <div className="insp-input-row">
          <input
            className="insp-input"
            placeholder="捕捉一个灵感，回车保存…"
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => e.key === 'Enter' && handleAdd()}
            disabled={busy}
          />
        </div>

        {notes.length === 0 ? (
          <div className="dash-card-empty">还没有便条，记下第一个灵感吧</div>
        ) : (
          <div className="insp-list">
            {recent.map((n, i) => (
              <div className="insp-item" key={`${n.timestamp}-${i}`}>
                <span className="insp-time">{n.timestamp}</span>
                <span className="insp-text">{n.title}</span>
                {n.tags.length > 0 && <span className="insp-tag">{n.tags[0]}</span>}
              </div>
            ))}
            {notes.length > recent.length && (
              <div className="insp-more">…还有 {notes.length - recent.length} 条</div>
            )}
          </div>
        )}

        <button className="insp-open" onClick={() => setActiveModule('memory')}>
          打开选题库 →
        </button>
      </div>
    </div>
  );
}
