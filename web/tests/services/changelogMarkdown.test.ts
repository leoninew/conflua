import { describe, expect, it } from "vitest";

import { renderChangelogMarkdown } from "@/services/changelogMarkdown";

describe("renderChangelogMarkdown", () => {
  it("returns empty string for empty input", () => {
    expect(renderChangelogMarkdown(null)).toBe("");
    expect(renderChangelogMarkdown("   ")).toBe("");
  });

  it("renders markdown headings, lists, and external links safely", () => {
    const html = renderChangelogMarkdown(
      [
        "## 中文",
        "",
        "- 优化设置页关于区域 [Release](https://github.com/leoninew/conflua/releases)",
        "- 过滤 <script>alert(1)</script> 原始标签",
      ].join("\n"),
    );

    expect(html).toContain("<h2>中文</h2>");
    expect(html).toContain("<ul>");
    expect(html).toContain('target="_blank"');
    expect(html).toContain('rel="noopener noreferrer"');
    expect(html).not.toContain("<script>");
    expect(html).toContain("&lt;script&gt;alert(1)&lt;/script&gt;");
  });
});
