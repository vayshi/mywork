import { describe, it, expect } from 'vitest';
import { renderMarkdownToHtml } from '@/utils/markdownPreview';

describe('renderMarkdownToHtml', () => {
  it('renders heading, bold, list and code blocks', () => {
    const html = renderMarkdownToHtml('# 标题\n\n**加粗**\n\n- 项目一\n- 项目二\n\n```ts\nconst a = 1;\n```');
    expect(html).toContain('<h1>标题</h1>');
    expect(html).toContain('<strong>加粗</strong>');
    expect(html).toContain('<ul>\n<li>项目一</li>\n<li>项目二</li>\n</ul>');
    expect(html).toContain('<pre><code>const a = 1;</code></pre>');
  });

  it('escapes HTML to prevent XSS injection', () => {
    const html = renderMarkdownToHtml('<script>alert(1)</script>');
    expect(html).not.toContain('<script>');
    expect(html).toContain('&lt;script&gt;');
  });

  it('renders safe http/https/mailto links with rel=noopener noreferrer', () => {
    const html = renderMarkdownToHtml('[官网](https://example.com) [mail](mailto:a@b.com)');
    expect(html).toContain('<a href="https://example.com" rel="noopener noreferrer">官网</a>');
    expect(html).toContain('<a href="mailto:a@b.com" rel="noopener noreferrer">mail</a>');
  });

  it('downgrades javascript: URLs to #', () => {
    const html = renderMarkdownToHtml('[危险](javascript:alert(1))');
    expect(html).toContain('<a href="#" rel="noopener noreferrer">危险</a>');
    expect(html).not.toContain('javascript:');
  });

  it('downgrades protocol-relative URLs (//evil.com) to #', () => {
    // 协议相对 URL 会继承当前页面协议发起外部请求，视为不安全
    const html = renderMarkdownToHtml('[外链](//evil.com/steal)');
    expect(html).toContain('<a href="#" rel="noopener noreferrer">外链</a>');
    expect(html).not.toContain('evil.com');
  });

  it('keeps relative paths and anchors as-is', () => {
    const html = renderMarkdownToHtml('[相对](/docs/guide) [锚点](#section-1)');
    expect(html).toContain('<a href="/docs/guide" rel="noopener noreferrer">相对</a>');
    expect(html).toContain('<a href="#section-1" rel="noopener noreferrer">锚点</a>');
  });

  it('escapes special chars inside href values', () => {
    const html = renderMarkdownToHtml('[查询](https://example.com/search?a=1&b=2)');
    expect(html).toContain('href="https://example.com/search?a=1&amp;b=2"');
  });
});
