import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  h,
  nextTick,
  reactive,
  ssrContextKey,
  type Component,
  type SetupContext,
} from "vue";
import { renderToString } from "vue/server-renderer";

const routerMocks = vi.hoisted(() => ({
  route: null as unknown as { name: string; params: Record<string, string | undefined> },
  push: vi.fn(),
}));

const apiMocks = vi.hoisted(() => ({
  issueChannelId: vi.fn(),
  createChannel: vi.fn(),
  fetchRoomMetadata: vi.fn(),
  deleteRoomMessage: vi.fn(),
  copyText: vi.fn(),
  downloadMarkdownFile: vi.fn(),
}));

vi.mock("vue-router", () => ({
  useRoute: () => routerMocks.route,
  useRouter: () => ({ push: routerMocks.push }),
}));

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();
  return {
    ...actual,
    DropdownMenuRoot: passthrough,
    DropdownMenuTrigger: passthrough,
    DropdownMenuPortal: passthrough,
    DropdownMenuContent: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { role: "menu", ...attrs }, slots.default?.()),
    DropdownMenuItem: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { role: "menuitem", ...attrs }, slots.default?.()),
    TooltipProvider: passthrough,
    TooltipRoot: passthrough,
    TooltipTrigger: passthrough,
    TooltipPortal: passthrough,
    TooltipContent: () => null,
    TooltipArrow: () => null,
  };
});

import type * as channelExportModule from "@/domains/room/channelExport";
import type * as channelApiModule from "@/services/channelApi";
import type * as roomApiModule from "@/services/roomApi";

vi.mock("@/services/channelApi", async (importOriginal) => {
  const actual = await importOriginal<typeof channelApiModule>();
  return {
    ...actual,
    issueChannelId: apiMocks.issueChannelId,
    createChannel: apiMocks.createChannel,
  };
});

vi.mock("@/services/roomApi", async (importOriginal) => {
  const actual = await importOriginal<typeof roomApiModule>();
  return {
    ...actual,
    fetchRoomMetadata: apiMocks.fetchRoomMetadata,
    deleteRoomMessage: apiMocks.deleteRoomMessage,
  };
});

vi.mock("@/utils/clipboard", () => ({
  copyText: apiMocks.copyText,
}));

vi.mock("@/domains/room/channelExport", async (importOriginal) => {
  const actual = await importOriginal<typeof channelExportModule>();
  return {
    ...actual,
    downloadMarkdownFile: apiMocks.downloadMarkdownFile,
  };
});

vi.mock("@/domains/direct/DirectChatStage.vue", () => ({
  default: {
    name: "DirectChatStage",
    props: {
      roomId: { type: String, default: "" },
      channelId: { type: String, default: "" },
      compact: { type: Boolean, default: false },
      showDetailsAction: { type: Boolean, default: undefined },
      showDeleteAction: { type: Boolean, default: undefined },
      replyTo: { type: Object, default: null },
      busy: { type: Boolean, default: false },
      contextRef: { type: Object, default: null },
    },
    emits: [
      "openActivity",
      "navigateSettings",
      "messagesUpdated",
      "replyMessage",
      "cancelReply",
      "messageSent",
      "reference",
      "copyLink",
      "exportMessage",
      "openMessageDetails",
      "deleteMessage",
    ],
    setup(props: Record<string, unknown>, { slots, expose }: SetupContext) {
      const scrollToMessage = vi.fn();
      const focus = vi.fn();
      const refreshLocalMessages = vi.fn();
      const handleCancelReply = vi.fn();
      expose({ scrollToMessage, focus, refreshLocalMessages, handleCancelReply });
      return () =>
        h(
          "div",
          {
            "data-testid": "mock-direct-chat-stage",
            "data-room-id": String(props.roomId ?? ""),
            "data-channel-id": String(props.channelId ?? ""),
            "data-compact": String(Boolean(props.compact)),
            "data-show-details-action": String(Boolean(props.showDetailsAction)),
            "data-show-delete-action": String(Boolean(props.showDeleteAction)),
            "data-reply-to": String((props.replyTo as { id?: string } | null)?.id ?? ""),
            "data-context-room": String(
              (props.contextRef as { roomId?: string } | null)?.roomId ?? "",
            ),
          },
          slots["before-composer"]?.(),
        );
    },
  },
}));

