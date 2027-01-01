import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, h, nextTick, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import type { Channel } from "@/services/channelApi";
import { resetDesktopShellUxForTest } from "@/services/desktopShellUx";
import { resetRemoteContextForTest, selectDesktopPeer } from "@/services/remoteContext";
import type { Member, RoomMessage } from "@/services/roomApi";
import type * as desktopBridgeModule from "@/services/shell/desktopBridge";
import { useToastsStore } from "@/stores/toasts";
import { desktopPeer } from "../../fixtures/desktopPeer";

const desktopBridgeMocks = vi.hoisted(() => ({
  bridge: undefined as desktopBridgeModule.DesktopShellBridge | undefined,
}));

vi.mock("@/services/shell/desktopBridge", async (importOriginal) => {
  const actual = await importOriginal<typeof desktopBridgeModule>();
  return {
    ...actual,
    getDesktopShellBridge: () =>
      typeof window !== "undefined" &&
      window.__confluaDesktopShell?.kind === "tauri" &&
      desktopBridgeMocks.bridge
        ? desktopBridgeMocks.bridge
        : actual.getDesktopShellBridge(),
  };
});

type CapturedMenuItem = {
  label: string;
  disabled: boolean;
  onSelect?: () => void;
};

const capturedItems: CapturedMenuItem[] = [];

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  const DropdownMenuItem = (props: Record<string, unknown>, { attrs, slots }: SetupContext) => {
    const rendered = slots.default?.() ?? [];
    const text = rendered
      .map((vnode) => (typeof vnode.children === "string" ? vnode.children : ""))
      .join("")
      .trim();
    const disabled = Boolean(props.disabled ?? attrs.disabled);
    const onSelect = attrs.onSelect ?? props.onSelect;
    capturedItems.push({
      label: text,
      disabled,
      onSelect: typeof onSelect === "function" ? (onSelect as () => void) : undefined,
    });
    return h("button", { type: "button", disabled }, rendered);
  };

  return {
    ...actual,
    DropdownMenuContent: passthrough,
    DropdownMenuItem,
    DropdownMenuPortal: passthrough,
    DropdownMenuRoot: passthrough,
    DropdownMenuTrigger: passthrough,
  };
});

import MessageDetails from "@/domains/room/MessageDetails.vue";

function makeArchivedChannel(overrides: Partial<Channel> = {}): Channel {
  return {
    id: "ch-arch",
    roomId: "room-1",
    name: "Archived API",
    description: "Archived description",
    workingPath: "D:/work/conflua",
    isDefault: false,
    status: "archived",
    workspaceKind: "existing",
    createdAt: null,
    archivedAt: "2026-12-01T00:00:00Z",
    ...overrides,
  };
}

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

