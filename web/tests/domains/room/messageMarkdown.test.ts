import { describe, expect, it } from "vitest";

import { renderMessage } from "@/domains/room/messageMarkdown";

describe("messageMarkdown", () => {
  it("wraps fenced code blocks with language header and copy button", () => {
    const rendered = renderMessage("```typescript\nconst ok = true;\n```", [], {
      copyCodeLabel: "复制",
      copyCodeAriaLabel: "复制代码块",
    });

    expect(rendered.html).toContain('<div class="message-code-block" data-code-lang="ts">');
    expect(rendered.html).toContain('<div class="message-code-header">');
    expect(rendered.html).toContain('<span class="message-code-lang">ts</span>');
    expect(rendered.html).toContain(
      '<button type="button" class="message-code-copy" data-code-copy="true" aria-label="复制代码块">',
    );
    expect(rendered.html).toContain('<span class="message-code-copy-label">复制</span>');
    expect(rendered.html).toContain('<pre><code class="language-ts">');
    expect(rendered.html).toContain('<span class="code-tok-keyword">const</span>');
  });

  it("renders empty language label while keeping copy button for unlabeled fence and indented code blocks", () => {
    const fenceRendered = renderMessage("```\nplain text\n```");
    expect(fenceRendered.html).toContain('<div class="message-code-block" data-code-lang="">');
    expect(fenceRendered.html).toContain('<span class="message-code-lang"></span>');
    expect(fenceRendered.html).toContain('data-code-copy="true"');
    expect(fenceRendered.html).toContain("<pre><code>plain text\n</code></pre>");

    const indentedRendered = renderMessage("    const x = 1;");
    expect(indentedRendered.html).toContain('<div class="message-code-block" data-code-lang="">');
    expect(indentedRendered.html).toContain('<span class="message-code-lang"></span>');
    expect(indentedRendered.html).toContain('data-code-copy="true"');
    expect(indentedRendered.html).toContain("<pre><code>const x = 1;\n</code></pre>");
  });

  it("escapes copy labels and language tags safely", () => {
    const rendered = renderMessage("```ts\nconst a = 1;\n```", [], {
      copyCodeLabel: "<Copy>",
      copyCodeAriaLabel: '"Copy"',
    });

    expect(rendered.html).toContain('aria-label="&quot;Copy&quot;"');
    expect(rendered.html).toContain('<span class="message-code-copy-label">&lt;Copy&gt;</span>');
  });
});
