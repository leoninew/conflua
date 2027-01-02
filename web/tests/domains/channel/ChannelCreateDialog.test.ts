import { createPinia, setActivePinia } from "pinia";
import { describe, expect, it, vi } from "vitest";
import { createSSRApp, h, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();
  return {
    ...actual,
    DialogRoot: (props: { open?: boolean }, { slots }: SetupContext) =>
      props.open ? h("div", { role: "dialog" }, slots.default?.()) : null,
    DialogPortal: passthrough,
    DialogOverlay: () => null,
    DialogContent: (_props: Record<string, unknown>, { slots }: SetupContext) =>
      h("div", { class: "dialog-content" }, slots.default?.()),
    DialogTitle: (_props: Record<string, unknown>, { slots }: SetupContext) =>
      h("h2", slots.default?.()),
    DialogClose: passthrough,
    CheckboxRoot: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("button", { type: "button", role: "checkbox", ...attrs }, slots.default?.()),
    CheckboxIndicator: passthrough,
  };
});

import ChannelCreateDialog from "@/domains/channel/ChannelCreateDialog.vue";
import { createAppI18n } from "@/i18n";
import { channelCacheKey } from "@/services/cacheKeys";
import { useRoomsStore } from "@/stores/rooms";

describe("ChannelCreateDialog direct room guard", () => {
  it("hides the Git worktree option for built-in direct rooms and keeps it for regular projects", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const roomsStore = useRoomsStore(pinia);
    roomsStore.rooms = [
      {
        id: "direct-1",
        name: "Chats",
        roomKind: "direct",
        workspacePath: "/home/alice/.conflua/chats",
        rawWorkspacePath: "/home/alice/.conflua/chats",
        description: "",
      },
      {
        id: "project-1",
        name: "Conflua",
        roomKind: "project",
        workspacePath: "/home/alice/conflua",
        rawWorkspacePath: "/home/alice/conflua",
        description: "",
      },
    ];

    const i18n = createAppI18n("zh-CN");
    const directApp = createSSRApp({
      render: () =>
        h(ChannelCreateDialog, {
          open: true,
          roomId: "direct-1",
          sourceChannelId: "ch-1",
        }),
    });
    directApp.use(pinia);
    directApp.use(i18n);
    const directHtml = await renderToString(directApp);
    expect(directHtml).not.toContain("channel-worktree-option");
    expect(directHtml).not.toContain(i18n.global.t("channel.worktreeOption"));

    const projectApp = createSSRApp({
      render: () =>
        h(ChannelCreateDialog, {
          open: true,
          roomId: "project-1",
          sourceChannelId: "ch-2",
        }),
    });
    projectApp.use(pinia);
    projectApp.use(i18n);
    const projectHtml = await renderToString(projectApp);
    expect(projectHtml).toContain("channel-worktree-option");
    expect(projectHtml).toContain(i18n.global.t("channel.worktreeOption"));
  });

  it("applies worktree prefill in project rooms, ignores it in direct rooms, and preserves unknown recovery state", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const roomsStore = useRoomsStore(pinia);
    roomsStore.rooms = [
      {
        id: "direct-1",
        name: "Chats",
        roomKind: "direct",
        workspacePath: "/home/alice/.conflua/chats",
        rawWorkspacePath: "/home/alice/.conflua/chats",
        description: "",
      },
      {
        id: "project-1",
        name: "Conflua",
        roomKind: "project",
        workspacePath: "/home/alice/conflua",
        rawWorkspacePath: "/home/alice/conflua",
        description: "",
      },
    ];
    const i18n = createAppI18n("en");

    // 1. Project room applies useWorktree + baseBranch + worktreeName prefill
    const prefilledApp = createSSRApp({
      render: () =>
        h(ChannelCreateDialog, {
          open: true,
          roomId: "project-1",
          sourceChannelId: "ch-2",
          prefill: {
            useWorktree: true,
            baseBranch: "feat/collab",
            worktreeName: "collab-wt",
          },
        }),
    });
    prefilledApp.use(pinia);
    prefilledApp.use(i18n);
    const prefilledHtml = await renderToString(prefilledApp);
    expect(prefilledHtml).toContain('id="channel-worktree-base-branch"');
    expect(prefilledHtml).toContain('value="feat/collab"');
    expect(prefilledHtml).toContain('id="channel-worktree-name"');
    expect(prefilledHtml).toContain('value="collab-wt"');

    // 2. Direct room ignores prefill and keeps worktree controls hidden
    const directPrefillApp = createSSRApp({
      render: () =>
        h(ChannelCreateDialog, {
          open: true,
          roomId: "direct-1",
          sourceChannelId: "ch-1",
          prefill: {
            useWorktree: true,
            baseBranch: "feat/collab",
          },
        }),
    });
    directPrefillApp.use(pinia);
    directPrefillApp.use(i18n);
    const directPrefillHtml = await renderToString(directPrefillApp);
    expect(directPrefillHtml).not.toContain('id="channel-worktree-base-branch"');
    expect(directPrefillHtml).not.toContain("feat/collab");

    // 3. Pending "unknown" recovery state in sessionStorage is preserved over incoming prefill
    const storageMap = new Map<string, string>();
    const mockStorage = {
      getItem: (key: string) => storageMap.get(key) ?? null,
      setItem: (key: string, value: string) => {
        storageMap.set(key, value);
      },
      removeItem: (key: string) => {
        storageMap.delete(key);
      },
    };
    storageMap.set(
      channelCacheKey("project-1", "ch-2", "channel-creation"),
      JSON.stringify({
        roomId: "project-1",
        channelId: "ch-pending",
        name: "Pending Channel",
        description: "",
        useWorktree: true,
        baseBranch: "saved/branch",
        worktreeName: "saved-wt",
      }),
    );
    vi.stubGlobal("window", { sessionStorage: mockStorage });
    try {
      const recoveryApp = createSSRApp({
        render: () =>
          h(ChannelCreateDialog, {
            open: true,
            roomId: "project-1",
            sourceChannelId: "ch-2",
            prefill: {
              useWorktree: true,
              baseBranch: "override/ignored",
              worktreeName: "override-ignored",
            },
          }),
      });
      recoveryApp.use(pinia);
      recoveryApp.use(i18n);
      const recoveryHtml = await renderToString(recoveryApp);
      expect(recoveryHtml).toContain('class="channel-unknown"');
      expect(recoveryHtml).toContain('value="saved/branch"');
      expect(recoveryHtml).toContain('value="saved-wt"');
      expect(recoveryHtml).not.toContain("override/ignored");
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
