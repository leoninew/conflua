import { describe, expect, it } from "vitest";

import { renderActivityMarkdown } from "@/domains/room/terminal/activityMarkdown";

describe("activityMarkdown", () => {
  it("returns empty string for blank or missing content", () => {
    expect(renderActivityMarkdown(undefined)).toBe("");
    expect(renderActivityMarkdown(null)).toBe("");
    expect(renderActivityMarkdown("   \n\t  ")).toBe("");
  });

  it("escapes raw HTML tags and blocks unsafe javascript links to prevent XSS", () => {
    const html = renderActivityMarkdown(
      '<script>alert(1)</script>\n<img src=x onerror="alert(2)">\n[bad](javascript:alert(3))',
    );
    expect(html).not.toContain("<script>");
    expect(html).not.toContain("<img ");
    expect(html).not.toContain('href="javascript:');
    expect(html).toContain("&lt;script&gt;alert(1)&lt;/script&gt;");
    expect(html).toContain("&lt;img ");
  });

  it("renders headings, lists, fenced code blocks, line breaks, and external links safely", () => {
    const html = renderActivityMarkdown(
      [
        "## Summary",
        "Line 1",
        "Line 2",
        "",
        "- Item A",
        "- Item B with `inline()`",
        "",
        "```ts",
        "const ok = true;",
        "```",
        "",
        "[Docs](https://example.com/docs)",
      ].join("\n"),
    );

    expect(html).toContain("<h2>Summary</h2>");
    expect(html).toContain("Line 1<br>\nLine 2");
    expect(html).toContain("<ul>");
    expect(html).toContain("<code>inline()</code>");
    expect(html).toContain('<pre><code class="language-ts">const ok = true;\n</code></pre>');
    expect(html).toContain(
      '<a href="https://example.com/docs" target="_blank" rel="noopener noreferrer">Docs</a>',
    );
  });
});
