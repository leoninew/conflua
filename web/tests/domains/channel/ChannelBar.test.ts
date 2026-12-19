import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, h, ref, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import { channelCacheKey, roomCacheKey } from "@/services/cacheKeys";
import type { Channel } from "@/services/channelApi";
import { resetDesktopShellUxForTest } from "@/services/desktopShellUx";
import { resetRemoteContextForTest } from "@/services/remoteContext";
import { useChannelsStore } from "@/stores/channels";
import { createMessageDraftStorage, resetDraftPresenceForTest } from "@/stores/messageDrafts";

type CapturedMenuItem = {
  channelLabel?: string;
  label: string;
  onSelect?: () => void;
};

const capturedItems: CapturedMenuItem[] = [];
let currentChannelLabel: string | undefined;

vi.mock("reka-ui", () => {
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  const TreeRoot = (
    props: {
      items: unknown[];
      expanded?: string[];
      getKey?: (value: unknown) => string;
      "get-key"?: (value: unknown) => string;
      getChildren?: (value: unknown) => unknown[] | undefined;
      "get-children"?: (value: unknown) => unknown[] | undefined;
    },
    { slots }: SetupContext,
  ) => {
    const getKey = props.getKey ?? props["get-key"]!;
    const getChildren = props.getChildren ?? props["get-children"]!;
    const expandedSet = new Set(props.expanded ?? []);
    const flattened: Array<{ _id: string; bind: Record<string, unknown>; value: unknown }> = [];
    const walk = (nodes: unknown[]) => {
      for (const node of nodes) {
        const key = getKey(node);
        flattened.push({ _id: key, bind: {}, value: node });
        if (expandedSet.has(key)) {
          const children = getChildren(node);
          if (children?.length) {
            walk(children);
          }
        }
      }
    };
    walk(props.items);
    return h("div", slots.default?.({ flattenItems: flattened }));
  };

  const DropdownMenuContent = (props: Record<string, unknown>, { attrs, slots }: SetupContext) => {
    const label = attrs["aria-label"] ?? props["aria-label"];
    currentChannelLabel = typeof label === "string" ? label : undefined;
    return h("div", slots.default?.());
  };

  const DropdownMenuItem = (props: Record<string, unknown>, { attrs, slots }: SetupContext) => {
    const rendered = slots.default?.() ?? [];
    const text = rendered
      .map((vnode) => (typeof vnode.children === "string" ? vnode.children : ""))
      .join("")
      .trim();
    const onSelect = attrs.onSelect ?? props.onSelect;
    capturedItems.push({
      channelLabel: currentChannelLabel,
      label: text,
      onSelect: typeof onSelect === "function" ? (onSelect as () => void) : undefined,
    });
    return h("button", { type: "button" }, rendered);
  };

  return {
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal: passthrough,
    DropdownMenuRoot: passthrough,
    DropdownMenuTrigger: passthrough,
    TooltipArrow: passthrough,
    TooltipContent: passthrough,
    TooltipPortal: passthrough,
    TooltipProvider: passthrough,
    TooltipRoot: passthrough,
    TooltipTrigger: passthrough,
    TreeItem: passthrough,
    TreeRoot,
  };
});

vi.mock("@/components/AppIcon.vue", () => ({
  default: (props: { name: string }, { attrs }: SetupContext) =>
    h("span", { ...attrs, "data-icon": props.name }),
}));

vi.mock("@/services/channelApi", () => ({
  archiveChannel: vi.fn(),
  createChannel: vi.fn(),
  deleteChannel: vi.fn(),
  fetchArchivedChannels: vi.fn().mockResolvedValue({ channels: [], total: 0 }),
  fetchChannel: vi.fn(),
  fetchChannels: vi.fn(),
  unarchiveChannel: vi.fn(),
  updateChannel: vi.fn(),
}));

import ChannelBar from "@/domains/channel/ChannelBar.vue";

