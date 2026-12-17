import { describe, expect, it, vi } from "vitest";
import { createSSRApp, h } from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";

vi.mock("@/components/AppIcon.vue", () => ({
  default: {
    name: "AppIcon",
    props: { name: { type: String, required: true } },
    render(this: { name: string }) {
      return h("span", { "data-icon": this.name });
    },
  },
}));

vi.mock("@/components/AppSpinner.vue", () => ({
  default: {
    name: "AppSpinner",
    render() {
      return h("span", { "data-spinner": "true" });
    },
  },
}));

import RoomConnectionBanner from "@/domains/room/RoomConnectionBanner.vue";

async function renderBanner(props: {
  offline: boolean;
  reconnecting: boolean;
  reconnected: boolean;
  busy?: boolean;
}): Promise<string> {
  const app = createSSRApp({
    render: () => h(RoomConnectionBanner, props),
  });
  app.use(createAppI18n("zh-CN"));
  return renderToString(app);
}

describe("RoomConnectionBanner", () => {
  it("renders nothing when online, connected, and not recently reconnected", async () => {
    const html = await renderBanner({
      offline: false,
      reconnecting: false,
      reconnected: false,
    });
    expect(html).toBe("<!---->");
  });

  it("enforces priority offline > reconnecting > reconnected", async () => {
    const offlinePriority = await renderBanner({
      offline: true,
      reconnecting: true,
      reconnected: true,
    });
    expect(offlinePriority).toContain('role="status"');
    expect(offlinePriority).toContain('aria-live="polite"');
    expect(offlinePriority).toContain("is-offline");
    expect(offlinePriority).toContain('data-icon="wifi-off"');
    expect(offlinePriority).toContain("网络已断开，恢复后将自动同步新消息。");
    expect(offlinePriority).toContain("重试");

    const reconnectingPriority = await renderBanner({
      offline: false,
      reconnecting: true,
      reconnected: true,
      busy: true,
    });
    expect(reconnectingPriority).toContain("is-reconnecting");
    expect(reconnectingPriority).toContain('data-spinner="true"');
    expect(reconnectingPriority).toContain("实时连接已断开，正在尝试重新连接…");
    expect(reconnectingPriority).toContain("立即重连");
    expect(reconnectingPriority).toContain("disabled");

    const reconnectedOnly = await renderBanner({
      offline: false,
      reconnecting: false,
      reconnected: true,
    });
    expect(reconnectedOnly).toContain("is-reconnected");
    expect(reconnectedOnly).toContain('data-icon="check"');
    expect(reconnectedOnly).toContain("网络已恢复，已同步最新消息。");
    expect(reconnectedOnly).not.toContain("<button");
  });
});
