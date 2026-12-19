import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, h, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import type { Channel } from "@/services/channelApi";
import type { Member, RoomMessage } from "@/services/roomApi";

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

describe("MessageDetails archived channel menu", () => {
  beforeEach(() => {
    capturedItems.length = 0;
    setActivePinia(createPinia());
  });

  afterEach(() => {
    vi.clearAllMocks();
  });

  it("renders Edit before Restore and Delete in archived channel details, respects busy, and emits editChannel", async () => {
    const i18n = createAppI18n("en");
    const archivedChannel = makeArchivedChannel();
    const onEditChannel = vi.fn();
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
      i18n.global.t("channel.restoreAction"),
      i18n.global.t("common.delete"),
    ]);
    expect(capturedItems.every((item) => item.disabled === false)).toBe(true);

    capturedItems[0]!.onSelect?.();
    expect(onEditChannel).toHaveBeenCalledOnce();
    expect(onEditChannel).toHaveBeenCalledWith(archivedChannel);
    expect(onUnarchiveChannel).not.toHaveBeenCalled();
    expect(onDeleteChannel).not.toHaveBeenCalled();

    await mountWithBusy(true);
    expect(capturedItems[0]!.disabled).toBe(true);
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
