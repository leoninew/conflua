import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, effectScope, h, ref, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();
  return {
    ...actual,
    TabsRoot: passthrough,
    TabsList: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { role: "tablist", ...attrs }, slots.default?.()),
    TabsTrigger: (props: { value?: string }, { attrs, slots }: SetupContext) =>
      h(
        "button",
        { type: "button", role: "tab", "data-tab": props.value, ...attrs },
        slots.default?.(),
      ),
    TooltipProvider: passthrough,
    TooltipRoot: passthrough,
    TooltipTrigger: passthrough,
    TooltipPortal: passthrough,
    TooltipContent: () => null,
    TooltipArrow: () => null,
    DropdownMenuRoot: passthrough,
    DropdownMenuTrigger: passthrough,
    DropdownMenuPortal: passthrough,
    DropdownMenuContent: passthrough,
    DropdownMenuItem: passthrough,
    TreeRoot: (props: { items?: unknown[] }, { attrs, slots }: SetupContext) =>
      h(
        "div",
        { role: "tree", ...attrs },
        slots.default?.({
          flattenItems: (props.items ?? []).map((value) => ({
            _id: (value as { key: string }).key,
            value,
            bind: {},
          })),
        }),
      ),
    TreeItem: (_props: Record<string, unknown>, { attrs, slots }: SetupContext) =>
      h("div", { role: "treeitem", ...attrs }, slots.default?.()),
  };
});

import ChannelBar from "@/domains/channel/ChannelBar.vue";
import MessageDetails from "@/domains/room/MessageDetails.vue";
import MessageRow from "@/domains/room/MessageRow.vue";
import MessageTimeline from "@/domains/room/MessageTimeline.vue";
import RoomConversationHeader from "@/domains/room/RoomConversationHeader.vue";
import type { RoomMainTab } from "@/domains/room/useRoomPanel";
import { useRoomWorkbenchShortcuts } from "@/domains/room/useRoomWorkbenchShortcuts";
import { createAppI18n } from "@/i18n";
import { resetKeyboardShortcutsForTest } from "@/services/keyboardShortcuts";
import type { Member, RoomMessage } from "@/services/roomApi";
import { useDirectChatStore } from "@/stores/directChat";

const baseMember: Member = {
  id: "m-agent",
  kind: "agent",
  sessionId: "s-1",
  name: "Claude",
  initials: "C",
  presence: "available",
  activity: "",
  activitySource: "session",
  observedAt: null,
  deletedAt: null,
};

const baseMessage: RoomMessage = {
  id: "msg-1",
  publicationId: "pub-1",
  seq: 1,
  senderId: "m-agent",
  senderName: "Claude",
  content: "Hello",
  mentionedMemberIds: [],
  recipientIds: [],
  replyToMessageId: null,
  createdAt: "2027-01-02T00:00:00.000Z",
  deliveries: [],
  messageKind: "chat",
  directMeta: {
    runtime: "claude",
    model: "claude-sonnet-4-6",
    turnId: "t-1",
  },
};