function makeChannel(overrides: Partial<Channel> = {}): Channel {
  return {
    id: "ch-1",
    roomId: "room-1",
    name: "General",
    description: "",
    workingPath: "D:/work/conflua",
    isDefault: false,
    status: "active",
    workspaceKind: "existing",
    createdAt: null,
    ...overrides,
  };
}

describe("ChannelBar archived channel menu", () => {
  beforeEach(() => {
    capturedItems.length = 0;
    currentChannelLabel = undefined;
    setActivePinia(createPinia());
    resetRemoteContextForTest();
    resetDesktopShellUxForTest();
    resetDraftPresenceForTest();
  });

  afterEach(() => {
    resetRemoteContextForTest();
    resetDesktopShellUxForTest();
    resetDraftPresenceForTest();
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  it("renders Edit before Restore and Delete for archived channels and emits edit with the channel", async () => {
    const i18n = createAppI18n("en");
    const pinia = createPinia();
    setActivePinia(pinia);
    const defaultChannel = makeChannel({ id: "ch-default", name: "默认", isDefault: true });
    const archivedChannel = makeChannel({
      id: "ch-arch",
      name: "Archived API",
      description: "Old notes",
      status: "archived",
      archivedAt: "2026-12-01T00:00:00Z",
    });
    useChannelsStore().byRoom[roomCacheKey("room-1", "channels")] = [
      defaultChannel,
      archivedChannel,
    ];
    const customChannels = ref<Channel[]>([]);
    const onEdit = vi.fn();
    const onUnarchive = vi.fn();
    const onDelete = vi.fn();

    const app = createSSRApp({
      setup() {
        return () =>
          h(ChannelBar, {
            roomId: "room-1",
            defaultChannel,
            channels: customChannels.value,
            "onUpdate:channels": (next: Channel[]) => {
              customChannels.value = next;
            },
            archivedChannels: [archivedChannel],
            archivedTotal: 1,
            channelId: archivedChannel.id,
            disabled: false,
            onEdit,
            onUnarchive,
            onDelete,
          });
      },
    });
    app.use(pinia);
    app.use(i18n);

    await renderToString(app);

    const archivedMenuLabel = i18n.global.t("channel.manage", { name: archivedChannel.name });
    const archivedItems = capturedItems.filter((item) => item.channelLabel === archivedMenuLabel);
    expect(archivedItems.map((item) => item.label)).toEqual([
      i18n.global.t("common.edit"),
      i18n.global.t("channel.restoreAction"),
      i18n.global.t("common.delete"),
    ]);

    archivedItems[0]!.onSelect?.();
    expect(onEdit).toHaveBeenCalledOnce();
    expect(onEdit).toHaveBeenCalledWith(archivedChannel);
    expect(onUnarchive).not.toHaveBeenCalled();
    expect(onDelete).not.toHaveBeenCalled();
  });

  it("omits Export Markdown and workspace open actions from sidebar channel menus while showing draft badges only on inactive non-archived channels", async () => {
    const i18n = createAppI18n("zh-CN");
    const pinia = createPinia();
    setActivePinia(pinia);
    const defaultChannel = makeChannel({ id: "ch-default", name: "默认", isDefault: true });
    const activeWithDraft = makeChannel({ id: "ch-draft", name: "Draft Topic" });
    const activeWithoutDraft = makeChannel({ id: "ch-clean", name: "Clean Topic" });
    const archivedWithDraft = makeChannel({
      id: "ch-arch-draft",
      name: "Archived Draft",
      status: "archived",
      archivedAt: "2026-12-01T00:00:00Z",
    });
    useChannelsStore().byRoom[roomCacheKey("room-1", "channels")] = [
      defaultChannel,
      activeWithDraft,
      activeWithoutDraft,
      archivedWithDraft,
    ];

    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
      pywebview: {
        api: {
          open_workspace_in_explorer: vi.fn(),
          open_workspace_in_terminal: vi.fn(),
        },
      },
    });
    resetDesktopShellUxForTest();

    const saved = new Map<string, string>();
    const storage = {
      getItem: (k: string) => saved.get(k) ?? null,
      setItem: (k: string, v: string) => void saved.set(k, v),
      removeItem: (k: string) => void saved.delete(k),
    };
    const draftStorage = createMessageDraftStorage(storage);
    draftStorage.save(channelCacheKey("room-1", "ch-default"), {
      content: "current channel draft should stay hidden",
      mentionedMemberIds: [],
    });
    draftStorage.save(channelCacheKey("room-1", "ch-draft"), {
      content: "unsent message",
      mentionedMemberIds: [],
    });
    draftStorage.save(channelCacheKey("room-1", "ch-arch-draft"), {
      content: "archived draft should stay hidden",
      mentionedMemberIds: [],
    });

    const customChannels = ref<Channel[]>([activeWithDraft, activeWithoutDraft]);

    const app = createSSRApp({
      setup() {
        return () =>
          h(ChannelBar, {
            roomId: "room-1",
            defaultChannel,
            channels: customChannels.value,
            "onUpdate:channels": (next: Channel[]) => {
              customChannels.value = next;
            },
            archivedChannels: [archivedWithDraft],
            archivedTotal: 1,
            channelId: defaultChannel.id,
            disabled: false,
          });
      },
    });
    app.use(pinia);
    app.use(i18n);

    const html = await renderToString(app);

    // Only the inactive active-channel with a non-empty draft renders the draft badge
    const badges = html.match(/class="channel-draft-badge"/g) ?? [];
    expect(badges).toHaveLength(1);
    expect(html).toContain('title="有未发送草稿"');

    // Export Markdown and local workspace actions live in channel details, not sidebar menus
    expect(html).not.toContain(i18n.global.t("channel.exportMarkdown"));
    expect(html).not.toContain(i18n.global.t("desktopShell.openInExplorer"));
    expect(html).not.toContain(i18n.global.t("desktopShell.openInTerminal"));

    // Selecting an archived channel expands the archived tree without a draft badge or moved actions
    const archivedApp = createSSRApp({
      setup() {
        return () =>
          h(ChannelBar, {
            roomId: "room-1",
            defaultChannel,
            channels: customChannels.value,
            "onUpdate:channels": (next: Channel[]) => {
              customChannels.value = next;
            },
            archivedChannels: [archivedWithDraft],
            archivedTotal: 1,
            channelId: archivedWithDraft.id,
            disabled: false,
          });
      },
    });
    archivedApp.use(pinia);
    archivedApp.use(i18n);
    const archivedHtml = await renderToString(archivedApp);
    expect(archivedHtml).not.toContain('Archived Draft</span><span class="channel-draft-badge"');
    expect(archivedHtml).not.toContain(i18n.global.t("channel.exportMarkdown"));
    expect(archivedHtml).not.toContain(i18n.global.t("desktopShell.openInExplorer"));
    expect(archivedHtml).not.toContain(i18n.global.t("desktopShell.openInTerminal"));
  });

  it("renders chat icon for archived regular channels and git-branch icon for archived worktree channels", async () => {
    const i18n = createAppI18n("en");
    const pinia = createPinia();
    setActivePinia(pinia);
    const defaultChannel = makeChannel({ id: "ch-default", name: "默认", isDefault: true });
    const archivedRegular = makeChannel({
      id: "ch-arch-regular",
      name: "Archived Regular",
      status: "archived",
      workspaceKind: "existing",
      archivedAt: "2026-12-01T00:00:00Z",
    });
    const archivedWorktree = makeChannel({
      id: "ch-arch-wt",
      name: "Archived Worktree",
      status: "archived",
      workspaceKind: "worktree",
      workingPath: "D:/work/conflua-wt",
      branch: "conflua/wt",
      archivedAt: "2026-12-02T00:00:00Z",
    });
    useChannelsStore().byRoom[roomCacheKey("room-1", "channels")] = [
      defaultChannel,
      archivedRegular,
      archivedWorktree,
    ];
    const customChannels = ref<Channel[]>([]);

    const app = createSSRApp({
      setup() {
        return () =>
          h(ChannelBar, {
            roomId: "room-1",
            defaultChannel,
            channels: customChannels.value,
            "onUpdate:channels": (next: Channel[]) => {
              customChannels.value = next;
            },
            archivedChannels: [archivedRegular, archivedWorktree],
            archivedTotal: 2,
            channelId: archivedRegular.id,
            disabled: false,
          });
      },
    });
    app.use(pinia);
    app.use(i18n);

    const html = await renderToString(app);

    expect(html).toMatch(
      /<span[^>]*data-icon="chat"[^>]*><\/span><span class="member-name"[^>]*>Archived Regular<\/span>/,
    );
    expect(html).toMatch(
      /<span[^>]*data-icon="git-branch"[^>]*><\/span><span class="member-name"[^>]*>Archived Worktree<\/span>/,
    );
    expect(html).not.toContain("D:/work/conflua-wt");
    expect(html).not.toContain('data-icon="archive"');
  });

  it("renders unified description tooltips without native title or worktree path across channel kinds", async () => {
    const i18n = createAppI18n("en");
    const pinia = createPinia();
    setActivePinia(pinia);
    const defaultChannel = makeChannel({
      id: "ch-default",
      name: "默认",
      description: "Main room channel",
      isDefault: true,
    });
    const customRegular = makeChannel({
      id: "ch-custom-regular",
      name: "Regular Topic",
      description: "Regular channel description",
      workspaceKind: "existing",
    });
    const customWorktree = makeChannel({
      id: "ch-custom-wt",
      name: "Feature Worktree",
      description: "Worktree channel description",
      workspaceKind: "worktree",
      workingPath: "D:/work/conflua-feature",
      branch: "conflua/feature",
    });
    const emptyWorktree = makeChannel({
      id: "ch-empty-wt",
      name: "No Desc Worktree",
      description: "   ",
      workspaceKind: "worktree",
      workingPath: "D:/work/conflua-empty",
      branch: "conflua/empty",
    });
    const archivedWorktree = makeChannel({
      id: "ch-arch-wt",
      name: "Archived Worktree",
      description: "Archived worktree summary",
      status: "archived",
      workspaceKind: "worktree",
      workingPath: "D:/work/conflua-wt",
      branch: "conflua/wt",
      archivedAt: "2026-12-02T00:00:00Z",
    });
    useChannelsStore().byRoom[roomCacheKey("room-1", "channels")] = [
      defaultChannel,
      customRegular,
      customWorktree,
      emptyWorktree,
      archivedWorktree,
    ];
    const customChannels = ref<Channel[]>([customRegular, customWorktree, emptyWorktree]);

    const app = createSSRApp({
      setup() {
        return () =>
          h(ChannelBar, {
            roomId: "room-1",
            defaultChannel,
            channels: customChannels.value,
            "onUpdate:channels": (next: Channel[]) => {
              customChannels.value = next;
            },
            archivedChannels: [archivedWorktree],
            archivedTotal: 1,
            channelId: archivedWorktree.id,
            disabled: false,
          });
      },
    });
    app.use(pinia);
    app.use(i18n);

    const html = await renderToString(app);

    expect(html).toContain("Main room channel");
    expect(html).toContain("Regular channel description");
    expect(html).toContain("Worktree channel description");
    expect(html).toContain("Archived worktree summary");
    expect(html).not.toContain("D:/work/conflua-feature");
    expect(html).not.toContain("D:/work/conflua-empty");
    expect(html).not.toContain("D:/work/conflua-wt");
    expect(html).not.toMatch(/class="member-identity channel-tree-identity"[^>]*\stitle=/);
    expect(html.match(/channel-tree-tooltip-layer/g)).toHaveLength(4);
  });
});
