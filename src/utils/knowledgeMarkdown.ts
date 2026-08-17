/**
 * 知识笔记 Markdown 工具：frontmatter 拆/合。
 *
 * 后端 flowix-core 把每篇笔记存为 `<vault>/<filename>.md`，文件头部自动注入
 * YAML frontmatter，其中 `key` 字段是笔记主键（= Memo.id）。前端编辑时：
 * - 加载：拆出 frontmatter，仅把正文交给 CodeMirror 编辑器；`key` 内部保存，不暴露成可编辑字段。
 * - 保存：用保留的 frontmatter（至少含 `key`）重新拼回完整 .md 写回磁盘（真值）。
 *
 * 这里只做轻量 YAML 解析（key/title/tags 等扁平字段），足以支撑里程碑 T3；
 * 不追求完整 YAML 语法。
 */

/** 拆出的 frontmatter 字段表（均为字符串值）与正文。 */
export interface SplitFrontmatter {
  /** 扁平 frontmatter 字段（key/title/tags/...）。无 frontmatter 时为空对象。 */
  fields: Record<string, string>;
  /** 去掉 frontmatter 后的 Markdown 正文。 */
  body: string;
}

const FRONTMATTER_RE = /^---\r?\n([\s\S]*?)\r?\n---\r?\n?/;

/** 从 Markdown 原文拆出 frontmatter 与正文。无 frontmatter 时返回空字段表与原文。 */
export function splitFrontmatter(md: string): SplitFrontmatter {
  const m = md.match(FRONTMATTER_RE);
  if (!m) return { fields: {}, body: md };
  const fields: Record<string, string> = {};
  for (const line of m[1].split('\n')) {
    const idx = line.indexOf(':');
    if (idx > 0) {
      const k = line.slice(0, idx).trim();
      const v = line.slice(idx + 1).trim();
      if (k) fields[k] = v;
    }
  }
  return { fields, body: md.slice(m[0].length) };
}

/** 把 tags 字段解析为字符串数组（支持 YAML flow 数组 `[a, b]` 或逗号分隔）。 */
export function parseTagsField(raw: string | undefined): string[] {
  if (!raw) return [];
  const trimmed = raw.trim();
  if (trimmed.startsWith('[') && trimmed.endsWith(']')) {
    try {
      const arr = JSON.parse(trimmed);
      if (Array.isArray(arr)) return arr.map((x) => String(x).trim()).filter(Boolean);
    } catch {
      /* 退化到逗号分割 */
    }
  }
  return trimmed
    .split(',')
    .map((s) => s.trim())
    .filter(Boolean);
}

/** 取正文首行非空内容作为列表预览。 */
export function previewOf(body: string, max = 120): string {
  const line = body
    .split('\n')
    .map((l) => l.trim())
    .find((l) => l.length > 0);
  if (!line) return '';
  return line.length > max ? `${line.slice(0, max)}…` : line;
}

/**
 * 用 frontmatter 字段 + Markdown 正文拼回完整 .md。至少保留 `key`。
 * @param body  Markdown 正文（不含 frontmatter）
 * @param fields frontmatter 字段表（含 key）
 */
export function buildNoteBody(body: string, fields: Record<string, string | undefined>): string {
  const keys = Object.keys(fields).filter((k) => k && fields[k] !== undefined);
  if (keys.length === 0) return body;
  const fm = keys.map((k) => `${k}: ${fields[k]}`).join('\n');
  return `---\n${fm}\n---\n\n${body}`;
}