describe("direct room UI trimming and zero regression", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    resetKeyboardShortcutsForTest();
  });

  afterEach(() => {
    resetKeyboardShortcutsForTest();
    vi.unstubAllGlobals();
  });

  it("hides tasks and mobile members tabs in RoomConversationHeader when directMode is true, and keeps them for regular rooms", async () => {
    const i18n = createAppI18n("zh-CN");
    const baseProps = {
      activeMainTab: "chat" as RoomMainTab,
      searchExpanded: false,
      searchActive: false,
      searchResultsOpen: false,
      searchLoading: false,
      searchResultCount: 0,
      searchHasMore: false,
      searchActiveIndex: -1,
      searchText: "",
      searchDisabled: false,
      drawerOpen: false,
      isArchivedChannel: false,
      taskCreateDisabled: false,
    };

    const directMobileApp = createSSRApp({
      render: () =>
        h(RoomConversationHeader, {
          ...baseProps,
          mobile: true,
          directMode: true,
        }),
    });
    directMobileApp.use(i18n);
    const directMobileHtml = await renderToString(directMobileApp);
    expect(directMobileHtml).not.toContain('data-tab="tasks"');
    expect(directMobileHtml).not.toContain('data-tab="members"');
    expect(directMobileHtml).toContain('data-tab="channels"');
    expect(directMobileHtml).toContain(">对话<");

    const regularMobileApp = createSSRApp({
      render: () =>
        h(RoomConversationHeader, {
          ...baseProps,
          mobile: true,
          directMode: false,
        }),
    });
    regularMobileApp.use(i18n);
    const regularMobileHtml = await renderToString(regularMobileApp);
    expect(regularMobileHtml).toContain('data-tab="tasks"');
    expect(regularMobileHtml).toContain('data-tab="members"');
  });

  it("hides queue tab and forces details panel in MessageDetails when directMode is true", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const i18n = createAppI18n("zh-CN");

    const directApp = createSSRApp({
      render: () =>
        h(
          MessageDetails,
          {
            roomId: "direct-1",
            channelId: "ch-1",
            detailsTab: "queue",
            directMode: true,
            readonly: false,
            message: baseMessage,
            members: [baseMember],
            sessions: [],
          },
          {
            queue: () => h("div", { class: "queue-slot-marker" }, "QUEUE"),
          },
        ),
    });
    directApp.use(pinia);
    directApp.use(i18n);
    const directHtml = await renderToString(directApp);
    expect(directHtml).not.toContain("detail-mode-tabs");
    expect(directHtml).not.toContain("queue-slot-marker");

    const regularApp = createSSRApp({
      render: () =>
        h(
          MessageDetails,
          {
            roomId: "room-1",
            channelId: "ch-1",
            detailsTab: "queue",
            directMode: false,
            readonly: false,
            message: baseMessage,
            members: [baseMember],
            sessions: [],
          },
          {
            queue: () => h("div", { class: "queue-slot-marker" }, "QUEUE"),
          },
        ),
    });
    regularApp.use(pinia);
    regularApp.use(i18n);
    const regularHtml = await renderToString(regularApp);
    expect(regularHtml).toContain("detail-mode-tabs");
    expect(regularHtml).toContain("queue-slot-marker");
  });

  it("simplifies MessageRow header in directMode and renders system_notice strictly from directMeta", async () => {
    const i18n = createAppI18n("zh-CN");
    const rowBase = {
      isOptimistic: false,
      showDateDivider: false,
      dateLabel: "",
      showMinuteDivider: false,
      minuteLabel: "12:00",
      isSelected: false,
      isSpeaking: false,
      isMenuOpen: false,
      isCollapsed: false,
      showCollapseToggle: false,
      isJumpTarget: false,
      isUser: false,
      authorName: "Claude",
      authorMember: baseMember,
      recipients: [{ id: "r1", member: { id: "r1", name: "Bob" } }],
      renderedContent: "<p>Hello</p>",
      remainingCapabilities: [],
      skillDescriptions: new Map<string, string>(),
      referenceLabel: "#1",
      readonly: false,
      busy: false,
      speechSupported: false,
      interruptingMemberIds: [],
      resumingMemberIds: [],
      closingSessionMemberIds: [],
    };

    const directApp = createSSRApp({
      render: () => h(MessageRow, { ...rowBase, message: baseMessage, directMode: true }),
    });
    directApp.use(i18n);
    const directHtml = await renderToString(directApp);
    expect(directHtml).not.toContain("message-mentions");
    expect(directHtml).not.toContain("message-route-arrow");
    expect(directHtml).toContain("message-direct-model");
    expect(directHtml).toContain("claude-sonnet-4-6");

    const noticeApp = createSSRApp({
      render: () =>
        h(MessageRow, {
          ...rowBase,
          directMode: true,
          message: {
            ...baseMessage,
            id: "notice-1",
            senderName: "Wrong Stale Member",
            messageKind: "system_notice",
            content: "raw notice",
            directMeta: {
              noticeKind: "agent_switched",
              runtime: "claude",
              model: "claude-sonnet-4-6",
            },
          },
        }),
    });
    noticeApp.use(i18n);
    const noticeHtml = await renderToString(noticeApp);
    expect(noticeHtml).toContain('data-testid="direct-system-notice"');
    expect(noticeHtml).toContain("已切换至 Claude Code（claude-sonnet-4-6）· 将以新上下文继续对话");
    expect(noticeHtml).not.toContain("Wrong Stale Member");

    const regularApp = createSSRApp({
      render: () => h(MessageRow, { ...rowBase, message: baseMessage, directMode: false }),
    });
    regularApp.use(i18n);
    const regularHtml = await renderToString(regularApp);
    expect(regularHtml).toContain("message-mentions");
    expect(regularHtml).toContain("message-route-arrow");
  });

  it("adapts ChannelBar labels and runtime icons when directMode is true", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const directStore = useDirectChatStore(pinia);
    directStore.entries["ch-default"] = {
      state: {
        roomId: "direct-1",
        channelId: "ch-default",
        runtime: "claude",
        model: "claude-sonnet-4-6",
        reasoningEffort: "high",
        memberId: "m-claude",
        sessionId: "s-1",
        presence: "available",
        activeTurn: null,
      },
      activeTurn: null,
      lastOutcome: null,
      loading: false,
      sending: false,
      interrupting: false,
      error: null,
      settledTurnIds: [],
      settledMessageIds: [],
    };
    const defaultChannel = {
      id: "ch-default",
      roomId: "direct-1",
      name: "default",
      description: "",
      workingPath: "/home/alice/.conflua/chats",
      isDefault: true,
      status: "active" as const,
      workspaceKind: "existing" as const,
      createdAt: null,
    };

    const i18n = createAppI18n("zh-CN");
    const directApp = createSSRApp({
      render: () =>
        h(ChannelBar, {
          roomId: "direct-1",
          defaultChannel,
          channels: [],
          archivedChannels: [],
          channelId: "ch-default",
          directMode: true,
          disabled: false,
        }),
    });
    directApp.use(pinia);
    directApp.use(i18n);
    const directHtml = await renderToString(directApp);
    expect(directHtml).toContain("对话");
    expect(directHtml).toContain("新建对话");
    expect(directHtml).toContain("对话列表");

    const regularApp = createSSRApp({
      render: () =>
        h(ChannelBar, {
          roomId: "room-1",
          defaultChannel: { ...defaultChannel, roomId: "room-1" },
          channels: [],
          archivedChannels: [],
          channelId: "ch-default",
          directMode: false,
          disabled: false,
        }),
    });
    regularApp.use(pinia);
    regularApp.use(i18n);
    const regularHtml = await renderToString(regularApp);
    expect(regularHtml).toContain("聊天频道");
    expect(regularHtml).toContain(i18n.global.t("channel.create"));
  });

  it("disables switch-tab-tasks shortcut when tasksEnabled returns false while keeping other shortcuts active", () => {
    const handlers: Array<(event: KeyboardEvent) => void> = [];
    vi.stubGlobal("window", {
      addEventListener: (type: string, fn: (event: KeyboardEvent) => void) => {
        if (type === "keydown") {
          handlers.push(fn);
        }
      },
      removeEventListener: vi.fn(),
    });
    vi.stubGlobal("navigator", { platform: "MacIntel", userAgent: "Mozilla/5.0 (Macintosh)" });

    const sidebarView = ref<"channels" | "files">("channels");
    const activeMainTab = ref<RoomMainTab>("chat");
    const scope = effectScope();
    scope.run(() => {
      useRoomWorkbenchShortcuts({
        active: () => true,
        mobile: () => false,
        hasRoomContext: () => true,
        isArchivedChannel: () => false,
        tasksEnabled: () => false,
        drawerOpen: () => false,
        orderedActiveChannels: () => [{ id: "ch-1" }],
        currentChannelId: () => "ch-1",
        sidebarView,
        activeMainTab,
        selectChannel: vi.fn(),
        focusEditorInChat: vi.fn(),
        openSearch: vi.fn(),
        toggleNavigation: vi.fn(),
        toggleDetails: vi.fn(),
      });
    });

    const tasksShortcutEvent = {
      code: "Digit2",
      key: "2",
      altKey: true,
      ctrlKey: false,
      metaKey: false,
      shiftKey: false,
      repeat: false,
      isComposing: false,
      keyCode: 0,
      preventDefault: vi.fn(),
      stopPropagation: vi.fn(),
    } as unknown as KeyboardEvent;

    handlers.forEach((fn) => fn(tasksShortcutEvent));
    expect(activeMainTab.value).toBe("chat");
    scope.stop();
  });

  it("forwards directMode to MessageRow and renders #after-messages even when messages is empty", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const i18n = createAppI18n("zh-CN");

    const withMessagesApp = createSSRApp({
      render: () =>
        h(
          MessageTimeline,
          {
            directMode: true,
            messages: [
              {
                ...baseMessage,
                id: "n-1",
                senderName: "Stale Name",
                messageKind: "system_notice",
                content: "raw",
                directMeta: {
                  noticeKind: "agent_switched",
                  runtime: "claude",
                  model: "claude-sonnet-4-6",
                },
              },
              {
                ...baseMessage,
                id: "m-2",
                recipientIds: ["r1"],
              },
            ],
            members: [baseMember],
            sessions: [],
            loading: false,
            unavailable: false,
            hasMore: false,
            hasNewer: false,
            loadingOlder: false,
          },
          {
            "after-messages": () =>
              h("div", { "data-testid": "after-messages-marker" }, "STREAMING"),
          },
        ),
    });
    withMessagesApp.use(pinia);
    withMessagesApp.use(i18n);
    const withMessagesHtml = await renderToString(withMessagesApp);
    expect(withMessagesHtml).toContain('data-testid="direct-system-notice"');
    expect(withMessagesHtml).not.toContain("Stale Name");
    expect(withMessagesHtml).not.toContain("message-route-arrow");
    expect(withMessagesHtml).toContain("message-direct-model");
    expect(withMessagesHtml).toContain('data-testid="after-messages-marker"');

    const emptyStreamingApp = createSSRApp({
      render: () =>
        h(
          MessageTimeline,
          {
            directMode: true,
            hasAfterMessages: true,
            messages: [],
            members: [baseMember],
            sessions: [],
            loading: false,
            unavailable: false,
            hasMore: false,
            hasNewer: false,
            loadingOlder: false,
          },
          {
            "after-messages": () =>
              h("div", { "data-testid": "empty-streaming-marker" }, "FIRST_TURN"),
          },
        ),
    });
    emptyStreamingApp.use(pinia);
    emptyStreamingApp.use(i18n);
    const emptyStreamingHtml = await renderToString(emptyStreamingApp);
    expect(emptyStreamingHtml).toContain('data-testid="empty-streaming-marker"');
  });
});
