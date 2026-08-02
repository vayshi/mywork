/**
 * 纯函数：将 Markdown 源码渲染为 HTML 字符串，供编辑器预览使用。
 *
 * 安全策略（防 XSS）：
 * 1. 先对全文做 HTML 实体转义，再解析块级/行内语法；
 * 2. 链接 URL 仅允许 http/https/mailto 及相对路径/锚点，其余降级为 `#`。
 *
 * 与记忆模块 KnowledgeView.renderMarkdown（React 元素版，支持 wikilink）不同，
 * 这里是「字符串版」，用于 dangerouslySetInnerHTML 预览场景。
 */
export function renderMarkdownToHtml(md: string): string {
  const escapeHtml = (s: string) =>
    s.replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;')
      .replace(/'/g, '&#39;');

  /** 校验 URL 协议，只允许 http/https/mailto 及相对路径 */
  const isSafeUrl = (url: string): boolean => {
    const trimmed = url.trim().toLowerCase();
    if (trimmed.startsWith('http:') || trimmed.startsWith('https:') || trimmed.startsWith('mailto:')) return true;
    // 协议相对 URL（//evil.com）会继承当前页面协议发起外部请求，一律拒绝
    if (trimmed.startsWith('//')) return false;
    return !trimmed.includes(':') || trimmed.startsWith('#');
  };

  const escaped = escapeHtml(md);
  const lines = escaped.split('\n');
  const out: string[] = [];
  let inUl = false;
  let inCode = false;
  let codeBuf: string[] = [];

  /** 关闭当前无序列表（如果开着） */
  const closeUl = () => {
    if (inUl) { out.push('</ul>'); inUl = false; }
  };

  for (const raw of lines) {
    const line = raw.replace(/\r$/, '');

    // 代码块围栏
    if (line.startsWith('```')) {
      if (inCode) {
        out.push(`<pre><code>${codeBuf.join('\n')}</code></pre>`);
        codeBuf = [];
        inCode = false;
      } else {
        closeUl();
        inCode = true;
      }
      continue;
    }
    if (inCode) { codeBuf.push(line); continue; }

    // 分割线
    if (/^---+$/.test(line.trim())) { closeUl(); out.push('<hr>'); continue; }

    // 标题
    const h = line.match(/^(#{1,6})\s+(.*)$/);
    if (h) {
      closeUl();
      const level = h[1].length;
      out.push(`<h${level}>${h[2]}</h${level}>`);
      continue;
    }

    // 引用
    if (line.startsWith('&gt; ')) { closeUl(); out.push(`<blockquote><p>${line.slice(5)}</p></blockquote>`); continue; }

    // 无序列表
    if (/^\s*[-*+]\s+/.test(line)) {
      if (!inUl) { out.push('<ul>'); inUl = true; }
      out.push(`<li>${line.replace(/^\s*[-*+]\s+/, '')}</li>`);
      continue;
    }
    closeUl();

    // 空行跳过（段落间距由 CSS 控制）
    if (line.trim() === '') continue;

    // 普通段落
    let processed = line;
    processed = processed.replace(/\*\*(.+?)\*\*/g, '<strong>$1</strong>');
    processed = processed.replace(/\*(.+?)\*/g, '<em>$1</em>');
    processed = processed.replace(/`(.+?)`/g, '<code>$1</code>');
    processed = processed.replace(/\[(.+?)\]\((.+?)\)/g, (_m, p1, p2) =>
      isSafeUrl(p2)
        ? `<a href="${p2}" rel="noopener noreferrer">${p1}</a>`
        : `<a href="#" rel="noopener noreferrer">${p1}</a>`,
    );
    out.push(`<p>${processed}</p>`);
  }

  closeUl();
  if (inCode && codeBuf.length > 0) {
    out.push(`<pre><code>${codeBuf.join('\n')}</code></pre>`);
  }
  return out.join('\n');
}
