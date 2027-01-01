import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createSSRApp, effectScope, h, ref, type SetupContext } from "vue";
import { renderToString } from "vue/server-renderer";

import { createAppI18n } from "@/i18n";
import { ApiClientError, describeApiError } from "@/services/api";
import type { Member, SessionCandidate } from "@/services/roomApi";

const capturedState = vi.hoisted(() => ({
  checkboxProps: [] as Array<Record<string, unknown>>,
  menuItems: [] as Array<{ label: string; onSelect?: () => void }>,
}));

vi.mock("reka-ui", async (importOriginal) => {
  const actual = await importOriginal<Record<string, unknown>>();
  const passthrough = (_props: Record<string, unknown>, { slots }: SetupContext) =>
    slots.default?.();

  const CheckboxRoot = (_props: Record<string, unknown>, { attrs, slots }: SetupContext) => {
    const checked = Boolean(attrs.modelValue ?? attrs["model-value"]);
    capturedState.checkboxProps.push({ ...attrs });
    return h(
      "button",
      {
        type: "button",
        role: "checkbox",
        "aria-checked": String(checked),
        class: attrs.class,
      },
      slots.default?.(),
    );
  };

  const DropdownMenuItem = (props: Record<string, unknown>, { attrs, slots }: SetupContext) => {
    const rendered = slots.default?.() ?? [];
    const text = rendered
      .map((vnode) => (typeof vnode.children === "string" ? vnode.children : ""))
      .join("")
      .trim();
    const onSelect = attrs.onSelect ?? props.onSelect;
    capturedState.menuItems.push({
      label: text,
      onSelect: typeof onSelect === "function" ? (onSelect as () => void) : undefined,
    });
    return h("button", { type: "button" }, rendered);
  };

  return {
    ...actual,
    CheckboxIndicator: passthrough,
    CheckboxRoot,
    CollapsibleContent: passthrough,
    CollapsibleRoot: passthrough,
    CollapsibleTrigger: passthrough,
    DialogClose: passthrough,
    DialogContent: passthrough,
    DialogDescription: passthrough,
    DialogOverlay: passthrough,
    DialogPortal: passthrough,
    DialogRoot: passthrough,
    DialogTitle: passthrough,
    DropdownMenuContent: passthrough,
    DropdownMenuItem,
    DropdownMenuPortal: passthrough,
    DropdownMenuRoot: passthrough,
    DropdownMenuTrigger: passthrough,
    RadioGroupItem: passthrough,
    RadioGroupRoot: passthrough,
    TabsContent: passthrough,
    TabsList: passthrough,
    TabsRoot: passthrough,
    TabsTrigger: passthrough,
    TooltipArrow: () => null,
    TooltipContent: passthrough,
    TooltipPortal: passthrough,
    TooltipProvider: passthrough,
    TooltipRoot: (_props: Record<string, unknown>, { slots }: SetupContext) =>
      slots.default?.({ open: false }),
    TooltipTrigger: passthrough,
    TreeItem: (props: { value?: { key?: string } }, { slots }: SetupContext) =>
      h(
        "div",
        { "data-node-key": String(props.value?.key ?? "") },
        slots.default?.({ isExpanded: true, handleToggle: () => {} }),
      ),
  };
});

import MemberEditDialog from "@/domains/room/MemberEditDialog.vue";
import MemberExistingSessionTab from "@/domains/room/MemberExistingSessionTab.vue";
import MemberIdentity from "@/domains/room/MemberIdentity.vue";
import MemberPanel from "@/domains/room/MemberPanel.vue";
import MemberTreeTooltip from "@/domains/room/MemberTreeTooltip.vue";
import { useRoomSetupMemberState } from "@/domains/room/useRoomSetupMemberState";
import { roomFixture } from "../../fixtures/room";

function makeExternalMember(overrides: Partial<Member> = {}): Member {
  return {
    id: "m-ext",
    kind: "agent",
    sessionId: "sess-ext",
    groupId: null,
    name: "外部主责",
    initials: "外",
    presence: "offline",
    activity: "",
    activitySource: "antigravity",
    observedAt: null,
    deletedAt: null,
    hostingMode: "external",
    lastExternalSeenAt: "2026-12-30T14:15:00Z",
    ...overrides,
  };
}

function makeCandidate(overrides: Partial<SessionCandidate> = {}): SessionCandidate {
  return {
    id: "sess-existing-1",
    name: "CLI Main Session",
    provider: "antigravity",
    runtime: "antigravity",
    presence: "offline",
    observedAt: null,
    archived: false,
    memberId: null,
    joinedChannels: [],
    usable: true,
    unavailableReason: null,
    ...overrides,
  };
}

