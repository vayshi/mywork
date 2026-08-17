import { describe, it, expect } from 'vitest';
import {
  splitFrontmatter,
  parseTagsField,
  previewOf,
  buildNoteBody,
} from '@/utils/knowledgeMarkdown';

describe('splitFrontmatter', () => {
  /** 标准：frontmatter 与正文分离，key 字段保留。注意分隔符后的前导空行会保留在 body。 */
  it('splits frontmatter from body and keeps key field', () => {
    const md = '---\nkey: memo-1\ntitle: 标题\n---\n\n# 正文\n\n内容';
    const { fields, body } = splitFrontmatter(md);
    expect(fields).toEqual({ key: 'memo-1', title: '标题' });
    expect(body).toBe('\n# 正文\n\n内容');
  });

  /** 无 frontmatter 时返回空字段表与原文。 */
  it('returns empty fields and original body when no frontmatter', () => {
    const md = 'plain text';
    const { fields, body } = splitFrontmatter(md);
    expect(fields).toEqual({});
    expect(body).toBe('plain text');
  });

  /** CRLF 行尾与可选的结尾换行均能被正确解析。 */
  it('handles CRLF line endings and trailing newline after frontmatter', () => {
    const md = '---\r\nkey: memo-2\r\n---\r\nbody-line';
    const { fields, body } = splitFrontmatter(md);
    expect(fields).toEqual({ key: 'memo-2' });
    expect(body).toBe('body-line');
  });

  /** 空 frontmatter 块（`---\n---` 无内容）不被识别，按原文返回（实现如此）。 */
  it('treats empty frontmatter block as plain body', () => {
    const md = '---\n---\n\ncontent';
    const { fields, body } = splitFrontmatter(md);
    expect(fields).toEqual({});
    expect(body).toBe(md);
  });

  /** 无冒号的行（非 key:value）应被忽略而非报错。 */
  it('ignores lines without a colon inside frontmatter', () => {
    const md = '---\nkey: k\njust a line\n---\n\nbody';
    const { fields } = splitFrontmatter(md);
    expect(fields).toEqual({ key: 'k' });
  });
});

describe('parseTagsField', () => {
  it('parses JSON flow array (quoted elements)', () => {
    expect(parseTagsField('["a", "b", "c"]')).toEqual(['a', 'b', 'c']);
  });

  it('trims whitespace and drops empties in flow array', () => {
    expect(parseTagsField('[" a ", "", "b "]')).toEqual(['a', 'b']);
  });

  it('falls back to comma-separated string for unquoted flow array', () => {
    expect(parseTagsField('[a, b, c]')).toEqual(['[a', 'b', 'c]']);
  });

  it('parses plain comma-separated string', () => {
    expect(parseTagsField('x, y')).toEqual(['x', 'y']);
  });

  it('returns empty array for undefined or blank input', () => {
    expect(parseTagsField(undefined)).toEqual([]);
    expect(parseTagsField('')).toEqual([]);
    expect(parseTagsField('   ')).toEqual([]);
  });

  it('falls back to comma split on malformed JSON flow array', () => {
    expect(parseTagsField('[broken')).toEqual(['[broken']);
  });
});

describe('previewOf', () => {
  it('returns first non-empty line', () => {
    expect(previewOf('\n\n# Hello\n')).toBe('# Hello');
  });

  it('truncates long lines with ellipsis', () => {
    const long = 'x'.repeat(200);
    expect(previewOf(long)).toBe(`${'x'.repeat(120)}…`);
  });

  it('returns empty string when body is blank', () => {
    expect(previewOf('   \n\n')).toBe('');
  });

  it('respects custom max length', () => {
    expect(previewOf('abcdefgh', 4)).toBe('abcd…');
  });
});

describe('buildNoteBody', () => {
  it('writes frontmatter above body preserving key', () => {
    const md = buildNoteBody('# 正文', { key: 'memo-1', title: '标题' });
    expect(md).toBe('---\nkey: memo-1\ntitle: 标题\n---\n\n# 正文');
  });

  it('returns body as-is when no fields present', () => {
    expect(buildNoteBody('# 正文', {})).toBe('# 正文');
  });

  it('skips undefined field values but keeps empty strings', () => {
    const md = buildNoteBody('body', { key: 'k', title: '', tags: undefined });
    expect(md).toBe('---\nkey: k\ntitle: \n---\n\nbody');
  });
});