function makeWorktreeChannel(overrides: Partial<Channel> = {}): Channel {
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

describe("MessageDetails channel menu", () => {
  beforeEach(() => {
    capturedItems.length = 0;
    setActivePinia(createPinia());
    resetRemoteContextForTest();
    resetDesktopShellUxForTest();
  });

  afterEach(() => {
    desktopBridgeMocks.bridge = undefined;
    resetRemoteContextForTest();
    resetDesktopShellUxForTest();
    vi.unstubAllGlobals();
    vi.clearAllMocks();
  });

  it("renders Edit, Export Markdown, Restore, and Delete in archived channel details, respects busy, and emits events", async () => {
    const i18n = createAppI18n("en");
    const archivedChannel = makeArchivedChannel();
    const onEditChannel = vi.fn();
    const onExportChannel = vi.fn();
    const onUnarchiveChannel = vi.fn();
    const onDeleteChannel = vi.fn();

    const mountWithBusy = async (busy: boolean) => {
      capturedItems.length = 0;
      const app = createSSRApp({
        setup() {
          return () =>
            h(MessageDetails, {
              readonly: true,
              roomId: "room-1",
              channelId: archivedChannel.id,
              channel: archivedChannel,
              members: [],
              sessions: [],
              busy,
              onEditChannel,
              onExportChannel,
              onUnarchiveChannel,
              onDeleteChannel,
            });
        },
      });
      app.use(createPinia());
      app.use(i18n);
      await renderToString(app);
    };

    await mountWithBusy(false);

    expect(capturedItems.map((item) => item.label)).toEqual([
      i18n.global.t("common.edit"),
      i18n.global.t("channel.exportMarkdown"),
      i18n.global.t("channel.restoreAction"),
      i18n.global.t("common.delete"),
    ]);
    expect(capturedItems.every((item) => item.disabled === false)).toBe(true);

    capturedItems[0]!.onSelect?.();
    expect(onEditChannel).toHaveBeenCalledOnce();
    expect(onEditChannel).toHaveBeenCalledWith(archivedChannel);

    capturedItems[1]!.onSelect?.();
    expect(onExportChannel).toHaveBeenCalledOnce();
    expect(onExportChannel).toHaveBeenCalledWith(archivedChannel);
    expect(onUnarchiveChannel).not.toHaveBeenCalled();
    expect(onDeleteChannel).not.toHaveBeenCalled();

    await mountWithBusy(true);
    expect(capturedItems[0]!.disabled).toBe(true);
    expect(capturedItems[1]!.disabled).toBe(true);
  });

  it("renders Export Markdown and local desktop workspace open actions across default, custom, and archived channel details", async () => {
    const i18n = createAppI18n("zh-CN");
    const pinia = createPinia();
    setActivePinia(pinia);
    const defaultChannel = makeWorktreeChannel({
      id: "ch-default",
      name: "默认",
      isDefault: true,
      workspaceKind: "existing",
      workingPath: "D:/work/conflua",
    });
    const customChannel = makeWorktreeChannel({
      id: "ch-wt",
      name: "Worktree",
      workingPath: "D:/work/conflua-wt",
    });
    const archivedChannel = makeArchivedChannel({
      id: "ch-arch",
      name: "Archived WT",
      workingPath: "D:/work/conflua-arch",
    });

    const openExplorerMock = vi
      .fn()
      .mockResolvedValueOnce({ status: "ok" })
      .mockResolvedValueOnce({ status: "missing_path" })
      .mockResolvedValueOnce({ status: "not_found" });
    const openTerminalMock = vi
      .fn()
      .mockResolvedValueOnce({ status: "ok" })
      .mockResolvedValueOnce({ status: "unsupported", code: "terminal_unavailable" })
      .mockResolvedValueOnce({ status: "error" });

    desktopBridgeMocks.bridge = {
      open_workspace_in_explorer: openExplorerMock,
      open_workspace_in_terminal: openTerminalMock,
    };
    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
    });
    resetDesktopShellUxForTest();

    const onExportChannel = vi.fn();
    const renderForChannel = (channel: Channel) => {
      capturedItems.length = 0;
      const app = createSSRApp({
        render: () =>
          h(MessageDetails, {
            readonly: channel.status === "archived",
            roomId: "room-1",
            channelId: channel.id,
            channel,
            members: [],
            sessions: [],
            onExportChannel,
          }),
      });
      app.use(pinia);
      app.use(i18n);
      return renderToString(app);
    };

    const toasts = useToastsStore(pinia);
    const observedToasts: string[] = [];

    for (const channel of [defaultChannel, customChannel, archivedChannel]) {
      const html = await renderForChannel(channel);
      expect(html).toContain("导出 Markdown");
      expect(html).toContain("在文件管理器中打开");
      expect(html).toContain("在终端中打开");

      const exportItem = capturedItems.find((item) => item.label === "导出 Markdown");
      const explorerItem = capturedItems.find((item) => item.label === "在文件管理器中打开");
      const terminalItem = capturedItems.find((item) => item.label === "在终端中打开");
      expect(exportItem).toBeDefined();
      expect(explorerItem).toBeDefined();
      expect(terminalItem).toBeDefined();

      exportItem!.onSelect?.();
      for (const trigger of [() => explorerItem!.onSelect?.(), () => terminalItem!.onSelect?.()]) {
        const lastIdBefore = toasts.items.at(-1)?.id;
        trigger();
        await nextTick();
        await Promise.resolve();
        const latest = toasts.items.at(-1);
        if (latest && latest.id !== lastIdBefore) {
          observedToasts.push(latest.message.key);
        }
      }
    }

    expect(onExportChannel).toHaveBeenCalledTimes(3);
    expect(onExportChannel).toHaveBeenNthCalledWith(1, defaultChannel);
    expect(onExportChannel).toHaveBeenNthCalledWith(2, customChannel);
    expect(onExportChannel).toHaveBeenNthCalledWith(3, archivedChannel);
    expect(openExplorerMock).toHaveBeenNthCalledWith(1, "room-1", "ch-default");
    expect(openExplorerMock).toHaveBeenNthCalledWith(2, "room-1", "ch-wt");
    expect(openExplorerMock).toHaveBeenNthCalledWith(3, "room-1", "ch-arch");
    expect(openTerminalMock).toHaveBeenNthCalledWith(1, "room-1", "ch-default");
    expect(openTerminalMock).toHaveBeenNthCalledWith(2, "room-1", "ch-wt");
    expect(openTerminalMock).toHaveBeenNthCalledWith(3, "room-1", "ch-arch");
    expect(observedToasts).toEqual([
      "desktopShell.openPathMissing",
      "desktopShell.openTerminalUnavailable",
      "desktopShell.openPathMissing",
      "desktopShell.openFailed",
    ]);

    // Controlling a remote peer hides workspace open entries
    selectDesktopPeer(desktopPeer({ targetId: "peer-remote", status: "authorized" }));
    const remoteHtml = await renderForChannel(customChannel);
    expect(remoteHtml).toContain("导出 Markdown");
    expect(remoteHtml).not.toContain("在文件管理器中打开");
    expect(remoteHtml).not.toContain("在终端中打开");
    resetRemoteContextForTest();

    // Mobile viewport hides workspace open entries
    vi.stubGlobal("window", {
      matchMedia: () => ({
        matches: true,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
    });
    resetDesktopShellUxForTest();
    const mobileHtml = await renderForChannel(customChannel);
    expect(mobileHtml).toContain("导出 Markdown");
    expect(mobileHtml).not.toContain("在文件管理器中打开");
    expect(mobileHtml).not.toContain("在终端中打开");
  });
});

describe("MessageDetails channel worktree metadata", () => {
  it("renders working directory, branch, and base branch for a worktree channel", async () => {
    const html = await renderChannelDetails(makeWorktreeChannel());
    expect(html).toContain("工作目录");
    expect(html).toContain("D:/work/conflua-feature");
    expect(html).toContain("分支");
    expect(html).toContain("conflua/feature");
    expect(html).toContain("基准分支");
    expect(html).toContain("develop");
  });

  it("hides base branch row when baseBranch is null or empty on a legacy worktree channel", async () => {
    const html = await renderChannelDetails(makeWorktreeChannel({ baseBranch: null }));
    expect(html).toContain("分支");
    expect(html).toContain("conflua/feature");
    expect(html).not.toContain("基准分支");
  });

  it("does not render working directory, branch, or base branch for an ordinary channel", async () => {
    const html = await renderChannelDetails(
      makeWorktreeChannel({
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

describe("MessageDetails member presence visibility", () => {
  const agentMember: Member = {
    id: "m-arch",
    kind: "agent",
    sessionId: "session-arch",
    groupId: null,
    name: "架构",
    initials: "架构",
    presence: "available",
    activity: "Antigravity 会话空闲",
    activitySource: "antigravity",
    observedAt: null,
    deletedAt: null,
  };

  async function renderMemberDetails(readonly: boolean): Promise<string> {
    const app = createSSRApp({
      render: () =>
        h(MessageDetails, {
          readonly,
          roomId: "room-1",
          channelId: "ch-1",
          member: agentMember,
          members: [agentMember],
          sessions: [],
        }),
    });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));
    return renderToString(app);
  }

  it("shows live member presence in active channels", async () => {
    const html = await renderMemberDetails(false);
    expect(html).toContain("detail-presence");
    expect(html).toContain("状态");
    expect(html).toContain("空闲");
  });

  it("hides member presence in archived readonly channels", async () => {
    const html = await renderMemberDetails(true);
    expect(html).toContain("架构");
    expect(html).not.toContain("detail-presence");
    expect(html).not.toContain("空闲");
  });
});

describe("MessageDetails message action menu", () => {
  const sender: Member = {
    id: "m-user",
    kind: "human",
    sessionId: null,
    groupId: null,
    name: "用户",
    initials: "用户",
    presence: "available",
    activity: "",
    activitySource: "human",
    observedAt: null,
    deletedAt: null,
  };
  const message: RoomMessage = {
    id: "msg-42",
    publicationId: "pub-42",
    seq: 42,
    senderId: sender.id,
    senderName: sender.name,
    content: "Hello message",
    mentionedMemberIds: [],
    recipientIds: [],
    replyToMessageId: null,
    createdAt: "2026-12-16T08:00:00Z",
    deliveries: [],
  };

  beforeEach(() => {
    capturedItems.length = 0;
    setActivePinia(createPinia());
  });

  afterEach(() => {
    vi.clearAllMocks();
  });

  it("renders Export Markdown and Delete in active channels, respects busy, and emits events", async () => {
    const i18n = createAppI18n("zh-CN");
    const onExportMessage = vi.fn();
    const onDeleteMessage = vi.fn();

    const mountWithBusy = async (busy: boolean) => {
      capturedItems.length = 0;
      const app = createSSRApp({
        render: () =>
          h(MessageDetails, {
            readonly: false,
            roomId: "room-1",
            channelId: "ch-1",
            message,
            members: [sender],
            sessions: [],
            busy,
            onExportMessage,
            onDeleteMessage,
          }),
      });
      app.use(createPinia());
      app.use(i18n);
      return renderToString(app);
    };

    const html = await mountWithBusy(false);
    expect(html).toContain("detail-section-header");
    expect(html).toContain("detail-more-button");
    expect(html).toContain(i18n.global.t("details.manageMessage", { seq: 42 }));
    expect(capturedItems.map((item) => item.label)).toEqual([
      i18n.global.t("channel.exportMarkdown"),
      i18n.global.t("common.delete"),
    ]);
    expect(capturedItems.every((item) => item.disabled === false)).toBe(true);

    capturedItems[0]!.onSelect?.();
    expect(onExportMessage).toHaveBeenCalledOnce();
    expect(onExportMessage).toHaveBeenCalledWith(message);

    capturedItems[1]!.onSelect?.();
    expect(onDeleteMessage).toHaveBeenCalledOnce();
    expect(onDeleteMessage).toHaveBeenCalledWith(message);

    await mountWithBusy(true);
    expect(capturedItems[0]!.disabled).toBe(true);
    expect(capturedItems[1]!.disabled).toBe(true);
  });

  it("keeps Export Markdown and hides Delete in archived readonly channels", async () => {
    const i18n = createAppI18n("zh-CN");
    const onExportMessage = vi.fn();
    const app = createSSRApp({
      render: () =>
        h(MessageDetails, {
          readonly: true,
          roomId: "room-1",
          channelId: "ch-arch",
          message,
          members: [sender],
          sessions: [],
          onExportMessage,
        }),
    });
    app.use(createPinia());
    app.use(i18n);
    const html = await renderToString(app);

    expect(html).toContain("#42");
    expect(html).toContain("detail-more-button");
    expect(capturedItems.map((item) => item.label)).toEqual([
      i18n.global.t("channel.exportMarkdown"),
    ]);

    capturedItems[0]!.onSelect?.();
    expect(onExportMessage).toHaveBeenCalledOnce();
    expect(onExportMessage).toHaveBeenCalledWith(message);
  });
});

describe("MessageDetails folder menu", () => {
  beforeEach(() => {
    capturedItems.length = 0;
    setActivePinia(createPinia());
  });

  afterEach(() => {
    vi.clearAllMocks();
  });

  it("renders Close all sessions directly above Resume offline members and emits closable members", async () => {
    const i18n = createAppI18n("zh-CN");
    const onCloseMemberSessions = vi.fn();
    const members: Member[] = [
      {
        id: "m-busy",
        sessionId: "s-busy",
        kind: "agent",
        groupId: null,
        name: "忙碌",
        initials: "忙",
        presence: "busy",
        activity: "工作中",
        activitySource: "codex",
        observedAt: "2026-12-16T08:00:00Z",
        deletedAt: null,
      },
      {
        id: "m-available",
        sessionId: "s-available",
        kind: "agent",
        groupId: null,
        name: "空闲",
        initials: "空",
        presence: "available",
        activity: "空闲",
        activitySource: "codex",
        observedAt: "2026-12-16T08:00:00Z",
        deletedAt: null,
      },
      {
        id: "m-offline",
        sessionId: "s-offline",
        kind: "agent",
        groupId: null,
        name: "离线",
        initials: "离",
        presence: "offline",
        activity: "离线",
        activitySource: "codex",
        observedAt: "2026-12-16T08:00:00Z",
        deletedAt: null,
      },
    ];

    const app = createSSRApp({
      render: () =>
        h(MessageDetails, {
          readonly: false,
          roomId: "room-1",
          channelId: "ch-1",
          rootGroup: true,
          members,
          sessions: [],
          onCloseMemberSessions,
        }),
    });
    app.use(createPinia());
    app.use(i18n);
    await renderToString(app);

    expect(capturedItems.map((item) => item.label)).toEqual([
      i18n.global.t("sidebar.addMember"),
      i18n.global.t("sidebar.closeAllSessions"),
      i18n.global.t("sidebar.resumeOfflineMembers"),
    ]);
    expect(capturedItems[1]!.disabled).toBe(false);

    capturedItems[1]!.onSelect?.();
    expect(onCloseMemberSessions).toHaveBeenCalledOnce();
    expect(onCloseMemberSessions).toHaveBeenCalledWith([members[1]]);
  });
});

describe("MessageDetails member activity terminology", () => {
  beforeEach(() => {
    capturedItems.length = 0;
    setActivePinia(createPinia());
  });

  afterEach(() => {
    vi.clearAllMocks();
  });

  it.each([
    { locale: "zh-CN" as const, rowLabel: "活动", menuLabel: "查看活动" },
    { locale: "en" as const, rowLabel: "Activity", menuLabel: "View activity" },
  ])(
    "uses activity terminology in member details and menu for $locale",
    async ({ locale, rowLabel, menuLabel }) => {
      capturedItems.length = 0;
      const member: Member = {
        id: "m-agent",
        sessionId: "s-agent",
        kind: "agent",
        groupId: null,
        name: "开发",
        initials: "开",
        presence: "available",
        activity: "空闲",
        activitySource: "codex",
        observedAt: "2026-12-21T06:00:00Z",
        deletedAt: null,
      };
      const onOpenActivity = vi.fn();
      const app = createSSRApp({
        render: () =>
          h(MessageDetails, {
            readonly: false,
            roomId: "room-1",
            channelId: "ch-1",
            member,
            members: [member],
            sessions: [],
            onOpenActivity,
          }),
      });
      app.use(createPinia());
      app.use(createAppI18n(locale));
      const html = await renderToString(app);

      expect(html).toContain(`<dt>${rowLabel}</dt>`);
      const activityItem = capturedItems.find((item) => item.label === menuLabel);
      expect(activityItem).toBeDefined();
      activityItem?.onSelect?.();
      expect(onOpenActivity).toHaveBeenCalledOnce();
      expect(onOpenActivity).toHaveBeenCalledWith(member);
    },
  );

  it("exposes Filter messages in member details menu for active agents, human members, and archived channels", async () => {
    const agent: Member = {
      id: "m-agent",
      sessionId: "s-agent",
      kind: "agent",
      groupId: null,
      name: "开发",
      initials: "开",
      presence: "available",
      activity: "空闲",
      activitySource: "codex",
      observedAt: null,
      deletedAt: null,
    };
    const human: Member = {
      id: "m-human",
      sessionId: null,
      kind: "human",
      groupId: null,
      name: "用户",
      initials: "用",
      presence: "available",
      activity: "",
      activitySource: "human",
      observedAt: null,
      deletedAt: null,
    };

    for (const { target, readonly, expectedLabels } of [
      {
        target: agent,
        readonly: false,
        expectedLabels: [
          "发消息",
          "查看活动",
          "过滤消息",
          "设为外部会话",
          "编辑",
          "关闭会话",
          "删除",
        ],
      },
      {
        target: human,
        readonly: false,
        expectedLabels: ["过滤消息"],
      },
      {
        target: agent,
        readonly: true,
        expectedLabels: ["过滤消息"],
      },
    ]) {
      capturedItems.length = 0;
      const onFilterMemberMessages = vi.fn();
      const app = createSSRApp({
        render: () =>
          h(MessageDetails, {
            readonly,
            roomId: "room-1",
            channelId: "ch-1",
            member: target,
            members: [human, agent],
            sessions: [],
            onFilterMemberMessages,
          }),
      });
      app.use(createPinia());
      app.use(createAppI18n("zh-CN"));
      await renderToString(app);

      expect(capturedItems.map((item) => item.label)).toEqual(expectedLabels);
      const filterItem = capturedItems.find((item) => item.label === "过滤消息");
      filterItem?.onSelect?.();
      expect(onFilterMemberMessages).toHaveBeenCalledOnce();
      expect(onFilterMemberMessages).toHaveBeenCalledWith(target);
    }
  });

  it("shows external hosting metadata, hides terminal entry, and exposes switch-to-managed in member details", async () => {
    capturedItems.length = 0;
    const externalAgent: Member = {
      id: "m-ext",
      sessionId: "s-ext",
      kind: "agent",
      groupId: null,
      name: "外部主责",
      initials: "外",
      presence: "offline",
      activity: "",
      activitySource: "antigravity",
      observedAt: null,
      deletedAt: null,
      hostingMode: "external",
      lastExternalSeenAt: "2026-12-30T14:20:00Z",
    };
    const onToggleHostingMode = vi.fn();
    const app = createSSRApp({
      render: () =>
        h(MessageDetails, {
          readonly: false,
          roomId: "room-1",
          channelId: "ch-1",
          member: externalAgent,
          members: [externalAgent],
          sessions: [],
          onToggleHostingMode,
        }),
    });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    expect(html).toContain('data-presence="external"');
    expect(html).toContain("外部会话");
    expect(html).toContain("<dt>托管模式</dt>");
    expect(html).toContain("<dt>最近活跃</dt>");
    expect(html).toMatch(
      /class="[^"]*is-external[^"]*detail-presence-hint|class="[^"]*detail-presence-hint[^"]*is-external/,
    );
    expect(html).not.toContain("<dt>活动</dt>");
    expect(capturedItems.map((item) => item.label)).toEqual([
      "发消息",
      "过滤消息",
      "转为托管会话",
      "编辑",
      "删除",
    ]);
    capturedItems[2]?.onSelect?.();
    expect(onToggleHostingMode).toHaveBeenCalledWith(externalAgent);
  });

  it("renders a single collapse close button across details, queue, and readonly headers", async () => {
    for (const props of [
      { detailsTab: "details" as const, readonly: false },
      { detailsTab: "queue" as const, readonly: false },
      { detailsTab: "details" as const, readonly: true },
    ]) {
      const app = createSSRApp({
        render: () =>
          h(MessageDetails, {
            roomId: "room-1",
            channelId: "ch-1",
            members: [],
            sessions: [],
            ...props,
          }),
      });
      app.use(createPinia());
      app.use(createAppI18n("zh-CN"));
      const html = await renderToString(app);

      expect(html.match(/detail-panel-close/g)).toHaveLength(1);
      expect(html).toContain('aria-label="折叠右侧面板"');
      expect(html).not.toContain("detail-clear-selection");
      expect(html).not.toContain("detail-drawer-close");
    }
  });

  it("omits duplicate channel details h3 heading in archived readonly mode while preserving action menu", async () => {
    const archivedChannel = makeArchivedChannel();
    const readonlyApp = createSSRApp({
      render: () =>
        h(MessageDetails, {
          readonly: true,
          roomId: "room-1",
          channelId: archivedChannel.id,
          channel: archivedChannel,
          members: [],
          sessions: [],
        }),
    });
    readonlyApp.use(createPinia());
    readonlyApp.use(createAppI18n("zh-CN"));
    const readonlyHtml = await renderToString(readonlyApp);

    expect(readonlyHtml).toContain('<h2 class="room-panel-title">频道详情</h2>');
    expect(readonlyHtml).not.toContain("<h3>频道详情</h3>");
    expect(readonlyHtml).toContain("is-heading-deduped");
    expect(readonlyHtml).toContain("detail-more-button");

    const activeApp = createSSRApp({
      render: () =>
        h(MessageDetails, {
          readonly: false,
          roomId: "room-1",
          channelId: archivedChannel.id,
          channel: archivedChannel,
          members: [],
          sessions: [],
        }),
    });
    activeApp.use(createPinia());
    activeApp.use(createAppI18n("zh-CN"));
    const activeHtml = await renderToString(activeApp);
    expect(activeHtml).toContain("<h3>频道详情</h3>");
    expect(activeHtml).not.toContain("is-heading-deduped");
  });

  it("uses common.close aria-label when rendered in drawer or mobile viewport", async () => {
    const drawerApp = createSSRApp({
      render: () =>
        h(MessageDetails, {
          drawer: true,
          roomId: "room-1",
          channelId: "ch-1",
          members: [],
          sessions: [],
        }),
    });
    drawerApp.use(createPinia());
    drawerApp.use(createAppI18n("zh-CN"));
    const drawerHtml = await renderToString(drawerApp);
    expect(drawerHtml).toContain('aria-label="关闭"');
    expect(drawerHtml).not.toContain('aria-label="折叠右侧面板"');

    vi.stubGlobal("window", {
      matchMedia: (query: string) => ({
        matches: query.includes("720px"),
        media: query,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      }),
    });
    const mobileApp = createSSRApp({
      render: () =>
        h(MessageDetails, {
          roomId: "room-1",
          channelId: "ch-1",
          members: [],
          sessions: [],
        }),
    });
    mobileApp.use(createPinia());
    mobileApp.use(createAppI18n("en"));
    const mobileHtml = await renderToString(mobileApp);
    expect(mobileHtml).toContain('aria-label="Close"');
    vi.unstubAllGlobals();
  });

  it("shows source channel row in message details only for cross-channel messages", async () => {
    const defaultChannel: Channel = {
      id: "ch-main",
      roomId: "room-1",
      name: "general",
      description: "",
      workingPath: "/tmp/ws",
      isDefault: true,
      status: "active",
      workspaceKind: "existing",
      branch: null,
      baseCommit: null,
      createdAt: "2027-01-01T00:00:00Z",
      archivedAt: null,
    };
    const baseMessage: RoomMessage = {
      id: "m-1",
      publicationId: "pub-1",
      seq: 1,
      senderId: "m-sender",
      senderName: "产品",
      content: "hello",
      mentionedMemberIds: [],
      recipientIds: [],
      replyToMessageId: null,
      createdAt: "2027-01-01T00:00:00Z",
      deliveries: [],
    };

    const sameApp = createSSRApp({
      render: () =>
        h(MessageDetails, {
          roomId: "room-1",
          channelId: "ch-wt",
          channels: [defaultChannel],
          message: baseMessage,
          members: [],
          sessions: [],
        }),
    });
    sameApp.use(createPinia());
    sameApp.use(createAppI18n("zh-CN"));
    const sameHtml = await renderToString(sameApp);
    expect(sameHtml).not.toContain("来源频道");

    const crossLiveApp = createSSRApp({
      render: () =>
        h(MessageDetails, {
          roomId: "room-1",
          channelId: "ch-wt",
          channels: [defaultChannel],
          message: {
            ...baseMessage,
            senderChannelId: "ch-main",
            senderChannelName: "general",
          },
          members: [],
          sessions: [],
        }),
    });
    crossLiveApp.use(createPinia());
    crossLiveApp.use(createAppI18n("zh-CN"));
    const crossLiveHtml = await renderToString(crossLiveApp);
    expect(crossLiveHtml).toContain("<dt>来源频道</dt>");
    expect(crossLiveHtml).toContain("detail-channel-item-link");
    expect(crossLiveHtml).toContain('aria-label="切换到频道：默认">默认</button>');

    const crossGoneApp = createSSRApp({
      render: () =>
        h(MessageDetails, {
          roomId: "room-1",
          channelId: "ch-wt",
          channels: [defaultChannel],
          message: {
            ...baseMessage,
            senderChannelId: "ch-gone",
            senderChannelName: "old-wt",
          },
          members: [],
          sessions: [],
        }),
    });
    crossGoneApp.use(createPinia());
    crossGoneApp.use(createAppI18n("zh-CN"));
    const crossGoneHtml = await renderToString(crossGoneApp);
    expect(crossGoneHtml).toContain("<dt>来源频道</dt>");
    expect(crossGoneHtml).toContain("<span>old-wt</span>");
    expect(crossGoneHtml).not.toContain("detail-channel-item-link");
  });
});
