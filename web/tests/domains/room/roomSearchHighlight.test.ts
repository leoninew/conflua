import { describe, expect, it } from "vitest";

import { renderMessage } from "@/domains/room/messageMarkdown";
import {
  buildSearchSnippet,
  normalizeSearchPreviewText,
  splitHighlightSegments,
} from "@/domains/room/roomSearchHighlight";

describe("roomSearchHighlight", () => {
  it("splits text into case-insensitive highlight segments and escapes regex metacharacters", () => {
    expect(splitHighlightSegments("Check foo.bar and FOO.BAR()", "foo.bar")).toEqual([
      { text: "Check ", match: false },
      { text: "foo.bar", match: true },
      { text: " and ", match: false },
      { text: "FOO.BAR", match: true },
      { text: "()", match: false },
    ]);
    expect(splitHighlightSegments("Hello", "   ")).toEqual([{ text: "Hello", match: false }]);
  });

  it("extracts a compact snippet centered around the first match with ellipses", () => {
    const longText = `${"alpha ".repeat(20)}TargetKeyword appears in the middle${" omega".repeat(20)}`;
    const segments = buildSearchSnippet(longText, [], "targetkeyword", {
      maxLength: 70,
      contextBefore: 16,
    });
    const combined = segments.map((segment) => segment.text).join("");

    expect(combined.startsWith("…")).toBe(true);
    expect(combined.endsWith("…")).toBe(true);
    expect(segments.some((segment) => segment.match && segment.text === "TargetKeyword")).toBe(
      true,
    );
  });

  it("normalizes markdown links, images, and skill chips into readable preview text", () => {
    const preview = normalizeSearchPreviewText(
      "Run [dev-check](skill:dev-check) and inspect [docs](https://example.com/foo) ![shot](/api/img.png)",
      [{ type: "skill", id: "dev-check", name: "dev-check" }],
      "[图片]",
    );
    expect(preview).toBe("Run /dev-check and inspect docs [shot]");
  });

  it("highlights markdown text and code safely without breaking URLs, images, skills, or escaping HTML", () => {
    const rendered = renderMessage(
      'See [token](https://example.com/token?x=1) and `token` and <script>token</script>\n```ts\nconst token = "<tag>";\n```',
      [],
      { highlightKeyword: "token" },
    );

    expect(rendered.html).toContain('href="https://example.com/token?x=1"');
    expect(rendered.html).toContain('><mark class="search-highlight">token</mark></a>');
    expect(rendered.html).toContain('<code><mark class="search-highlight">token</mark></code>');
    expect(rendered.html).toContain("&lt;script&gt;");
    expect(rendered.html).not.toContain("<script>");
    expect(rendered.html).toContain('<span class="code-tok-keyword">const</span>');
    expect(rendered.html).toContain(' <mark class="search-highlight">token</mark> = ');
    expect(rendered.html).toContain(
      '<span class="code-tok-string">&quot;&lt;tag&gt;&quot;</span>;',
    );
    expect(rendered.html).not.toContain("<tag>");
  });

  it("supports multi-term highlighting with longest-first priority and clean pure-filter snippets", () => {
    expect(splitHighlightSegments("foo bar and foo", ["foo", "foo bar"])).toEqual([
      { text: "foo bar", match: true },
      { text: " and ", match: false },
      { text: "foo", match: true },
    ]);

    const pureSnippet = buildSearchSnippet(`${"alpha ".repeat(30)}tail`, [], [], {
      maxLength: 40,
    });
    expect(pureSnippet).toHaveLength(1);
    expect(pureSnippet[0]!.match).toBe(false);
    expect(pureSnippet[0]!.text.endsWith("…")).toBe(true);

    const multiLongText = `${"prefix ".repeat(15)}beta appears before alpha${" suffix".repeat(15)}`;
    const multiSnippet = buildSearchSnippet(multiLongText, [], ["alpha", "beta"], {
      maxLength: 60,
      contextBefore: 10,
    });
    expect(multiSnippet.some((segment) => segment.match && segment.text === "beta")).toBe(true);
    expect(multiSnippet.some((segment) => segment.match && segment.text === "alpha")).toBe(true);

    const rendered = renderMessage("Check alpha and <script>beta</script>", [], {
      highlightKeyword: ["alpha", "beta"],
    });
    expect(rendered.html).toContain('<mark class="search-highlight">alpha</mark>');
    expect(rendered.html).toContain(
      '&lt;script&gt;<mark class="search-highlight">beta</mark>&lt;/script&gt;',
    );
  });
});
