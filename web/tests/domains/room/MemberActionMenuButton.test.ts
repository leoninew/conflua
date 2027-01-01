import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  createRenderer,
  createSSRApp,
  h,
  nextTick,
  ssrContextKey,
  type Component,
  type SetupContext,
  type VNode,
} from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import type { Member, RoomMessage } from "@/services/roomApi";

let dropdownRootRenderCount = 0;

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  const DropdownMenuRoot = (_props: Record<string, unknown>, { slots }: SetupContext) => {
    dropdownRootRenderCount += 1;
    return slots.default?.();
  };

  return {
    ...actual,
    DropdownMenuContent: passthrough,
    DropdownMenuItem: passthrough,
    DropdownMenuPortal: passthrough,
    DropdownMenuRoot,
    DropdownMenuTrigger: passthrough,
    TooltipArrow: () => null,
    TooltipContent: passthrough,
    TooltipPortal: passthrough,
    TooltipProvider: passthrough,
    TooltipRoot: (_props: Record<string, unknown>, { slots }: SetupContext) =>
      slots.default?.({ open: false }),
    TooltipTrigger: passthrough,
  };
});

import MemberActionMenuButton from "@/domains/room/MemberActionMenuButton.vue";
import MessageRow from "@/domains/room/MessageRow.vue";
import MessageTimeline from "@/domains/room/MessageTimeline.vue";

type RowActionEntry = {
  key: string;
  label: string;
  disabled: boolean;
  onClick: () => void;
};

