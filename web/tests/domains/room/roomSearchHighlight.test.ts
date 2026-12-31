import { createPinia, setActivePinia } from "pinia";
import { describe, expect, it, vi } from "vitest";
import { createRenderer, h, nextTick, ref, ssrContextKey, type Component, type VNode } from "vue";

import { createAppI18n } from "@/i18n";
import { renderMessage } from "@/domains/room/messageMarkdown";
import * as searchHighlight from "@/domains/room/roomSearchHighlight";
import {
  buildSearchSnippet,
  normalizeSearchPreviewText,
  splitHighlightSegments,
} from "@/domains/room/roomSearchHighlight";
import RoomSearchPanel from "@/domains/room/RoomSearchPanel.vue";
import type { RoomMessage } from "@/services/roomApi";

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

  it("caches RoomSearchPanel snippet computations across load-more batches and invalidates on keyword change", async () => {
    const spy = vi.spyOn(searchHighlight, "buildSearchSnippet");
    const makeMsg = (id: string, seq: number, content: string): RoomMessage => ({
      id,
      publicationId: `pub-${id}`,
      seq,
      senderId: "m-1",
      senderName: "Alice",
      content,
      mentionedMemberIds: [],
      recipientIds: [],
      replyToMessageId: null,
      createdAt: "2026-12-31T00:00:00Z",
      deliveries: [],
    });

    const results = ref<RoomMessage[]>([
      makeMsg("m-1", 1, "first needle match"),
      makeMsg("m-2", 2, "second needle match"),
    ]);
    const keyword = ref("needle");
    let setupState: Record<string, unknown> | undefined;

    const renderer = createRenderer<Record<string, unknown>, Record<string, unknown>>({
      patchProp: () => undefined,
      insert: () => undefined,
      remove: () => undefined,
      createElement: () => ({}),
      createText: () => ({}),
      createComment: () => ({}),
      setText: () => undefined,
      setElementText: () => undefined,
      parentNode: () => null,
      nextSibling: () => null,
    });

    const PanelForMount = {
      ...RoomSearchPanel,
      ssrRender: undefined,
      render() {
        return h("div");
      },
    } as unknown as Component;

    const app = renderer.createApp({
      render: () =>
        h(PanelForMount, {
          open: true,
          keyword: keyword.value,
          results: results.value,
          members: [],
          loading: false,
          loadingMore: false,
          error: null,
          hasMore: true,
          onVnodeMounted: (vnode: VNode) => {
            setupState = (vnode.component as unknown as { setupState?: Record<string, unknown> })
              ?.setupState;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    const pinia = createPinia();
    setActivePinia(pinia);
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount({});

    const initialRows = setupState!.rows as Array<{ message: RoomMessage }>;
    expect(initialRows).toHaveLength(2);
    expect(spy).toHaveBeenCalledTimes(2);

    // Load more appends m-3: m-1 and m-2 hit snippet cache, only m-3 computes!
    results.value = [...results.value, makeMsg("m-3", 3, "third needle match")];
    await nextTick();
    expect((setupState!.rows as Array<{ message: RoomMessage }>).length).toBe(3);
    expect(spy).toHaveBeenCalledTimes(3);

    // Changing keyword clears cache and recomputes all 3
    keyword.value = "match";
    await nextTick();
    expect((setupState!.rows as Array<{ message: RoomMessage }>).length).toBe(3);
    expect(spy).toHaveBeenCalledTimes(6);

    app.unmount();
    spy.mockRestore();
  });
});
