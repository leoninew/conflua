import { createPinia, setActivePinia } from "pinia";
import { beforeEach, describe, expect, it } from "vitest";
import { createSSRApp, h } from "vue";
import { renderToString } from "vue/server-renderer";

import MemberPanel from "@/domains/room/MemberPanel.vue";
import { createAppI18n } from "@/i18n";

import { roomFixture } from "../../fixtures/room";

async function renderMemberPanel(readonly: boolean): Promise<string> {
  const snapshot = roomFixture();
  snapshot.members[1]!.presence = "offline";
  const app = createSSRApp({
    render: () =>
      h(MemberPanel, {
        readonly,
        snapshot,
        channelId: "channel-1",
        busy: false,
        interruptingMemberIds: [],
        resumingMemberIds: [],
      }),
  });
  app.use(createPinia());
  app.use(createAppI18n("zh-CN"));
  return renderToString(app);
}

describe("MemberPanel presence visibility", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
  });

  it("renders agent member status labels in active channels", async () => {
    const html = await renderMemberPanel(false);
    expect(html).toContain("前端 Worker");
    expect(html).toContain("后端 Worker");
    expect(html).toContain("sidebar-member-status");
    expect(html).toContain("忙碌");
    expect(html).toContain("离线");
    expect(html).toContain("空闲");
  });

  it("omits agent member status labels in archived readonly channels", async () => {
    const html = await renderMemberPanel(true);
    expect(html).toContain("前端 Worker");
    expect(html).toContain("后端 Worker");
    expect(html).not.toContain("sidebar-member-status");
    expect(html).not.toContain("sidebar-member-controls");
    expect(html).not.toContain("忙碌");
    expect(html).not.toContain("离线");
    expect(html).not.toContain("空闲");
  });
});