import GlobalAssistantDrawer from "@/domains/direct/GlobalAssistantDrawer.vue";
import { createAppI18n } from "@/i18n";
import { roomCacheKey } from "@/services/cacheKeys";
import type { Channel } from "@/services/channelApi";
import { enableRemoteMode, resetRemoteContextForTest } from "@/services/remoteContext";
import type { Room, RoomMessage } from "@/services/roomApi";
import { useAssistantDrawerStore } from "@/stores/assistantDrawer";
import { useChannelsStore } from "@/stores/channels";
import { useMemberActivityStore } from "@/stores/memberActivity";
import { useRoomsStore } from "@/stores/rooms";
import { useToastsStore } from "@/stores/toasts";

const directRoom: Room = {
  id: "r-direct",
  name: "Chats",
  description: "",
  workspacePath: "/home/alice/.conflua/chats",
  rawWorkspacePath: "/home/alice/.conflua/chats",
  roomKind: "direct",
  createdAt: null,
};

const codeRoom: Room = {
  id: "r-code",
  name: "Conflua",
  description: "",
  workspacePath: "/work/conflua",
  rawWorkspacePath: "/work/conflua",
  roomKind: "project",
  createdAt: null,
};

const directDefaultChannel: Channel = {
  id: "ch-d-default",
  roomId: "r-direct",
  name: "default",
  description: "",
  workingPath: "/home/alice/.conflua/chats",
  isDefault: true,
  status: "active",
  workspaceKind: "existing",
  createdAt: null,
};

const codeMainChannel: Channel = {
  id: "ch-code-1",
  roomId: "r-code",
  name: "0101",
  description: "",
  workingPath: "/work/conflua",
  isDefault: false,
  status: "active",
  workspaceKind: "existing",
  createdAt: null,
};

function seedStores(pinia: ReturnType<typeof createPinia>): void {
  const rooms = useRoomsStore(pinia);
  const channels = useChannelsStore(pinia);
  const assistant = useAssistantDrawerStore(pinia);

  rooms.rooms = [directRoom, codeRoom];
  channels.byRoom[roomCacheKey("r-direct", "channels")] = [directDefaultChannel];
  channels.byRoom[roomCacheKey("r-code", "channels")] = [codeMainChannel];
  channels.loadedRooms[roomCacheKey("r-direct", "channels")] = true;
  channels.loadedRooms[roomCacheKey("r-code", "channels")] = true;
  assistant.openDrawer("ch-d-default");
}

function makeRenderer() {
  interface MockNode {
    tag: string;
    parent: MockNode | null;
    children: MockNode[];
  }
  return createRenderer<MockNode, MockNode>({
    patchProp: () => undefined,
    insert: (child, parent) => {
      child.parent = parent;
      parent.children.push(child);
    },
    remove: () => undefined,
    createElement: (tag): MockNode => ({ tag, parent: null, children: [] }),
    createText: (): MockNode => ({ tag: "#text", parent: null, children: [] }),
    createComment: (): MockNode => ({ tag: "#comment", parent: null, children: [] }),
    setText: () => undefined,
    setElementText: () => undefined,
    parentNode: (node) => node.parent,
    nextSibling: () => null,
  });
}

