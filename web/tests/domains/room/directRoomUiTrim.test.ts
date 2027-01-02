import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, effectScope, h, ref, type Component, type SetupContext } from "vue";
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
import MemberActionMenuButton from "@/domains/room/MemberActionMenuButton.vue";
import MessageDetails from "@/domains/room/MessageDetails.vue";
import MessageRow from "@/domains/room/MessageRow.vue";
import MessageTimeline from "@/domains/room/MessageTimeline.vue";
import { buildMessageContextMenuItems } from "@/domains/room/messageContextMenu";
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
    expect(directMobileHtml).not.toContain("details-toggle");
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
    expect(regularMobileHtml).toContain("details-toggle");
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
    expect(directHtml).not.toContain("claude-sonnet-4-6");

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
    const chatArticleMatch = withMessagesHtml.match(
      /<article[^>]*data-message-id="m-2"[\s\S]*?<\/article>/,
    );
    expect(chatArticleMatch).not.toBeNull();
    expect(chatArticleMatch![0]).not.toContain("claude-sonnet-4-6");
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

  it("restricts MemberActionMenuButton in directMode to safe read-only actions and keeps regular rooms unchanged", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const i18n = createAppI18n("en");

    // Wrap MemberActionMenuButton to trigger its real openLazyMenu() before SSR template render
    const OpenedMenu = {
      ...MemberActionMenuButton,
      setup(props: Record<string, unknown>, ctx: SetupContext) {
        const setupFn = (
          MemberActionMenuButton as unknown as {
            setup: (p: Record<string, unknown>, c: SetupContext) => Record<string, unknown>;
          }
        ).setup;
        const result = setupFn(props, ctx);
        (result.openLazyMenu as () => void)();
        return result;
      },
    } as unknown as Component;

    async function renderOpenedMenuHtml(directMode: boolean): Promise<string> {
      const app = createSSRApp({
        render: () =>
          h(OpenedMenu, {
            member: baseMember,
            actionMember: baseMember,
            appearance: "author",
            directMode,
            showFilterMessages: true,
          }),
      });
      app.use(pinia);
      app.use(i18n);
      return renderToString(app);
    }

    const directMenuHtml = await renderOpenedMenuHtml(true);
    expect(directMenuHtml).not.toContain(i18n.global.t("terminal.open"));
    expect(directMenuHtml).toContain(i18n.global.t("sidebar.filterMessages"));
    expect(directMenuHtml).not.toContain(i18n.global.t("timeline.view"));
    expect(directMenuHtml).not.toContain(i18n.global.t("sidebar.sendMessage"));
    expect(directMenuHtml).not.toContain(i18n.global.t("sidebar.switchToExternal"));
    expect(directMenuHtml).not.toContain(i18n.global.t("common.edit"));
    expect(directMenuHtml).not.toContain(i18n.global.t("sidebar.closeSession"));
    expect(directMenuHtml).not.toContain(i18n.global.t("common.delete"));

    // Regular project keeps full member management menu items
    const regularMenuHtml = await renderOpenedMenuHtml(false);
    expect(regularMenuHtml).toContain(i18n.global.t("timeline.view"));
    expect(regularMenuHtml).toContain(i18n.global.t("sidebar.sendMessage"));
    expect(regularMenuHtml).toContain(i18n.global.t("sidebar.switchToExternal"));
    expect(regularMenuHtml).toContain(i18n.global.t("common.edit"));
    expect(regularMenuHtml).toContain(i18n.global.t("sidebar.closeSession"));
    expect(regularMenuHtml).toContain(i18n.global.t("common.delete"));

    // Without filter action and without session, directMode button must be disabled
    const noSessionMember: Member = { ...baseMember, sessionId: null };
    const disabledApp = createSSRApp({
      render: () =>
        h(MemberActionMenuButton, {
          member: noSessionMember,
          actionMember: noSessionMember,
          appearance: "author",
          directMode: true,
          showFilterMessages: false,
        }),
    });
    disabledApp.use(pinia);
    disabledApp.use(i18n);
    const disabledHtml = await renderToString(disabledApp);
    expect(disabledHtml).toContain("disabled");

    // Right-click member context menu in directMode keeps only safe read-only entries
    const directCtxItems = buildMessageContextMenuItems({
      hit: { kind: "member", memberId: baseMember.id },
      message: baseMessage,
      isOptimistic: false,
      readonly: false,
      directMode: true,
      showDirectFilterAction: true,
      busy: false,
      speechSupported: false,
      isSpeaking: false,
      showCollapseToggle: false,
      isCollapsed: false,
      canOpenLocalActions: false,
      targetMember: baseMember,
      t: (key) => i18n.global.t(key),
      callbacks: {
        copySelection: vi.fn(),
        copyCode: vi.fn(),
        copyPath: vi.fn(),
        copyUrl: vi.fn(),
        copyImageUrl: vi.fn(),
        openWorkspaceFile: vi.fn(),
        openWorkspaceFileExternal: vi.fn(),
        openExternalLink: vi.fn(),
        viewFullImage: vi.fn(),
        downloadImage: vi.fn(),
        reply: vi.fn(),
        copyMessage: vi.fn(),
        toggleSpeak: vi.fn(),
        viewDetails: vi.fn(),
        copyLink: vi.fn(),
        exportMessage: vi.fn(),
        toggleCollapse: vi.fn(),
        deleteMessage: vi.fn(),
        onMemberAction: vi.fn(),
      },
    });
    const directCtxIds = directCtxItems.map((item) => item.id);
    expect(directCtxIds).toEqual(["filterMessages"]);
  });

  it("renders MessageDetails sender as plain display in directMode and hides stale sender on system_notice", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const i18n = createAppI18n("en");

    // Normal direct chat message: sender is plain text identity, NOT a clickable Select member button
    const directDetailApp = createSSRApp({
      render: () =>
        h(MessageDetails, {
          roomId: "direct-1",
          channelId: "ch-1",
          detailsTab: "details",
          directMode: true,
          readonly: false,
          message: baseMessage,
          members: [baseMember],
          sessions: [],
        }),
    });
    directDetailApp.use(pinia);
    directDetailApp.use(i18n);
    const directDetailHtml = await renderToString(directDetailApp);
    expect(directDetailHtml).not.toContain('aria-label="Select member: Claude"');
    expect(directDetailHtml).toContain("Claude");

    // Regular project keeps clickable MemberRecipientButton
    const regularDetailApp = createSSRApp({
      render: () =>
        h(MessageDetails, {
          roomId: "room-1",
          channelId: "ch-1",
          detailsTab: "details",
          directMode: false,
          readonly: false,
          message: baseMessage,
          members: [baseMember],
          sessions: [],
        }),
    });
    regularDetailApp.use(pinia);
    regularDetailApp.use(i18n);
    const regularDetailHtml = await renderToString(regularDetailApp);
    expect(regularDetailHtml).toContain('aria-label="Select member: Claude"');

    // system_notice message must NOT display stale FK senderName ("Antigravity")
    const noticeMessage: RoomMessage = {
      ...baseMessage,
      id: "notice-3",
      seq: 3,
      senderName: "Antigravity",
      messageKind: "system_notice",
      content: "Switched to Codex",
      directMeta: {
        noticeKind: "agent_switched",
        runtime: "codex",
        model: "group/ds",
      },
    };
    const noticeDetailApp = createSSRApp({
      render: () =>
        h(MessageDetails, {
          roomId: "direct-1",
          channelId: "ch-1",
          detailsTab: "details",
          directMode: true,
          readonly: false,
          message: noticeMessage,
          members: [baseMember],
          sessions: [],
        }),
    });
    noticeDetailApp.use(pinia);
    noticeDetailApp.use(i18n);
    const noticeDetailHtml = await renderToString(noticeDetailApp);
    expect(noticeDetailHtml).toContain("System notice");
    expect(noticeDetailHtml).toContain("Switched to Codex (group/ds)");
    expect(noticeDetailHtml).not.toContain("Antigravity");
    expect(noticeDetailHtml).not.toContain('aria-label="Select member:');
  });

  it("renders runtime brand icon and localized human User label in directMode even when members is empty", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const i18nEn = createAppI18n("en");

    const standaloneMessages: RoomMessage[] = [
      {
        ...baseMessage,
        id: "u-1",
        seq: 1,
        senderId: "human-1",
        senderName: "用户",
        content: "Hi",
        directMeta: null,
      },
      {
        ...baseMessage,
        id: "a-1",
        seq: 2,
        senderId: "agent-ag",
        senderName: "Antigravity",
        content: "Hello!",
        directMeta: {
          runtime: "antigravity",
          model: "gemini-3",
          turnId: "t-ag",
        },
      },
    ];

    const app = createSSRApp({
      render: () =>
        h(MessageTimeline, {
          directMode: true,
          messages: standaloneMessages,
          members: [],
          sessions: [],
          loading: false,
          unavailable: false,
          hasMore: false,
          hasNewer: false,
          loadingOlder: false,
        }),
    });
    app.use(pinia);
    app.use(i18nEn);
    const html = await renderToString(app);
    // Human message shows localized "User" (not raw Chinese "用户") and lucide user-round icon
    expect(html).toContain(">User<");
    expect(html).not.toContain(">用户<");
    expect(html).toContain("lucide-user-round");
    // Agent message renders Antigravity brand icon SVG (not generic lucide-bot) even with empty members
    expect(html).toContain("M19.94 20.59c1.09.82");
    expect(html).not.toContain("lucide-bot");
  });

  it("hides view-details and delete-message in drawer mode while keeping them in fullscreen direct and regular rooms", async () => {
    const i18n = createAppI18n("zh-CN");
    const t = i18n.global.t;
    const rowBase = {
      message: baseMessage,
      isOptimistic: false,
      showDateDivider: false,
      dateLabel: "",
      showMinuteDivider: false,
      minuteLabel: "12:00",
      isSelected: false,
      isSpeaking: false,
      isMenuOpen: true,
      isCollapsed: false,
      showCollapseToggle: false,
      isJumpTarget: false,
      isUser: false,
      authorName: "Claude",
      authorMember: baseMember,
      recipients: [],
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

    const drawerRowApp = createSSRApp({
      render: () =>
        h(MessageRow, {
          ...rowBase,
          directMode: true,
          showDetailsAction: false,
          showDeleteAction: false,
        }),
    });
    drawerRowApp.use(i18n);
    const drawerRowHtml = await renderToString(drawerRowApp);
    expect(drawerRowHtml).not.toContain(t("timeline.view"));
    expect(drawerRowHtml).not.toContain(t("common.delete"));
    expect(drawerRowHtml).toContain(t("timeline.copyLink"));
    expect(drawerRowHtml).toContain(t("channel.exportMarkdown"));

    const fullscreenDirectRowApp = createSSRApp({
      render: () => h(MessageRow, { ...rowBase, directMode: true }),
    });
    fullscreenDirectRowApp.use(i18n);
    const fullscreenDirectRowHtml = await renderToString(fullscreenDirectRowApp);
    expect(fullscreenDirectRowHtml).toContain(t("timeline.view"));
    expect(fullscreenDirectRowHtml).toContain(t("common.delete"));

    const regularRowApp = createSSRApp({
      render: () => h(MessageRow, { ...rowBase, directMode: false }),
    });
    regularRowApp.use(i18n);
    const regularRowHtml = await renderToString(regularRowApp);
    expect(regularRowHtml).toContain(t("timeline.view"));
    expect(regularRowHtml).toContain(t("common.delete"));

    const callbacks = {
      copySelection: vi.fn(),
      copyCode: vi.fn(),
      copyPath: vi.fn(),
      copyUrl: vi.fn(),
      copyImageUrl: vi.fn(),
      openWorkspaceFile: vi.fn(),
      openWorkspaceFileExternal: vi.fn(),
      openExternalLink: vi.fn(),
      viewFullImage: vi.fn(),
      downloadImage: vi.fn(),
      reply: vi.fn(),
      copyMessage: vi.fn(),
      toggleSpeak: vi.fn(),
      viewDetails: vi.fn(),
      copyLink: vi.fn(),
      exportMessage: vi.fn(),
      toggleCollapse: vi.fn(),
      deleteMessage: vi.fn(),
      onMemberAction: vi.fn(),
    };
    const drawerCtxBase = {
      message: baseMessage,
      isOptimistic: false,
      readonly: false,
      directMode: true,
      showDirectFilterAction: false,
      showDetailsAction: false,
      showDeleteAction: false,
      busy: false,
      speechSupported: false,
      isSpeaking: false,
      showCollapseToggle: false,
      isCollapsed: false,
      canOpenLocalActions: false,
      t,
      callbacks,
    };

    const drawerMsgIds = buildMessageContextMenuItems({
      ...drawerCtxBase,
      hit: { kind: "message" },
    }).map((item) => item.id ?? item.kind);
    expect(drawerMsgIds).not.toContain("view-details");
    expect(drawerMsgIds).not.toContain("delete-message");
    expect(drawerMsgIds).toEqual(["reply", "copy", "separator", "copy-link", "export-message"]);

    const drawerCodeIds = buildMessageContextMenuItems({
      ...drawerCtxBase,
      hit: { kind: "code", code: "const x = 1;" },
    }).map((item) => item.id ?? item.kind);
    expect(drawerCodeIds).toEqual(["copy-code", "separator", "reply", "copy-link"]);

    const fullMsgIds = buildMessageContextMenuItems({
      ...drawerCtxBase,
      showDetailsAction: true,
      showDeleteAction: true,
      hit: { kind: "message" },
    }).map((item) => item.id ?? item.kind);
    expect(fullMsgIds).toContain("view-details");
    expect(fullMsgIds).toContain("delete-message");
  });
});