describe("External member UI (T03)", () => {
  beforeEach(() => {
    capturedState.checkboxProps.length = 0;
    capturedState.menuItems.length = 0;
    setActivePinia(createPinia());
  });

  afterEach(() => {
    vi.clearAllMocks();
  });

  it("renders external badge on MemberIdentity only for external agents", async () => {
    const external = makeExternalMember();
    const managed = makeExternalMember({ id: "m-man", hostingMode: "managed" });
    const human = makeExternalMember({
      id: "m-human",
      kind: "human",
      sessionId: null,
      hostingMode: "external",
    });

    const renderIdentity = async (member: Member, locale: "zh-CN" | "en") => {
      const app = createSSRApp({
        render: () => h(MemberIdentity, { member, sessionName: "Terminal Session" }),
      });
      app.use(createPinia());
      app.use(createAppI18n(locale));
      return renderToString(app);
    };

    const zhHtml = await renderIdentity(external, "zh-CN");
    expect(zhHtml).toContain("status-badge member-external-badge");
    expect(zhHtml).toContain('data-tone="info"');
    expect(zhHtml).toContain("外部</span>");

    const enHtml = await renderIdentity(external, "en");
    expect(enHtml).toContain("status-badge member-external-badge");
    expect(enHtml).toContain('data-tone="info"');
    expect(enHtml).toContain("External</span>");

    expect(await renderIdentity(managed, "zh-CN")).not.toContain("member-external-badge");
    expect(await renderIdentity(human, "zh-CN")).not.toContain("member-external-badge");
  });

  it("hides external badge on MemberIdentity when showExternalBadge is false while preserving external tooltip", async () => {
    const external = makeExternalMember();

    const renderIdentity = async (locale: "zh-CN" | "en", showExternalBadge?: boolean) => {
      const app = createSSRApp({
        render: () =>
          h(MemberIdentity, {
            member: external,
            sessionName: "Terminal Session",
            ...(showExternalBadge === undefined ? {} : { showExternalBadge }),
          }),
      });
      app.use(createPinia());
      app.use(createAppI18n(locale));
      return renderToString(app);
    };

    const zhHiddenHtml = await renderIdentity("zh-CN", false);
    expect(zhHiddenHtml).not.toContain("member-external-badge");
    expect(zhHiddenHtml).not.toContain("外部</span>");
    expect(zhHiddenHtml).toContain("is-external");
    expect(zhHiddenHtml).toContain('tabindex="0"');
    expect(zhHiddenHtml).toContain("外部会话 · Terminal Session");
    expect(zhHiddenHtml).toContain("最近活跃");

    const enHiddenHtml = await renderIdentity("en", false);
    expect(enHiddenHtml).not.toContain("member-external-badge");
    expect(enHiddenHtml).not.toContain("External</span>");
    expect(enHiddenHtml).toContain("is-external");
    expect(enHiddenHtml).toContain('tabindex="0"');
    expect(enHiddenHtml).toContain("External session · Terminal Session");
    expect(enHiddenHtml).toContain("Last active");

    // Default behavior remains unchanged when showExternalBadge is omitted
    const defaultHtml = await renderIdentity("zh-CN");
    expect(defaultHtml).toContain("status-badge member-external-badge");
    expect(defaultHtml).toContain("外部会话 · Terminal Session");
  });

  it("renders hosting mode, recent activity, and external hint in MemberTreeTooltip", async () => {
    const externalWithSeen = makeExternalMember();
    const externalNeverSeen = makeExternalMember({ lastExternalSeenAt: null });

    const renderTooltip = async (member: Member, locale: "zh-CN" | "en") => {
      const app = createSSRApp({
        render: () =>
          h(MemberTreeTooltip, {
            roomId: "room-1",
            channelId: "ch-1",
            member,
            runtime: "antigravity",
            sessionName: "Main CLI",
          }),
      });
      app.use(createPinia());
      app.use(createAppI18n(locale));
      return renderToString(app);
    };

    const zhSeenHtml = await renderTooltip(externalWithSeen, "zh-CN");
    expect(zhSeenHtml).toMatch(/<dt[^>]*>托管模式<\/dt><dd[^>]*>外部会话<\/dd>/);
    expect(zhSeenHtml).toMatch(/<dt[^>]*>最近活跃<\/dt>/);
    expect(zhSeenHtml).not.toContain("暂未活跃");
    expect(zhSeenHtml).toContain("收件箱");

    const enNeverHtml = await renderTooltip(externalNeverSeen, "en");
    expect(enNeverHtml).toMatch(/<dt[^>]*>Hosting mode<\/dt><dd[^>]*>External session<\/dd>/);
    expect(enNeverHtml).toMatch(/<dt[^>]*>Last active<\/dt><dd[^>]*>Not seen yet<\/dd>/);
    expect(enNeverHtml).toContain("inbox");
  });

  it("renders external status and switch-to-managed menu action in MemberPanel", async () => {
    const snapshot = roomFixture();
    const external = makeExternalMember();
    snapshot.members = [...snapshot.members, external];
    const onToggleHostingMode = vi.fn();

    const app = createSSRApp({
      render: () =>
        h(MemberPanel, {
          snapshot,
          channelId: "ch-1",
          busy: false,
          interruptingMemberIds: [],
          resumingMemberIds: [],
          onToggleHostingMode,
        }),
    });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    expect(html).toContain('data-presence="external"');
    expect(html).toContain("外部会话");
    const switchItem = capturedState.menuItems.find((item) => item.label === "转为托管会话");
    expect(switchItem).toBeDefined();
    switchItem?.onSelect?.();
    expect(onToggleHostingMode).toHaveBeenCalledWith(external);
  });

  it("renders unmanaged external session checkbox in MemberExistingSessionTab and tracks state in useRoomSetupMemberState", async () => {
    const onUpdateExternal = vi.fn();
    const candidate = makeCandidate();
    const app = createSSRApp({
      render: () =>
        h(MemberExistingSessionTab, {
          saving: false,
          runtime: "antigravity",
          hasAnySessions: true,
          availableSessions: [candidate],
          filteredAvailableSessions: [candidate],
          filteredUnavailableSessions: [],
          showSessionFilter: false,
          activeSessionQuery: "",
          sessionQuery: "",
          sessionId: candidate.id,
          sessionSelectionUnavailable: false,
          unavailableOpen: false,
          externalSession: true,
          "onUpdate:externalSession": onUpdateExternal,
        }),
    });
    app.use(createPinia());
    app.use(createAppI18n("zh-CN"));
    const html = await renderToString(app);

    expect(html).toContain("setup-external-option");
    expect(html).toContain("以非托管外部会话接入（不接管终端进程）");
    expect(html).toContain('aria-checked="true"');
    expect(html).not.toContain("field-hint");
    expect(html).not.toContain("勾选后仅通过收件箱投递消息");

    // Verify state defaults to false and resets cleanly on context/runtime reset
    const scope = effectScope();
    const name = ref("");
    const errors = ref({});
    const state = scope.run(() =>
      useRoomSetupMemberState({
        mode: () => "member",
        sessions: () => [candidate],
        sessionsLoading: () => false,
        sessionsError: () => null,
        name,
        errors,
        onReloadSessions: vi.fn(),
      }),
    )!;
    expect(state.externalSession.value).toBe(false);
    state.externalSession.value = true;
    state.resetForContext();
    expect(state.externalSession.value).toBe(false);
    scope.stop();
  });

  it("renders hosting mode selector and busy guard hint in MemberEditDialog", async () => {
    const renderEdit = async (member: Member, locale: "zh-CN" | "en") => {
      const app = createSSRApp({
        render: () =>
          h(MemberEditDialog, {
            member,
            groups: [],
            saving: false,
            error: null,
          }),
      });
      app.use(createPinia());
      app.use(createAppI18n(locale));
      return renderToString(app);
    };

    const externalHtml = await renderEdit(makeExternalMember(), "zh-CN");
    expect(externalHtml).toContain("托管模式");
    expect(externalHtml).toContain("Conflua 托管");
    expect(externalHtml).toContain("外部会话");
    expect(externalHtml).toContain("消息写入收件箱待拉取");

    const busyManagedHtml = await renderEdit(
      makeExternalMember({ hostingMode: "managed", presence: "busy" }),
      "en",
    );
    expect(busyManagedHtml).toContain("Hosting mode");
    expect(busyManagedHtml).toContain(
      "Interrupt this busy member before switching to external session mode.",
    );
  });

  it("maps 409 external_session_active and external_member_operation_unsupported API error codes in zh-CN and en", () => {
    const codes = ["external_session_active", "external_member_operation_unsupported"] as const;

    for (const code of codes) {
      const err = new ApiClientError("conflict", "http_error", {
        code,
        status: 409,
        requestId: "req-ext",
      });
      const descriptor = describeApiError(err, "errors.save");
      expect(descriptor).toEqual({ key: `errors.${code}`, requestId: "req-ext" });

      for (const locale of ["zh-CN", "en"] as const) {
        const i18n = createAppI18n(locale);
        const translated = i18n.global.t(descriptor.key);
        expect(translated).not.toBe(descriptor.key);
        expect(translated.length).toBeGreaterThan(10);
      }
    }
  });
});
