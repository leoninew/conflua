import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, h, ref, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import { channelCacheKey, roomCacheKey } from "@/services/cacheKeys";
import type { Channel } from "@/services/channelApi";
import { isContextMenuOpen, resetContextMenuForTest, useContextMenu } from "@/services/contextMenu";
import { resetDesktopShellUxForTest } from "@/services/desktopShellUx";
import { resetRemoteContextForTest } from "@/services/remoteContext";
import { useChannelsStore } from "@/stores/channels";
import { createMessageDraftStorage, resetDraftPresenceForTest } from "@/stores/messageDrafts";
import { useNavigationActivity } from "@/stores/navigationActivity";

type CapturedMenuItem = {
  channelLabel?: string;
  label: string;
  onSelect?: () => void;
};

type CapturedTreeItem = {
  id: string;
  onContextmenu?: (event: MouseEvent) => void;
};

const capturedItems: CapturedMenuItem[] = [];
const capturedTreeItems: CapturedTreeItem[] = [];
const capturedCloseAutoFocusHandlers: Array<(event: Event) => void> = [];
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
        flattened.push({ _id: key, bind: { value: node }, value: node });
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
    const handler = attrs.onCloseAutoFocus;
    if (typeof handler === "function") {
      capturedCloseAutoFocusHandlers.push(handler as (event: Event) => void);
    }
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

  const TreeItem = (props: { value?: { key?: string } }, { attrs, slots }: SetupContext) => {
    const id = String(props.value?.key ?? "");
    const onContextmenu = attrs.onContextmenu as ((event: MouseEvent) => void) | undefined;
    capturedTreeItems.push({ id, onContextmenu });
    return h("div", { "data-channel-key": id }, slots.default?.());
  };

  return {
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal: passthrough,
    DropdownMenuRoot: passthrough,
    DropdownMenuSeparator: () => h("hr"),
    DropdownMenuTrigger: passthrough,
    TooltipArrow: passthrough,
    TooltipContent: passthrough,
    TooltipPortal: passthrough,
    TooltipProvider: passthrough,
    TooltipRoot: passthrough,
    TooltipTrigger: passthrough,
    TreeItem,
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
  fetchChannelMessageHeadsSummary: vi.fn(),
  fetchChannels: vi.fn(),
  patchChannelReadCursors: vi.fn().mockResolvedValue([]),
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
    capturedTreeItems.length = 0;
    capturedCloseAutoFocusHandlers.length = 0;
    currentChannelLabel = undefined;
    setActivePinia(createPinia());
    resetContextMenuForTest();
    resetRemoteContextForTest();
    resetDesktopShellUxForTest();
    resetDraftPresenceForTest();
  });

  afterEach(() => {
    resetContextMenuForTest();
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
    const customChannel = makeChannel({ id: "ch-custom", name: "Custom API" });
    const archivedChannel = makeChannel({
      id: "ch-arch",
      name: "Archived API",
      description: "Old notes",
      status: "archived",
      archivedAt: "2026-12-01T00:00:00Z",
    });
    useChannelsStore().byRoom[roomCacheKey("room-1", "channels")] = [
      defaultChannel,
      customChannel,
      archivedChannel,
    ];
    const customChannels = ref<Channel[]>([customChannel]);
    const onViewDetails = vi.fn();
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
            onViewDetails,
            onEdit,
            onUnarchive,
            onDelete,
          });
      },
    });
    app.use(pinia);
    app.use(i18n);

    await renderToString(app);

    const defaultMenuLabel = i18n.global.t("channel.manage", {
      name: i18n.global.t("channel.default"),
    });
    const customMenuLabel = i18n.global.t("channel.manage", { name: customChannel.name });
    const archivedMenuLabel = i18n.global.t("channel.manage", { name: archivedChannel.name });
    const defaultItems = capturedItems.filter((item) => item.channelLabel === defaultMenuLabel);
    const customItems = capturedItems.filter((item) => item.channelLabel === customMenuLabel);
    const archivedItems = capturedItems.filter((item) => item.channelLabel === archivedMenuLabel);

    expect(defaultItems.map((item) => item.label)).toEqual([
      i18n.global.t("timeline.view"),
      i18n.global.t("channel.exportMarkdown"),
      i18n.global.t("channel.clear"),
    ]);
    expect(customItems[0]?.label).toBe(i18n.global.t("timeline.view"));
    expect(archivedItems.map((item) => item.label)).toEqual([
      i18n.global.t("timeline.view"),
      i18n.global.t("common.edit"),
      i18n.global.t("channel.exportMarkdown"),
      i18n.global.t("channel.restoreAction"),
      i18n.global.t("common.delete"),
    ]);

    defaultItems[0]!.onSelect?.();
    const closeEvent = { preventDefault: vi.fn() } as unknown as Event;
    capturedCloseAutoFocusHandlers[0]?.(closeEvent);
    expect(closeEvent.preventDefault).toHaveBeenCalledOnce();

    customItems[0]!.onSelect?.();
    archivedItems[0]!.onSelect?.();
    expect(onViewDetails).toHaveBeenNthCalledWith(1, defaultChannel);
    expect(onViewDetails).toHaveBeenNthCalledWith(2, customChannel);
    expect(onViewDetails).toHaveBeenNthCalledWith(3, archivedChannel);

    archivedItems[1]!.onSelect?.();
    expect(onEdit).toHaveBeenCalledOnce();
    expect(onEdit).toHaveBeenCalledWith(archivedChannel);
    expect(onUnarchive).not.toHaveBeenCalled();
    expect(onDelete).not.toHaveBeenCalled();
  });

  it("exposes Export Markdown and local desktop workspace open actions in sidebar menus, hides local open actions outside desktop, and opens right-click menu without switching channel", async () => {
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
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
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
    const onSelect = vi.fn();
    const onExport = vi.fn();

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
            onSelect,
            onExport,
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

    // Local desktop shell shows Export Markdown + Explorer/Terminal/IDE actions
    expect(html).toContain(i18n.global.t("channel.exportMarkdown"));
    expect(html).toContain(i18n.global.t("desktopShell.openInExplorer"));
    expect(html).toContain(i18n.global.t("desktopShell.openInTerminal"));
    expect(html).toContain(i18n.global.t("externalEditor.openAction"));

    // Right-clicking static archived-root node does not open a business menu
    const archivedRootItem = capturedTreeItems.find((item) => item.id === "archived-root");
    const rootPrevent = vi.fn();
    archivedRootItem?.onContextmenu?.({
      clientX: 40,
      clientY: 60,
      currentTarget: null,
      preventDefault: rootPrevent,
      stopPropagation: vi.fn(),
    } as unknown as MouseEvent);
    expect(isContextMenuOpen()).toBe(false);
    expect(rootPrevent).not.toHaveBeenCalled();

    // Right-clicking an inactive custom channel opens its menu without emitting select
    const draftItem = capturedTreeItems.find((item) => item.id === `channel:${activeWithDraft.id}`);
    const draftPrevent = vi.fn();
    draftItem?.onContextmenu?.({
      clientX: 120,
      clientY: 160,
      currentTarget: null,
      preventDefault: draftPrevent,
      stopPropagation: vi.fn(),
    } as unknown as MouseEvent);
    expect(isContextMenuOpen()).toBe(true);
    expect(draftPrevent).toHaveBeenCalledOnce();
    expect(onSelect).not.toHaveBeenCalled();

    const exportAction = useContextMenu().state.items.find((item) => item.id === "export");
    expect(exportAction).toBeDefined();
    if (exportAction && exportAction.kind !== "separator" && exportAction.kind !== "submenu") {
      void exportAction.onSelect();
    }
    expect(onExport).toHaveBeenCalledWith(activeWithDraft);
    expect(onSelect).not.toHaveBeenCalled();

    // Mobile viewport never intercepts right-click / long-press
    resetContextMenuForTest();
    vi.stubGlobal("window", {
      matchMedia: (query: string) => ({
        matches: query.includes("720px"),
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
    });
    const mobilePrevent = vi.fn();
    draftItem?.onContextmenu?.({
      clientX: 120,
      clientY: 160,
      currentTarget: null,
      preventDefault: mobilePrevent,
      stopPropagation: vi.fn(),
    } as unknown as MouseEvent);
    expect(isContextMenuOpen()).toBe(false);
    expect(mobilePrevent).not.toHaveBeenCalled();

    // Selecting an archived channel keeps Export Markdown and local workspace actions without a draft badge
    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
    });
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
    expect(archivedHtml).toContain(i18n.global.t("channel.exportMarkdown"));
    expect(archivedHtml).toContain(i18n.global.t("desktopShell.openInExplorer"));
    expect(archivedHtml).toContain(i18n.global.t("desktopShell.openInTerminal"));
    expect(archivedHtml).toContain(i18n.global.t("externalEditor.openAction"));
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

  it("shows Mark project as read in section actions and Mark as read on unread active channel menus", async () => {
    const i18n = createAppI18n("zh-CN");
    const pinia = createPinia();
    setActivePinia(pinia);
    const defaultChannel = makeChannel({ id: "ch-default", name: "默认", isDefault: true });
    const unreadCustom = makeChannel({ id: "ch-unread", name: "Unread Topic" });
    const readCustom = makeChannel({ id: "ch-read", name: "Read Topic" });
    const archivedChannel = makeChannel({
      id: "ch-arch",
      name: "Archived Topic",
      status: "archived",
      archivedAt: "2026-12-01T00:00:00Z",
    });
    useChannelsStore().byRoom[roomCacheKey("room-1", "channels")] = [
      defaultChannel,
      unreadCustom,
      readCustom,
      archivedChannel,
    ];

    const activity = useNavigationActivity(pinia);
    activity.apply([
      { roomId: "room-1", channelId: "ch-default", latestSeq: 5, seenSeq: 2 },
      { roomId: "room-1", channelId: "ch-unread", latestSeq: 9, seenSeq: 3 },
      { roomId: "room-1", channelId: "ch-read", latestSeq: 4, seenSeq: 4 },
    ]);
    const markChannelSpy = vi.spyOn(activity, "markChannelRead");

    const customChannels = ref<Channel[]>([unreadCustom, readCustom]);
    const renderBar = async (activeChannelId: string) => {
      capturedItems.length = 0;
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
              channelId: activeChannelId,
              disabled: false,
            });
        },
      });
      app.use(pinia);
      app.use(i18n);
      return renderToString(app);
    };

    // Active channel is ch-default, while ch-unread has unread messages -> section action + custom menu item shown
    const html = await renderBar("ch-default");
    expect(html).toContain('aria-label="标记本项目已读"');
    expect(html).toContain('data-icon="check-check"');

    const unreadMenuLabel = i18n.global.t("channel.manage", { name: unreadCustom.name });
    const readMenuLabel = i18n.global.t("channel.manage", { name: readCustom.name });
    const defaultMenuLabel = i18n.global.t("channel.manage", {
      name: i18n.global.t("channel.default"),
    });
    const unreadItems = capturedItems.filter((item) => item.channelLabel === unreadMenuLabel);
    const readItems = capturedItems.filter((item) => item.channelLabel === readMenuLabel);
    const defaultItems = capturedItems.filter((item) => item.channelLabel === defaultMenuLabel);

    expect(unreadItems[0]?.label).toBe("查看详情");
    expect(unreadItems[1]?.label).toBe("标记已读");
    expect(readItems.some((item) => item.label === "标记已读")).toBe(false);
    expect(defaultItems.some((item) => item.label === "标记已读")).toBe(false);

    unreadItems[1]!.onSelect?.();
    expect(markChannelSpy).toHaveBeenCalledWith("room-1", "ch-unread");

    // After ch-unread is marked read, no OTHER unread channels remain -> section action hides
    const afterHtml = await renderBar("ch-default");
    expect(afterHtml).not.toContain('aria-label="标记本项目已读"');

    // When active channel switches to ch-read, ch-default (still unread) shows Mark as read below View details
    const defaultUnreadHtml = await renderBar("ch-read");
    expect(defaultUnreadHtml).toContain('aria-label="标记本项目已读"');
    const defaultUnreadItems = capturedItems.filter(
      (item) => item.channelLabel === defaultMenuLabel,
    );
    expect(defaultUnreadItems[0]?.label).toBe("查看详情");
    expect(defaultUnreadItems[1]?.label).toBe("标记已读");
  });

  it("renders inline rename input for the target custom channel while suppressing its menu/context menu and keeping other channels editable", async () => {
    const i18n = createAppI18n("zh-CN");
    const pinia = createPinia();
    setActivePinia(pinia);
    const defaultChannel = makeChannel({ id: "ch-default", name: "默认", isDefault: true });
    const existingChannel = makeChannel({ id: "ch-existing", name: "研发讨论" });
    const newlyCreatedChannel = makeChannel({ id: "ch-new", name: "新频道 1", description: "" });
    useChannelsStore().byRoom[roomCacheKey("room-1", "channels")] = [
      defaultChannel,
      existingChannel,
      newlyCreatedChannel,
    ];
    const customChannels = ref<Channel[]>([existingChannel, newlyCreatedChannel]);
    const onEdit = vi.fn();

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
            archivedChannels: [],
            channelId: newlyCreatedChannel.id,
            inlineRenamingChannelId: newlyCreatedChannel.id,
            inlineRenameSaving: false,
            disabled: false,
            onEdit,
          });
      },
    });
    app.use(pinia);
    app.use(i18n);

    const html = await renderToString(app);

    // Inline rename input renders with initial channel name, maxlength=40, and accessible label
    expect(html).toContain('data-testid="channel-inline-rename-input"');
    expect(html).toContain('value="新频道 1"');
    expect(html).toContain('maxlength="40"');
    expect(html).toContain('aria-label="频道名称"');

    // Renaming channel suppresses its action menu and right-click context menu
    const newChannelMenuLabel = i18n.global.t("channel.manage", { name: newlyCreatedChannel.name });
    expect(capturedItems.filter((item) => item.channelLabel === newChannelMenuLabel)).toHaveLength(
      0,
    );
    const renamingTreeItem = capturedTreeItems.find(
      (item) => item.id === `channel:${newlyCreatedChannel.id}`,
    );
    const prevent = vi.fn();
    renamingTreeItem?.onContextmenu?.({
      clientX: 100,
      clientY: 120,
      currentTarget: null,
      preventDefault: prevent,
      stopPropagation: vi.fn(),
    } as unknown as MouseEvent);
    expect(isContextMenuOpen()).toBe(false);
    expect(prevent).not.toHaveBeenCalled();

    // Existing custom channels keep their normal edit menu item intact
    const existingMenuLabel = i18n.global.t("channel.manage", { name: existingChannel.name });
    const existingItems = capturedItems.filter((item) => item.channelLabel === existingMenuLabel);
    const editItem = existingItems.find((item) => item.label === i18n.global.t("common.edit"));
    expect(editItem).toBeDefined();
    editItem?.onSelect?.();
    expect(onEdit).toHaveBeenCalledWith(existingChannel);
  });
});
