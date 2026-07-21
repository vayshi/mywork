/**
 * 灵感便条 工具：解析与追加
 *
 * 存储路径：<wiki_root>/inspirations/YYYY-MM.md
 * 单文档多条，按月聚合；文档即「选题库」，且因置于 wiki 目录下自动纳入
 * wiki 的索引 / 全文搜索 / 标签 / 反向链接 / [[互链]] 体系。
 */

export interface InspirationNote {
  /** 显示用时间戳，如 "07-13 14:30" */
  timestamp: string;
  /** 便条标题（即速记的一行内容） */
  title: string;
  /** 标签，如 ["选题-效率"] */
  tags: string[];
  /** 便条正文（标题下方的展开内容，速记时通常为空） */
  body: string;
}

/** 生成月度文件头 */
export function monthHeader(year: number, month: number): string {
  return `# ${year} 年 ${month} 月 · 灵感便条\n`;
}

/** 当前月份键，如 "2026-07" */
export function currentMonthKey(d = new Date()): string {
  const y = d.getFullYear();
  const m = String(d.getMonth() + 1).padStart(2, '0');
  return `${y}-${m}`;
}

/** 形如 "07-13 14:30" 的时间戳 */
export function formatStamp(d = new Date()): string {
  const mm = String(d.getMonth() + 1).padStart(2, '0');
  const dd = String(d.getDate()).padStart(2, '0');
  const hh = String(d.getHours()).padStart(2, '0');
  const mi = String(d.getMinutes()).padStart(2, '0');
  return `${mm}-${dd} ${hh}:${mi}`;
}

const HEADING_RE = /^##\s+(\d{2}-\d{2} \d{2}:\d{2})\s*·\s*(.+?)\s*$/;
const TAG_RE = /#([\p{L}\p{N}_-]+)/gu;

/**
 * 解析月度灵感文件为便条数组（按文件顺序，旧 → 新）。
 */
export function parseInspirationFile(md: string): InspirationNote[] {
  const lines = md.split('\n');
  const notes: InspirationNote[] = [];
  let current: InspirationNote | null = null;
  const bodyLines: string[] = [];

  const flush = () => {
    if (current) {
      current.body = bodyLines.join('\n').trim();
      notes.push(current);
    }
    current = null;
    bodyLines.length = 0;
  };

  for (const line of lines) {
    const m = HEADING_RE.exec(line);
    if (m) {
      flush();
      const rawTitle = m[2];
      const tags = [...rawTitle.matchAll(TAG_RE)].map((x) => x[1]);
      // 从标题行中剥离标签，得到纯标题
      const title = rawTitle.replace(TAG_RE, '').replace(/\s*·?\s*$/, '').trim();
      current = { timestamp: m[1], title, tags, body: '' };
    } else if (line.trim() === '---') {
      // 分隔线仅作视觉，不计入正文
      if (current) bodyLines.push('');
    } else if (current) {
      bodyLines.push(line);
    }
  }
  flush();
  return notes;
}

/**
 * 向月度文件内容追加一条便条，返回新的完整内容与新增便条。
 * 若原内容为空，则自动写入月度文件头。
 */
export function appendInspiration(
  md: string,
  note: { title: string; tags?: string[] },
  d = new Date(),
): { content: string; note: InspirationNote } {
  const stamp = formatStamp(d);
  const tags = note.tags ?? ['选题'];
  const tagStr = tags.length ? ' #' + tags.join(' #') : '';
  const block = `## ${stamp} · ${note.title}${tagStr}\n`;

  const trimmed = md.trim();
  let content: string;
  if (!trimmed) {
    content = monthHeader(d.getFullYear(), d.getMonth() + 1) + '\n' + block;
  } else {
    // 已有内容：补一个分隔线再追加，保持可读
    const sep = trimmed.endsWith('---') ? '\n' : '\n---\n\n';
    content = trimmed + sep + block;
  }

  const created: InspirationNote = {
    timestamp: stamp,
    title: note.title,
    tags,
    body: '',
  };
  return { content, note: created };
}
