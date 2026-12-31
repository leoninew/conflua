import { describe, expect, it } from "vitest";
import { createSSRApp, h } from "vue";
import { renderToString } from "vue/server-renderer";

import ActivityAssistantBlock from "@/domains/room/terminal/ActivityAssistantBlock.vue";
import ActivityTurnBlock from "@/domains/room/terminal/ActivityTurnBlock.vue";
import { createAppI18n } from "@/i18n";
import type { ActivityAssistantItem, ActivityTurn } from "@/services/memberTerminal";
import type { AgentRuntime } from "@/services/roomApi";

function makeAssistantItem(overrides: Partial<ActivityAssistantItem> = {}): ActivityAssistantItem {
  return {
    id: "assistant-1",
    kind: "assistant",
    turnId: "turn-1",
    itemId: "item-1",
    text: "Done.",
    status: "completed",
    startedAt: "2026-12-16T00:00:00Z",
    updatedAt: "2026-12-16T00:00:01Z",
    ...overrides,
  };
}

async function renderBlock(runtime?: AgentRuntime, locale: "zh-CN" | "en" = "zh-CN") {
  const app = createSSRApp({
    render: () =>
      h(ActivityAssistantBlock, {
        item: makeAssistantItem(),
        runtime,
      }),
  });
  app.use(createAppI18n(locale));
  return renderToString(app);
}

describe("ActivityAssistantBlock runtime identity", () => {
  it.each<[AgentRuntime, string, string]>([
    ["codex", "Codex", "M22.282 9.821"],
    ["antigravity", "Antigravity", "M19.94 20.59"],
    ["grok", "Grok Build", "M9.27 15.29"],
    ["claude", "Claude Code", "M14.77 10.40"],
  ])(
    "renders %s runtime icon and unified full name (%s)",
    async (runtime, expectedLabel, expectedPathPrefix) => {
      const html = await renderBlock(runtime, "zh-CN");
      expect(html).toContain(`<span>${expectedLabel}</span>`);
      expect(html).toContain(expectedPathPrefix);
      expect(html).not.toContain("助手回复");
    },
  );

  it("falls back to generic bot icon and assistant label when runtime is missing", async () => {
    const zhHtml = await renderBlock(undefined, "zh-CN");
    expect(zhHtml).toContain("<span>助手回复</span>");
    expect(zhHtml).toContain("lucide-bot");

    const enHtml = await renderBlock(undefined, "en");
    expect(enHtml).toContain("<span>Assistant</span>");
  });

  it("forwards runtime from ActivityTurnBlock to ActivityAssistantBlock", async () => {
    const turn: ActivityTurn = {
      turnId: "turn-1",
      implicit: false,
      prompt: "Check status",
      hasImages: false,
      status: "completed",
      startedAt: "2026-12-16T00:00:00Z",
      updatedAt: "2026-12-16T00:00:01Z",
      items: [makeAssistantItem()],
    };
    const app = createSSRApp({
      render: () =>
        h(ActivityTurnBlock, {
          turn,
          runtime: "antigravity",
          filterMode: "all",
          isItemExpanded: () => false,
        }),
    });
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    expect(html).toContain("<span>Antigravity</span>");
    expect(html).toContain("M19.94 20.59");
    expect(html).not.toContain("助手回复");
  });

  it("renders user icon inside the activity turn prompt header", async () => {
    const turn: ActivityTurn = {
      turnId: "turn-2",
      implicit: false,
      prompt: "Align rust toolchain",
      hasImages: false,
      status: "completed",
      startedAt: "2026-12-16T00:00:00Z",
      updatedAt: "2026-12-16T00:00:01Z",
      items: [],
    };
    const app = createSSRApp({
      render: () =>
        h(ActivityTurnBlock, {
          turn,
          filterMode: "all",
          isItemExpanded: () => false,
        }),
    });
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    expect(html).toContain('class="activity-turn-icon"');
    expect(html).toContain("Align rust toolchain");
  });
});
