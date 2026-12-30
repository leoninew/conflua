import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, h, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import type { Member, RoomMessage } from "@/services/roomApi";

type CapturedMenuItem = {
  label: string;
  disabled: boolean;
  onSelect?: () => void;
};

const capturedItems: CapturedMenuItem[] = [];
const capturedCloseAutoFocusHandlers: Array<(event: Event) => void> = [];

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  const DropdownMenuContent = (_props: Record<string, unknown>, { attrs, slots }: SetupContext) => {
    const handler = attrs.onCloseAutoFocus;
    if (typeof handler === "function") {
      capturedCloseAutoFocusHandlers.push(handler as (event: Event) => void);
    }
    return slots.default?.();
  };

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
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal: passthrough,
    DropdownMenuRoot: passthrough,
    DropdownMenuTrigger: passthrough,
  };
});

import MemberActionMenuButton from "@/domains/room/MemberActionMenuButton.vue";
import MessageTimeline from "@/domains/room/MessageTimeline.vue";

function makeMember(overrides: Partial<Member> = {}): Member {
  return {
    id: "m-agent",
    name: "Codex Worker",
    initials: "CW",
    kind: "agent",
    sessionId: "sess-1",
    groupId: null,
    presence: "available",
    activity: "",
    activitySource: "codex",
    observedAt: null,
    deletedAt: null,
    ...overrides,
  };
}

function makeMessage(overrides: Partial<RoomMessage> = {}): RoomMessage {
  return {
    id: "msg-1",
    publicationId: "pub-1",
    seq: 1,
    senderId: "m-agent",
    senderName: "Codex Worker",
    content: "Hello",
    capabilities: [],
    mentionedMemberIds: ["m-peer"],
    mentionedGroupIds: [],
    groupMentions: [],
    recipientIds: ["m-peer"],
    replyToMessageId: null,
    createdAt: "2026-12-16T00:00:00Z",
    deliveries: [],
    ...overrides,
  };
}