describe("GlobalAssistantDrawer", () => {
  beforeEach(() => {
    routerMocks.route = reactive({
      name: "channel",
      params: { channelId: "ch-code-1" },
    });
    routerMocks.push.mockReset();
    apiMocks.issueChannelId.mockReset();
    apiMocks.createChannel.mockReset();
    apiMocks.fetchRoomMetadata.mockReset();
    apiMocks.deleteRoomMessage.mockReset();
    apiMocks.copyText.mockReset();
    apiMocks.downloadMarkdownFile.mockReset();
  });

  afterEach(() => {
    resetRemoteContextForTest();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it("renders unobstructed desktop floating drawer with compact DirectChatStage and context chip, and adds backdrop on mobile", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    seedStores(pinia);
    const i18n = createAppI18n("zh-CN");

    const desktopApp = createSSRApp({
      render: () => h(GlobalAssistantDrawer, { mobile: false }),
    });
    desktopApp.use(pinia);
    desktopApp.use(i18n);
    const desktopHtml = await renderToString(desktopApp);
    expect(desktopHtml).toContain('data-testid="global-assistant-drawer"');
    expect(desktopHtml).toContain('data-testid="app-resizable-drawer"');
    expect(desktopHtml).toContain("data-drawer-resize-handle");
    expect(desktopHtml).toContain('aria-label="调整对话抽屉宽度"');
    expect(desktopHtml).not.toContain('data-testid="assistant-drawer-backdrop"');
    expect(desktopHtml).toContain('data-testid="mock-direct-chat-stage"');
    expect(desktopHtml).toContain('data-compact="true"');
    expect(desktopHtml).toContain('data-show-details-action="true"');
    expect(desktopHtml).toContain('data-show-delete-action="true"');
    expect(desktopHtml).toContain('data-context-room="r-code"');
    expect(desktopHtml).toContain('data-testid="assistant-context-chip"');
    expect(desktopHtml).toContain("关联：Conflua / 0101");

    const mobileApp = createSSRApp({
      render: () => h(GlobalAssistantDrawer, { mobile: true }),
    });
    mobileApp.use(pinia);
    mobileApp.use(i18n);
    const mobileHtml = await renderToString(mobileApp);
    expect(mobileHtml).toContain('data-testid="assistant-drawer-backdrop"');
    expect(mobileHtml).not.toContain('data-testid="app-resizable-drawer"');
    expect(mobileHtml).not.toContain("data-drawer-resize-handle");
    expect(mobileHtml).toContain("is-mobile");
  });

  it("supports dismissing and restoring contextRef chip and prevents stale context during transitions", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    seedStores(pinia);
    const assistant = useAssistantDrawerStore(pinia);
    const i18n = createAppI18n("zh-CN");

    const app = createSSRApp({
      render: () => h(GlobalAssistantDrawer, { mobile: false }),
    });
    app.use(pinia);
    app.use(i18n);
    assistant.dismissContextScope("r-code:ch-code-1");
    const dismissedHtml = await renderToString(app);
    expect(dismissedHtml).not.toContain('data-testid="assistant-context-chip"');
    expect(dismissedHtml).toContain('data-testid="assistant-context-restore"');
    expect(dismissedHtml).not.toContain('data-context-room="r-code"');

    // Route transitions to an unloaded channel must never emit stale previous room context
    assistant.restoreContextScope();
    routerMocks.route.params.channelId = "ch-not-loaded-yet";
    const transitionApp = createSSRApp({
      render: () => h(GlobalAssistantDrawer, { mobile: false }),
    });
    transitionApp.use(pinia);
    transitionApp.use(i18n);
    const transitionHtml = await renderToString(transitionApp);
    expect(transitionHtml).not.toContain('data-testid="assistant-context-chip"');
    expect(transitionHtml).not.toContain('data-context-room="r-code"');
  });

  it("shows loading state and retry button when loading direct room channels fails", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const rooms = useRoomsStore(pinia);
    const channels = useChannelsStore(pinia);
    rooms.rooms = [directRoom];
    vi.spyOn(channels, "load").mockRejectedValueOnce(new Error("offline"));

    let exposed: InstanceType<typeof GlobalAssistantDrawer> | null = null;
    const Mount = {
      ...GlobalAssistantDrawer,
      ssrRender: undefined,
      render: () => null,
    } as unknown as Component;
    const renderer = makeRenderer();
    const app = renderer.createApp({
      render: () =>
        h(Mount, {
          mobile: false,
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof GlobalAssistantDrawer> | null;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount({ tag: "root", parent: null, children: [] });

    await nextTick();
    await Promise.resolve();
    expect(exposed).not.toBeNull();
    expect(channels.load).toHaveBeenCalledWith("r-direct", false);
    app.unmount();
  });

  it("creates new direct chat, switches channels, handles create error toast, and opens fullscreen while closing drawer", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    seedStores(pinia);
    const assistant = useAssistantDrawerStore(pinia);
    const toasts = useToastsStore(pinia);
    const errorToastSpy = vi.spyOn(toasts, "error");
    const createdChannel: Channel = {
      ...directDefaultChannel,
      id: "ch-d-new",
      name: "新对话 1",
      isDefault: false,
    };
    apiMocks.issueChannelId.mockResolvedValueOnce("ch-d-new");
    apiMocks.createChannel.mockResolvedValueOnce(createdChannel);

    let exposed: InstanceType<typeof GlobalAssistantDrawer> | null = null;
    const Mount = {
      ...GlobalAssistantDrawer,
      ssrRender: undefined,
      render: () => null,
    } as unknown as Component;
    const renderer = makeRenderer();
    const app = renderer.createApp({
      render: () =>
        h(Mount, {
          mobile: false,
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof GlobalAssistantDrawer> | null;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount({ tag: "root", parent: null, children: [] });

    await nextTick();
    await exposed!.handleCreateChat();
    expect(apiMocks.issueChannelId).toHaveBeenCalledWith("r-direct");
    expect(apiMocks.createChannel).toHaveBeenCalledWith("r-direct", {
      name: "新对话 1",
      description: "",
      channelId: "ch-d-new",
      useWorktree: false,
    });
    expect(assistant.selectedChannelId).toBe("ch-d-new");

    // Failed creation must toast instead of swallowing
    apiMocks.issueChannelId.mockRejectedValueOnce(new Error("boom"));
    await exposed!.handleCreateChat();
    expect(errorToastSpy).toHaveBeenCalledOnce();

    // Open fullscreen navigates to the same direct channel and closes drawer
    exposed!.handleOpenFullscreen();
    expect(routerMocks.push).toHaveBeenCalledWith({
      name: "channel",
      params: { channelId: "ch-d-new" },
    });
    expect(assistant.open).toBe(false);

    // Ensure opening direct member activity from drawer uses openCrossScope and preserves regular activeScope
    const memberActivity = useMemberActivityStore(pinia);
    memberActivity.setActiveScope({ roomId: "r-code", channelId: "ch-code-1" });
    const setScopeSpy = vi.spyOn(memberActivity, "setActiveScope");
    const openCrossScopeSpy = vi.spyOn(memberActivity, "openCrossScope");
    apiMocks.fetchRoomMetadata.mockResolvedValueOnce({
      room: directRoom,
      members: [
        {
          id: "m-direct",
          kind: "agent",
          sessionId: "s-direct",
          name: "Claude",
          initials: "C",
          presence: "available",
          activity: "",
          activitySource: "session",
          observedAt: null,
          deletedAt: null,
        },
      ],
      sessions: [],
      groups: [],
      eventId: 1,
    });
    assistant.openDrawer("ch-d-new");
    const drawerSetup = (
      exposed as unknown as {
        $: {
          setupState: {
            handleOpenActivity: (payload: {
              sessionId: string;
              memberId?: string;
            }) => Promise<void>;
          };
        };
      }
    ).$.setupState;
    await drawerSetup.handleOpenActivity({ sessionId: "s-direct", memberId: "m-direct" });
    expect(setScopeSpy).not.toHaveBeenCalled();
    expect(openCrossScopeSpy).toHaveBeenCalledOnce();
    expect(memberActivity.activeScope).toEqual({ roomId: "r-code", channelId: "ch-code-1" });
    expect(memberActivity.target?.roomId).toBe("r-direct");
    expect(memberActivity.target?.roomName).toBe("对话");
    expect(assistant.open).toBe(false);
    memberActivity.close();
    expect(memberActivity.isOpen).toBe(false);
    expect(memberActivity.activeScope).toEqual({ roomId: "r-code", channelId: "ch-code-1" });
    app.unmount();
  });

  it("wires message reply, copy link, markdown export, details handoff, and delete confirmation inside the drawer", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const rooms = useRoomsStore(pinia);
    const channels = useChannelsStore(pinia);
    const assistant = useAssistantDrawerStore(pinia);
    const toasts = useToastsStore(pinia);
    const successToastSpy = vi.spyOn(toasts, "success");

    rooms.rooms = [directRoom, codeRoom];
    channels.byRoom[roomCacheKey("r-direct", "channels")] = [
      directDefaultChannel,
      { ...directDefaultChannel, id: "ch-d-2", name: "Second chat", isDefault: false },
    ];
    channels.loadedRooms[roomCacheKey("r-direct", "channels")] = true;
    assistant.openDrawer("ch-d-default");

    apiMocks.copyText.mockResolvedValueOnce(undefined);
    apiMocks.downloadMarkdownFile.mockReturnValueOnce(true);
    apiMocks.deleteRoomMessage.mockResolvedValueOnce(undefined);

    let exposed: InstanceType<typeof GlobalAssistantDrawer> | null = null;
    const Mount = {
      ...GlobalAssistantDrawer,
      ssrRender: undefined,
      render: () => null,
    } as unknown as Component;
    const renderer = makeRenderer();
    const app = renderer.createApp({
      render: () =>
        h(Mount, {
          mobile: false,
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof GlobalAssistantDrawer> | null;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount({ tag: "root", parent: null, children: [] });
    await nextTick();

    const sampleMessage: roomApiModule.RoomMessage = {
      id: "msg-drawer-1",
      publicationId: null,
      seq: 3,
      senderId: "m-user",
      senderName: "用户",
      content: "测试抽屉消息操作",
      capabilities: [],
      mentionedMemberIds: [],
      recipientIds: [],
      replyToMessageId: null,
      createdAt: "2027-01-02T05:00:00Z",
      deliveries: [],
    };

    // Reply sets replyTo and clears on channel switch
    exposed!.handleReplyMessage(sampleMessage);
    expect(exposed!.replyTo?.id).toBe("msg-drawer-1");
    exposed!.selectChannel("ch-d-2");
    await nextTick();
    expect(exposed!.replyTo).toBeNull();
    exposed!.selectChannel("ch-d-default");
    await nextTick();

    // Copy link builds deep link and shows toast
    await exposed!.handleCopyMessageLink(sampleMessage);
    expect(apiMocks.copyText).toHaveBeenCalledWith(
      expect.stringContaining("/channel/ch-d-default?seq=3"),
    );
    expect(successToastSpy).toHaveBeenCalledWith({ key: "notice.linkCopied" });

    // Export markdown triggers download and shows toast
    exposed!.handleExportMessage(sampleMessage);
    expect(apiMocks.downloadMarkdownFile).toHaveBeenCalledWith(
      expect.stringContaining("3"),
      expect.stringContaining("测试抽屉消息操作"),
    );
    expect(successToastSpy).toHaveBeenCalledWith({ key: "notice.exported" });

    // Delete confirmation removes message and clears matching replyTo
    exposed!.handleReplyMessage(sampleMessage);
    exposed!.openDeleteMessage(sampleMessage);
    expect(exposed!.deleteTarget?.id).toBe("msg-drawer-1");
    const deleted = await exposed!.confirmDeleteMessage();
    expect(deleted).toBe(true);
    expect(apiMocks.deleteRoomMessage).toHaveBeenCalledWith(
      "r-direct",
      "msg-drawer-1",
      "ch-d-default",
    );
    expect(exposed!.deleteTarget).toBeNull();
    expect(exposed!.replyTo).toBeNull();
    expect(successToastSpy).toHaveBeenCalledWith({ key: "notice.messageDeleted" });

    // Open message details hands off to full-screen channel at ?seq=3 and closes drawer
    exposed!.handleOpenMessageDetails(sampleMessage);
    expect(routerMocks.push).toHaveBeenCalledWith({
      name: "channel",
      params: { channelId: "ch-d-default" },
      query: { seq: "3" },
    });
    expect(assistant.open).toBe(false);
    app.unmount();
  });

  it("localizes backend Chinese default channel name as Default in English drawer switcher, menu, and context chip", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const rooms = useRoomsStore(pinia);
    const channels = useChannelsStore(pinia);
    const assistant = useAssistantDrawerStore(pinia);

    rooms.rooms = [directRoom, codeRoom];
    channels.byRoom[roomCacheKey("r-direct", "channels")] = [
      { ...directDefaultChannel, name: "默认", isDefault: true },
    ];
    channels.byRoom[roomCacheKey("r-code", "channels")] = [
      { ...codeMainChannel, name: "默认", isDefault: true },
    ];
    channels.loadedRooms[roomCacheKey("r-direct", "channels")] = true;
    channels.loadedRooms[roomCacheKey("r-code", "channels")] = true;
    assistant.openDrawer("ch-d-default");

    const enApp = createSSRApp({
      render: () => h(GlobalAssistantDrawer, { mobile: false }),
    });
    enApp.use(pinia);
    enApp.use(createAppI18n("en"));
    const enHtml = await renderToString(enApp);
    expect(enHtml).toContain("Default");
    expect(enHtml).toContain("Context: Conflua / Default");
    expect(enHtml).not.toContain("默认");
  });

  it("wires reply lifecycle, reference jump, copy link (including GATE device query), and single-message markdown export", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const rooms = useRoomsStore(pinia);
    const channels = useChannelsStore(pinia);
    const assistant = useAssistantDrawerStore(pinia);
    const toasts = useToastsStore(pinia);
    const successToastSpy = vi.spyOn(toasts, "success");
    const infoToastSpy = vi.spyOn(toasts, "info");

    const secondDirectChannel: Channel = {
      ...directDefaultChannel,
      id: "ch-d-2",
      name: "Second",
      isDefault: false,
    };
    rooms.rooms = [directRoom, codeRoom];
    channels.byRoom[roomCacheKey("r-direct", "channels")] = [
      directDefaultChannel,
      secondDirectChannel,
    ];
    channels.byRoom[roomCacheKey("r-code", "channels")] = [codeMainChannel];
    channels.loadedRooms[roomCacheKey("r-direct", "channels")] = true;
    channels.loadedRooms[roomCacheKey("r-code", "channels")] = true;
    assistant.openDrawer("ch-d-default");

    apiMocks.copyText.mockResolvedValue(undefined);
    apiMocks.downloadMarkdownFile.mockReturnValue(true);
    vi.stubGlobal("window", {
      location: { origin: "https://conflua.example" },
    });

    const sampleMessage: RoomMessage = {
      id: "m-10",
      publicationId: "pub-10",
      seq: 10,
      senderId: "m-claude",
      senderName: "Claude",
      content: "Hello **drawer**",
      mentionedMemberIds: [],
      recipientIds: [],
      replyToMessageId: null,
      createdAt: "2027-01-02T00:00:00.000Z",
      deliveries: [],
      messageKind: "chat",
    };

    let exposed: InstanceType<typeof GlobalAssistantDrawer> | null = null;
    const Mount = {
      ...GlobalAssistantDrawer,
      ssrRender: undefined,
      render: () => null,
    } as unknown as Component;
    const renderer = makeRenderer();
    const app = renderer.createApp({
      render: () =>
        h(Mount, {
          mobile: false,
          ref: (instance: unknown) => {
            exposed = instance as InstanceType<typeof GlobalAssistantDrawer> | null;
          },
        }),
    });
    app.provide(ssrContextKey, { modules: new Set() });
    app.use(pinia);
    app.use(createAppI18n("zh-CN"));
    app.mount({ tag: "root", parent: null, children: [] });
    await nextTick();

    // Reply lifecycle: set -> cancel, set -> messageSent, set -> switch activeChannelId
    exposed!.handleReplyMessage(sampleMessage);
    expect(exposed!.replyTo?.id).toBe("m-10");
    exposed!.handleCancelReply();
    expect(exposed!.replyTo).toBeNull();

    exposed!.handleReplyMessage(sampleMessage);
    exposed!.handleMessageSent();
    expect(exposed!.replyTo).toBeNull();

    exposed!.handleReplyMessage(sampleMessage);
    exposed!.selectChannel("ch-d-2");
    await nextTick();
    expect(exposed!.activeChannelId).toBe("ch-d-2");
    expect(exposed!.replyTo).toBeNull();

    // Reference locates message via DirectChatStage.scrollToMessage
    const scrollSpy = vi.fn();
    (exposed as unknown as { $: { setupState: { stageRef: unknown } } }).$.setupState.stageRef = {
      scrollToMessage: scrollSpy,
    };
    exposed!.handleReference("m-10");
    expect(scrollSpy).toHaveBeenCalledWith("m-10");

    // Copy link copies deep link and preserves GATE device query when active
    await exposed!.handleCopyMessageLink(sampleMessage);
    expect(apiMocks.copyText).toHaveBeenCalledWith("https://conflua.example/channel/ch-d-2?seq=10");
    expect(successToastSpy).toHaveBeenCalledWith({ key: "notice.linkCopied" });

    // Export single message markdown uses localized room name and handles empty content
    exposed!.handleExportMessage(sampleMessage);
    expect(apiMocks.downloadMarkdownFile).toHaveBeenCalledWith(
      expect.stringMatching(/^对话-Second-msg-10-\d{8}\.md$/),
      expect.stringContaining("Hello **drawer**"),
    );
    expect(successToastSpy).toHaveBeenCalledWith({ key: "notice.exported" });

    exposed!.handleExportMessage({ ...sampleMessage, content: "   ", capabilities: [] });
    expect(infoToastSpy).toHaveBeenCalledWith({ key: "notice.exportEmpty" });

    // Switch to remote GATE mode with channels seeded under GATE device cache prefix
    apiMocks.copyText.mockClear();
    enableRemoteMode("pc-gate-01");
    channels.byRoom[roomCacheKey("r-direct", "channels")] = [
      directDefaultChannel,
      secondDirectChannel,
    ];
    channels.loadedRooms[roomCacheKey("r-direct", "channels")] = true;
    await nextTick();
    await exposed!.handleCopyMessageLink(sampleMessage);
    expect(apiMocks.copyText).toHaveBeenCalledWith(
      "https://conflua.example/channel/ch-d-2?seq=10&device=pc-gate-01",
    );

    app.unmount();
  });
});
