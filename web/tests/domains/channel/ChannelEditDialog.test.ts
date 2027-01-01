import { createPinia } from "pinia";
import { describe, expect, it, vi } from "vitest";
import { createSSRApp, h, ref, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import type { Channel } from "@/services/channelApi";

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  return {
    ...actual,
    DialogRoot: (props: { open?: boolean }, { slots }: SetupContext) =>
      props.open ? h("div", { "data-dialog-open": "true" }, slots.default?.()) : null,
    DialogPortal: passthrough,
    DialogOverlay: (_props: Record<string, unknown>, { attrs }: SetupContext) =>
      h("div", { class: attrs.class }),
    DialogContent: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { role: "dialog", class: attrs.class }, slots.default?.()),
    DialogTitle: (_props: Record<string, unknown>, { slots }: SetupContext) =>
      h("h2", slots.default?.()),
    DialogClose: passthrough,
    DialogTrigger: passthrough,
    CheckboxRoot: passthrough,
    CheckboxIndicator: passthrough,
  };
});

vi.mock("@/components/AppIcon.vue", () => ({
  default: (props: { name: string }, { attrs }: SetupContext) =>
    h("span", { ...attrs, "data-icon": props.name }),
}));

vi.mock("@/domains/channel/useChannelCreation", () => ({
  useChannelCreation: () => ({
    name: ref("Feature"),
    description: ref("Channel notes"),
    useWorktree: ref(false),
    worktreeName: ref(""),
    baseBranch: ref(""),
    worktreeContext: ref(null),
    step: ref("idle"),
    channelId: ref<string | undefined>(undefined),
    error: ref<string | undefined>(undefined),
    busy: ref(false),
    reset: vi.fn(),
    abortWorktreeContext: vi.fn(),
    submit: vi.fn(),
    lookup: vi.fn(),
  }),
}));

import ChannelCreateDialog from "@/domains/channel/ChannelCreateDialog.vue";
import ChannelEditDialog from "@/domains/channel/ChannelEditDialog.vue";

function makeChannel(overrides: Partial<Channel> = {}): Channel {
  return {
    id: "ch-1",
    roomId: "room-1",
    name: "Release",
    description: "Track release milestones",
    workingPath: "/tmp/conflua",
    isDefault: false,
    status: "active",
    workspaceKind: "existing",
    createdAt: null,
    ...overrides,
  };
}

describe("Channel create and edit dialogs clearDescription i18n", () => {
  it.each([
    ["zh-CN", "清空频道描述"],
    ["en", "Clear channel description"],
  ] as const)("renders localized clearDescription label in %s", async (locale, expectedLabel) => {
    const editApp = createSSRApp({
      render: () =>
        h(ChannelEditDialog, {
          channel: makeChannel(),
          saving: false,
          error: null,
        }),
    });
    editApp.use(createAppI18n(locale));
    const editHtml = await renderToString(editApp);

    expect(editHtml).toContain(`aria-label="${expectedLabel}"`);
    expect(editHtml).toContain(`title="${expectedLabel}"`);
    expect(editHtml).not.toContain("channel.clearDescription");

    const createApp = createSSRApp({
      render: () =>
        h(ChannelCreateDialog, {
          open: true,
          roomId: "room-1",
          sourceChannelId: "ch-default",
        }),
    });
    createApp.use(createPinia());
    createApp.use(createAppI18n(locale));
    const createHtml = await renderToString(createApp);

    expect(createHtml).toContain(`aria-label="${expectedLabel}"`);
    expect(createHtml).toContain(`title="${expectedLabel}"`);
    expect(createHtml).not.toContain("setup.clearDescription");
    expect(createHtml).not.toContain("channel.clearDescription");
  });
});