describe("MemberActionMenuButton", () => {
  beforeEach(() => {
    capturedItems.length = 0;
    capturedCloseAutoFocusHandlers.length = 0;
    setActivePinia(createPinia());
  });

  afterEach(() => {
    vi.clearAllMocks();
  });

  it("renders sidebar-equivalent actions for an active agent and emits each action", async () => {
    const member = makeMember();
    const onMessageMember = vi.fn();
    const onFilterMemberMessages = vi.fn();
    const onViewMemberDetails = vi.fn();
    const onOpenTerminal = vi.fn();
    const onToggleHostingMode = vi.fn();
    const onEditMember = vi.fn();
    const onCloseMemberSession = vi.fn();
    const onDeleteMember = vi.fn();

    const app = createSSRApp({
      render: () =>
        h(MemberActionMenuButton, {
          member,
          actionMember: member,
          appearance: "author",
          onMessageMember,
          onFilterMemberMessages,
          onViewMemberDetails,
          onOpenTerminal,
          onToggleHostingMode,
          onEditMember,
          onCloseMemberSession,
          onDeleteMember,
        }),
    });
    app.use(createPinia());
    app.use(createAppI18n("en"));
    const html = await renderToString(app);

    expect(html).not.toContain(" disabled");
    expect(capturedItems.map((item) => item.label)).toEqual([
      "View details",
      "Send message",
      "View activity",
      "Filter messages",
      "Set as external session",
      "Edit",
      "Close session",
      "Delete",
    ]);

    capturedItems[1]?.onSelect?.();
    const closeEvent = { preventDefault: vi.fn() } as unknown as Event;
    capturedCloseAutoFocusHandlers[0]?.(closeEvent);
    expect(onMessageMember).toHaveBeenCalledWith(member);
    expect(closeEvent.preventDefault).toHaveBeenCalledTimes(1);

    capturedItems[0]?.onSelect?.();
    capturedItems[2]?.onSelect?.();
    capturedItems[3]?.onSelect?.();
    capturedItems[4]?.onSelect?.();
    capturedItems[5]?.onSelect?.();
    capturedItems[6]?.onSelect?.();
    capturedItems[7]?.onSelect?.();
    expect(onViewMemberDetails).toHaveBeenCalledWith(member);
    expect(onOpenTerminal).toHaveBeenCalledWith(member);
    expect(onFilterMemberMessages).toHaveBeenCalledWith(member);
    expect(onToggleHostingMode).toHaveBeenCalledWith(member);
    expect(onEditMember).toHaveBeenCalledWith(member);
    expect(onCloseMemberSession).toHaveBeenCalledWith(member);
    expect(onDeleteMember).toHaveBeenCalledWith(member);
  });

  it("hides managed lifecycle items for external members and emits toggleHostingMode to switch back to managed", async () => {
    const externalMember = makeMember({
      id: "m-ext",
      presence: "offline",
      hostingMode: "external",
      lastExternalSeenAt: "2026-12-30T14:00:00Z",
    });
    const onToggleHostingMode = vi.fn();

    const app = createSSRApp({
      render: () =>
        h(MemberActionMenuButton, {
          member: externalMember,
          actionMember: externalMember,
          onToggleHostingMode,
        }),
    });
    app.use(createPinia());
    app.use(createAppI18n("en"));
    const html = await renderToString(app);

    expect(html).toContain("member-external-badge");
    expect(capturedItems.map((item) => item.label)).toEqual([
      "View details",
      "Send message",
      "Filter messages",
      "Switch to managed session",
      "Edit",
      "Delete",
    ]);
    capturedItems[3]?.onSelect?.();
    expect(onToggleHostingMode).toHaveBeenCalledWith(externalMember);
  });

  it("exposes interrupt for busy agents and resume for offline agents", async () => {
    const busyAgent = makeMember({ id: "m-busy", presence: "busy" });
    const offlineAgent = makeMember({ id: "m-offline", presence: "offline" });
    const onInterruptMember = vi.fn();
    const onResumeMember = vi.fn();

    const busyApp = createSSRApp({
      render: () =>
        h(MemberActionMenuButton, {
          member: busyAgent,
          actionMember: busyAgent,
          onInterruptMember,
        }),
    });
    busyApp.use(createPinia());
    busyApp.use(createAppI18n("en"));
    await renderToString(busyApp);
    expect(capturedItems.map((item) => item.label)).toEqual([
      "View details",
      "Send message",
      "View activity",
      "Filter messages",
      "Interrupt",
    ]);
    capturedItems[4]?.onSelect?.();
    expect(onInterruptMember).toHaveBeenCalledWith(busyAgent);

    capturedItems.length = 0;
    const offlineApp = createSSRApp({
      render: () =>
        h(MemberActionMenuButton, {
          member: offlineAgent,
          actionMember: offlineAgent,
          onResumeMember,
        }),
    });
    offlineApp.use(createPinia());
    offlineApp.use(createAppI18n("en"));
    await renderToString(offlineApp);
    expect(capturedItems.map((item) => item.label)).toEqual([
      "View details",
      "Send message",
      "Filter messages",
      "Resume",
      "Set as external session",
      "Edit",
      "Delete",
    ]);
    capturedItems[3]?.onSelect?.();
    expect(onResumeMember).toHaveBeenCalledWith(offlineAgent);
  });

  it("disables button and omits menu for human, deleted, or readonly contexts", async () => {
    const human = makeMember({ id: "m-user", name: "User", kind: "human", sessionId: null });
    const deleted = makeMember({ id: "m-deleted", deletedAt: "2026-12-15T00:00:00Z" });
    const active = makeMember();

    for (const props of [
      { member: human, actionMember: human, readonly: false },
      { member: deleted, actionMember: deleted, readonly: false },
      { member: active, actionMember: active, readonly: true },
    ]) {
      capturedItems.length = 0;
      const app = createSSRApp({
        render: () => h(MemberActionMenuButton, props),
      });
      app.use(createPinia());
      app.use(createAppI18n("en"));
      const html = await renderToString(app);
      expect(html).toContain("disabled");
      expect(capturedItems).toHaveLength(0);
    }
  });

  it("wires sender, recipient, and message more menus in MessageTimeline", async () => {
    const sender = makeMember({ id: "m-agent", name: "Sender Agent" });
    const recipient = makeMember({ id: "m-peer", name: "Peer Agent", presence: "busy" });
    const message = makeMessage();
    const onMessageMember = vi.fn();
    const onFilterMemberMessages = vi.fn();
    const onViewMemberDetails = vi.fn();
    const onOpenTerminal = vi.fn();
    const onInterruptMember = vi.fn();
    const onViewMessageDetails = vi.fn();
    const onCopyLink = vi.fn();
    const onExportMessage = vi.fn();
    const onDeleteMessage = vi.fn();

    const app = createSSRApp({
      render: () =>
        h(MessageTimeline, {
          messages: [message],
          members: [sender, recipient],
          sessions: [],
          loading: false,
          unavailable: false,
          hasMore: false,
          hasNewer: false,
          loadingOlder: false,
          onMessageMember,
          onFilterMemberMessages,
          onViewMemberDetails,
          onOpenTerminal,
          onInterruptMember,
          onCopyLink,
          onViewMessageDetails,
          onExportMessage,
          onDeleteMessage,
        }),
    });
    app.use(createPinia());
    app.use(createAppI18n("en"));
    await renderToString(app);

    // 8 items for available sender + 5 items for busy recipient + 4 items for message more menu
    expect(capturedItems.map((item) => item.label)).toEqual([
      "View details",
      "Send message",
      "View activity",
      "Filter messages",
      "Set as external session",
      "Edit",
      "Close session",
      "Delete",
      "View details",
      "Send message",
      "View activity",
      "Filter messages",
      "Interrupt",
      "View details",
      "Copy link",
      "Export Markdown",
      "Delete",
    ]);

    capturedItems[0]?.onSelect?.();
    capturedItems[1]?.onSelect?.();
    capturedItems[3]?.onSelect?.();
    capturedItems[10]?.onSelect?.();
    capturedItems[12]?.onSelect?.();
    capturedItems[13]?.onSelect?.();
    capturedItems[14]?.onSelect?.();
    capturedItems[15]?.onSelect?.();
    capturedItems[16]?.onSelect?.();
    expect(onViewMemberDetails).toHaveBeenCalledWith(sender);
    expect(onMessageMember).toHaveBeenCalledWith(sender);
    expect(onFilterMemberMessages).toHaveBeenCalledWith(sender);
    expect(onOpenTerminal).toHaveBeenCalledWith(recipient);
    expect(onInterruptMember).toHaveBeenCalledWith(recipient);
    expect(onViewMessageDetails).toHaveBeenCalledWith(message);
    expect(onCopyLink).toHaveBeenCalledWith(message);
    expect(onExportMessage).toHaveBeenCalledWith(message);
    expect(onDeleteMessage).toHaveBeenCalledWith(message);

    // Archived readonly channels keep View details + Copy link + Export Markdown in the message menu and omit Delete
    capturedItems.length = 0;
    const readonlyApp = createSSRApp({
      render: () =>
        h(MessageTimeline, {
          readonly: true,
          messages: [message],
          members: [sender, recipient],
          sessions: [],
          loading: false,
          unavailable: false,
          hasMore: false,
          hasNewer: false,
          loadingOlder: false,
          onCopyLink,
          onViewMessageDetails,
          onExportMessage,
        }),
    });
    readonlyApp.use(createPinia());
    readonlyApp.use(createAppI18n("en"));
    await renderToString(readonlyApp);

    expect(capturedItems.map((item) => item.label)).toEqual([
      "View details",
      "Copy link",
      "Export Markdown",
    ]);
    capturedItems[0]?.onSelect?.();
    capturedItems[1]?.onSelect?.();
    expect(onViewMessageDetails).toHaveBeenCalledTimes(2);
    expect(onCopyLink).toHaveBeenCalledTimes(2);
  });
});