function mountSetupState(
  component: unknown,
  props: Record<string, unknown>,
  locale: "en" | "zh-CN" = "en",
) {
  const renderer = createRenderer<Record<string, unknown>, Record<string, unknown>>({
    patchProp: () => undefined,
    insert: () => undefined,
    remove: () => undefined,
    createElement: () => ({}),
    createText: () => ({}),
    createComment: () => ({}),
    setText: () => undefined,
    setElementText: () => undefined,
    parentNode: () => null,
    nextSibling: () => null,
  });

  let setupState: Record<string, unknown> | undefined;
  const Wrapper = {
    ...(component as Record<string, unknown>),
    ssrRender: undefined,
    render() {
      return h("div");
    },
  } as unknown as Component;

  const app = renderer.createApp({
    render: () =>
      h(Wrapper, {
        ...props,
        onVnodeMounted: (vnode: VNode) => {
          setupState = (vnode.component as unknown as { setupState?: Record<string, unknown> })
            ?.setupState;
        },
      }),
  });
  app.provide(ssrContextKey, { modules: new Set() });
  const pinia = createPinia();
  setActivePinia(pinia);
  app.use(pinia);
  app.use(createAppI18n(locale));
  app.mount({});
  return { setupState: setupState!, unmount: () => app.unmount() };
}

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
    dropdownRootRenderCount = 0;
    setActivePinia(createPinia());
  });

  afterEach(() => {
    vi.clearAllMocks();
  });

  it("lazily mounts DropdownMenuRoot on first interaction, renders lightweight trigger initially, and emits each action when opened", async () => {
    const member = makeMember();
    const onMessageMember = vi.fn();
    const onFilterMemberMessages = vi.fn();
    const onViewMemberDetails = vi.fn();
    const onOpenActivity = vi.fn();
    const onToggleHostingMode = vi.fn();
    const onEditMember = vi.fn();
    const onCloseMemberSession = vi.fn();
    const onDeleteMember = vi.fn();

    // Initial render produces lightweight trigger button with ZERO DropdownMenuRoot instances
    const ssrApp = createSSRApp({
      render: () =>
        h(MemberActionMenuButton, {
          member,
          actionMember: member,
          appearance: "author",
        }),
    });
    ssrApp.use(createPinia());
    ssrApp.use(createAppI18n("en"));
    const html = await renderToString(ssrApp);
    expect(dropdownRootRenderCount).toBe(0);
    expect(html).not.toContain(" disabled");
    expect(html).toContain('aria-haspopup="menu"');
    expect(html).toContain('aria-expanded="false"');

    // Interactive mount: before opening, menuMounted=false and rowActions are skipped (empty)
    const mounted = mountSetupState(MemberActionMenuButton, {
      member,
      actionMember: member,
      appearance: "author",
      onMessageMember,
      onFilterMemberMessages,
      onViewMemberDetails,
      onOpenActivity,
      onToggleHostingMode,
      onEditMember,
      onCloseMemberSession,
      onDeleteMember,
    });
    expect(mounted.setupState.menuMounted).toBe(false);
    expect(mounted.setupState.menuOpen).toBe(false);
    expect(mounted.setupState.rowActions).toEqual([]);

    // Opening lazily mounts the menu and builds all sidebar-equivalent actions
    (mounted.setupState.openLazyMenu as () => void)();
    await nextTick();
    expect(mounted.setupState.menuMounted).toBe(true);
    expect(mounted.setupState.menuOpen).toBe(true);

    const primary = mounted.setupState.primaryRowActions as RowActionEntry[];
    const secondary = mounted.setupState.secondaryRowActions as RowActionEntry[];
    expect(primary.map((a) => a.label)).toEqual(["View activity"]);
    expect(secondary.map((a) => a.label)).toEqual([
      "Set as external session",
      "Edit",
      "Close session",
      "Delete",
    ]);

    (mounted.setupState.handleMessageMember as (m: Member) => void)(member);
    const closeEvent = { preventDefault: vi.fn() } as unknown as Event;
    (mounted.setupState.handleMenuCloseAutoFocus as (e: Event) => void)(closeEvent);
    expect(onMessageMember).toHaveBeenCalledWith(member);
    expect(closeEvent.preventDefault).toHaveBeenCalledTimes(1);

    (mounted.setupState.handleViewMemberDetails as (m: Member) => void)(member);
    (mounted.setupState.handleFilterMemberMessages as (m: Member) => void)(member);
    primary[0]!.onClick();
    for (const action of secondary) {
      action.onClick();
    }
    expect(onViewMemberDetails).toHaveBeenCalledWith(member);
    expect(onOpenActivity).toHaveBeenCalledWith(member);
    expect(onFilterMemberMessages).toHaveBeenCalledWith(member);
    expect(onToggleHostingMode).toHaveBeenCalledWith(member);
    expect(onEditMember).toHaveBeenCalledWith(member);
    expect(onCloseMemberSession).toHaveBeenCalledWith(member);
    expect(onDeleteMember).toHaveBeenCalledWith(member);

    mounted.unmount();
  });

  it("hides managed lifecycle items for external members and emits toggleHostingMode to switch back to managed", async () => {
    const externalMember = makeMember({
      id: "m-ext",
      presence: "offline",
      hostingMode: "external",
      lastExternalSeenAt: "2026-12-30T14:00:00Z",
    });
    const onToggleHostingMode = vi.fn();

    const ssrApp = createSSRApp({
      render: () =>
        h(MemberActionMenuButton, {
          member: externalMember,
          actionMember: externalMember,
          onToggleHostingMode,
        }),
    });
    ssrApp.use(createPinia());
    ssrApp.use(createAppI18n("en"));
    const html = await renderToString(ssrApp);
    expect(html).toContain("member-external-badge");
    expect(dropdownRootRenderCount).toBe(0);

    const mounted = mountSetupState(MemberActionMenuButton, {
      member: externalMember,
      actionMember: externalMember,
      onToggleHostingMode,
    });
    (mounted.setupState.openLazyMenu as () => void)();
    await nextTick();

    const primary = mounted.setupState.primaryRowActions as RowActionEntry[];
    const secondary = mounted.setupState.secondaryRowActions as RowActionEntry[];
    expect(primary).toEqual([]);
    expect(secondary.map((a) => a.label)).toEqual(["Switch to managed session", "Edit", "Delete"]);
    secondary[0]!.onClick();
    expect(onToggleHostingMode).toHaveBeenCalledWith(externalMember);
    mounted.unmount();
  });

  it("exposes interrupt for busy agents and resume for offline agents when opened", async () => {
    const busyAgent = makeMember({ id: "m-busy", presence: "busy" });
    const offlineAgent = makeMember({ id: "m-offline", presence: "offline" });
    const onInterruptMember = vi.fn();
    const onResumeMember = vi.fn();

    const busyMounted = mountSetupState(MemberActionMenuButton, {
      member: busyAgent,
      actionMember: busyAgent,
      onInterruptMember,
    });
    (busyMounted.setupState.openLazyMenu as () => void)();
    await nextTick();
    expect(
      (busyMounted.setupState.primaryRowActions as RowActionEntry[]).map((a) => a.label),
    ).toEqual(["View activity"]);
    const busySecondary = busyMounted.setupState.secondaryRowActions as RowActionEntry[];
    expect(busySecondary.map((a) => a.label)).toEqual(["Interrupt"]);
    busySecondary[0]!.onClick();
    expect(onInterruptMember).toHaveBeenCalledWith(busyAgent);
    busyMounted.unmount();

    const offlineMounted = mountSetupState(MemberActionMenuButton, {
      member: offlineAgent,
      actionMember: offlineAgent,
      onResumeMember,
    });
    (offlineMounted.setupState.openLazyMenu as () => void)();
    await nextTick();
    expect(offlineMounted.setupState.primaryRowActions).toEqual([]);
    const offlineSecondary = offlineMounted.setupState.secondaryRowActions as RowActionEntry[];
    expect(offlineSecondary.map((a) => a.label)).toEqual([
      "Resume",
      "Set as external session",
      "Edit",
      "Delete",
    ]);
    offlineSecondary[0]!.onClick();
    expect(onResumeMember).toHaveBeenCalledWith(offlineAgent);
    offlineMounted.unmount();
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
      dropdownRootRenderCount = 0;
      const app = createSSRApp({
        render: () => h(MemberActionMenuButton, props),
      });
      app.use(createPinia());
      app.use(createAppI18n("en"));
      const html = await renderToString(app);
      expect(html).toContain("disabled");
      expect(dropdownRootRenderCount).toBe(0);

      const mounted = mountSetupState(MemberActionMenuButton, props);
      (mounted.setupState.openLazyMenu as () => void)();
      expect(mounted.setupState.menuMounted).toBe(false);
      mounted.unmount();
    }
  });

  it("keeps idle MessageTimeline free of DropdownMenuRoot instances and lazily mounts MessageRow more menu on interaction", async () => {
    const sender = makeMember({ id: "m-agent", name: "Sender Agent" });
    const recipient = makeMember({ id: "m-peer", name: "Peer Agent", presence: "busy" });
    const message = makeMessage();

    const ssrApp = createSSRApp({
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
        }),
    });
    ssrApp.use(createPinia());
    ssrApp.use(createAppI18n("en"));
    const html = await renderToString(ssrApp);

    // Zero DropdownMenuRoot instances mounted across author, recipient, and message more button
    expect(dropdownRootRenderCount).toBe(0);
    expect(html).toContain("message-more");
    expect(html).toContain('aria-haspopup="menu"');

    // Interactive MessageRow more menu mounts lazily on openLazyMoreMenu and prevents auto-focus on view details
    const onMenuOpenChange = vi.fn();
    const onViewMessageDetails = vi.fn();
    const rowMounted = mountSetupState(MessageRow, {
      message,
      isOptimistic: false,
      showDateDivider: false,
      dateLabel: "",
      showMinuteDivider: false,
      minuteLabel: "",
      isSelected: false,
      isSpeaking: false,
      isMenuOpen: false,
      isCollapsed: false,
      showCollapseToggle: false,
      isJumpTarget: false,
      isUser: false,
      authorName: sender.name,
      authorMember: sender,
      authorActionMember: sender,
      recipients: [],
      renderedContent: "<p>Hello</p>",
      remainingCapabilities: [],
      skillDescriptions: new Map(),
      referenceLabel: "",
      readonly: false,
      busy: false,
      speechSupported: false,
      interruptingMemberIds: [],
      resumingMemberIds: [],
      closingSessionMemberIds: [],
      onMenuOpenChange,
      onViewMessageDetails,
    });
    expect(rowMounted.setupState.moreMenuMounted).toBe(false);
    (rowMounted.setupState.openLazyMoreMenu as () => void)();
    expect(rowMounted.setupState.moreMenuMounted).toBe(true);
    expect(onMenuOpenChange).toHaveBeenCalledWith(message.id, true);

    (rowMounted.setupState.handleViewMessageDetails as () => void)();
    expect(onViewMessageDetails).toHaveBeenCalledWith(message);
    const closeEvent = { preventDefault: vi.fn() } as unknown as Event;
    (rowMounted.setupState.handleMenuCloseAutoFocus as (e: Event) => void)(closeEvent);
    expect(closeEvent.preventDefault).toHaveBeenCalledTimes(1);
    rowMounted.unmount();
  });

  it("forwards showExternalBadge=false across lazy, mounted, and disabled branches while preserving external tooltip", async () => {
    const externalMember = makeMember({
      id: "m-ext",
      name: "External Worker",
      presence: "offline",
      hostingMode: "external",
      lastExternalSeenAt: "2026-12-30T14:00:00Z",
    });

    const renderButton = async (extraProps: Record<string, unknown> = {}) => {
      const app = createSSRApp({
        render: () =>
          h(MemberActionMenuButton, {
            member: externalMember,
            actionMember: externalMember,
            sessionName: "Ext CLI",
            ...extraProps,
          }),
      });
      app.use(createPinia());
      app.use(createAppI18n("en"));
      return renderToString(app);
    };

    // Default keeps the external badge
    const defaultHtml = await renderButton();
    expect(defaultHtml).toContain("member-external-badge");
    expect(defaultHtml).toContain("External session · Ext CLI");

    // Lazy interactive branch hides the badge but preserves tooltip
    const lazyHiddenHtml = await renderButton({ showExternalBadge: false });
    expect(lazyHiddenHtml).not.toContain("member-external-badge");
    expect(lazyHiddenHtml).toContain("is-external");
    expect(lazyHiddenHtml).toContain("External session · Ext CLI");

    // Disabled (v-else) branch hides the badge but preserves tooltip
    const disabledHiddenHtml = await renderButton({ readonly: true, showExternalBadge: false });
    expect(disabledHiddenHtml).not.toContain("member-external-badge");
    expect(disabledHiddenHtml).toContain("disabled");
    expect(disabledHiddenHtml).toContain("is-external");
    expect(disabledHiddenHtml).toContain("External session · Ext CLI");

    // Mounted DropdownMenuRoot (v-if) branch hides the badge both while open and after closing
    type SfcWithSetup = typeof MemberActionMenuButton & {
      setup?: (
        componentProps: Record<string, unknown>,
        ctx: SetupContext,
      ) => { openLazyMenu?: () => void; handleOpenChange?: (open: boolean) => void } | undefined;
    };
    const renderMountedBranch = async (open: boolean) => {
      dropdownRootRenderCount = 0;
      const MountedBranchButton = {
        ...MemberActionMenuButton,
        setup(componentProps: Record<string, unknown>, ctx: SetupContext) {
          const state = (MemberActionMenuButton as SfcWithSetup).setup?.(componentProps, ctx);
          state?.openLazyMenu?.();
          if (!open) {
            state?.handleOpenChange?.(false);
          }
          return state;
        },
      } as unknown as Component;
      const app = createSSRApp({
        render: () =>
          h(MountedBranchButton, {
            member: externalMember,
            actionMember: externalMember,
            sessionName: "Ext CLI",
            showExternalBadge: false,
          }),
      });
      app.use(createPinia());
      app.use(createAppI18n("en"));
      return renderToString(app);
    };

    const mountedOpenHtml = await renderMountedBranch(true);
    expect(dropdownRootRenderCount).toBe(1);
    expect(mountedOpenHtml).not.toContain("member-external-badge");
    expect(mountedOpenHtml).toContain("is-external");
    expect(mountedOpenHtml).toContain("External Worker");

    const mountedClosedHtml = await renderMountedBranch(false);
    expect(dropdownRootRenderCount).toBe(1);
    expect(mountedClosedHtml).not.toContain("member-external-badge");
    expect(mountedClosedHtml).toContain("is-external");
    expect(mountedClosedHtml).toContain("External session · Ext CLI");
  });

  it("hides external badge for both author and recipients in MessageRow chat bubbles while preserving tooltips", async () => {
    const extAuthor = makeMember({
      id: "m-ext-author",
      name: "External Author",
      presence: "offline",
      hostingMode: "external",
      lastExternalSeenAt: "2026-12-30T14:00:00Z",
    });
    const extRecipient = makeMember({
      id: "m-ext-recipient",
      name: "External Recipient",
      presence: "offline",
      hostingMode: "external",
      lastExternalSeenAt: "2026-12-30T14:05:00Z",
    });
    const message = makeMessage({
      senderId: extAuthor.id,
      senderName: extAuthor.name,
      mentionedMemberIds: [extRecipient.id],
      recipientIds: [extRecipient.id],
    });

    const app = createSSRApp({
      render: () =>
        h(MessageRow, {
          message,
          isOptimistic: false,
          showDateDivider: false,
          dateLabel: "",
          showMinuteDivider: false,
          minuteLabel: "",
          isSelected: false,
          isSpeaking: false,
          isMenuOpen: false,
          isCollapsed: false,
          showCollapseToggle: false,
          isJumpTarget: false,
          isUser: false,
          authorName: extAuthor.name,
          authorMember: extAuthor,
          authorActionMember: extAuthor,
          authorSessionName: "Author CLI",
          recipients: [
            {
              id: extRecipient.id,
              member: extRecipient,
              actionMember: extRecipient,
              sessionName: "Recipient CLI",
            },
          ],
          renderedContent: "<p>Hello</p>",
          remainingCapabilities: [],
          skillDescriptions: new Map(),
          referenceLabel: "",
          readonly: false,
          busy: false,
          speechSupported: false,
          interruptingMemberIds: [],
          resumingMemberIds: [],
          closingSessionMemberIds: [],
        }),
    });
    app.use(createPinia());
    app.use(createAppI18n("en"));
    const html = await renderToString(app);

    expect(html).toContain("External Author");
    expect(html).toContain("External Recipient");
    expect(html).not.toContain("member-external-badge");
    expect(html).toContain("External session · Author CLI");
    expect(html).toContain("External session · Recipient CLI");
  });
});
