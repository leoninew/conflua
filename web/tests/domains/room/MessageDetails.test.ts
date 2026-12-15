import { createPinia } from "pinia";
import { describe, expect, it } from "vitest";
import { createSSRApp, h } from "vue";
import { renderToString } from "vue/server-renderer";

import MessageDetails from "@/domains/room/MessageDetails.vue";
import { createAppI18n } from "@/i18n";
import type { Channel } from "@/services/channelApi";

async function renderChannelDetails(channel: Channel, locale: "zh-CN" | "en" = "zh-CN") {
  const app = createSSRApp({
    render: () =>
      h(MessageDetails, {
        roomId: "room-1",
        channelId: channel.id,
        channel,
        members: [],
        sessions: [],
      }),
  });
  app.use(createPinia());
  app.use(createAppI18n(locale));
  return renderToString(app);
}

function makeChannel(overrides: Partial<Channel> = {}): Channel {
  return {
    id: "ch-1",
    roomId: "room-1",
    name: "Feature",
    description: "Worktree feature channel",
    workingPath: "D:/work/conflua-feature",
    isDefault: false,
    status: "active",
    workspaceKind: "worktree",
    branch: "conflua/feature",
    baseBranch: "develop",
    baseCommit: "8b5c02f",
    createdAt: null,
    ...overrides,
  };
}

describe("MessageDetails channel worktree metadata", () => {
  it("renders working directory, branch, and base branch for a worktree channel", async () => {
    const html = await renderChannelDetails(makeChannel());
    expect(html).toContain("工作目录");
    expect(html).toContain("D:/work/conflua-feature");
    expect(html).toContain("分支");
    expect(html).toContain("conflua/feature");
    expect(html).toContain("基准分支");
    expect(html).toContain("develop");
  });

  it("hides base branch row when baseBranch is null or empty on a legacy worktree channel", async () => {
    const html = await renderChannelDetails(makeChannel({ baseBranch: null }));
    expect(html).toContain("分支");
    expect(html).toContain("conflua/feature");
    expect(html).not.toContain("基准分支");
  });

  it("does not render working directory, branch, or base branch for an ordinary channel", async () => {
    const html = await renderChannelDetails(
      makeChannel({
        workspaceKind: "existing",
        workingPath: "D:/work/conflua",
        branch: "develop",
        baseBranch: "main",
      }),
    );
    expect(html).not.toContain("工作目录");
    expect(html).not.toContain("分支");
    expect(html).not.toContain("基准分支");
  });
});
