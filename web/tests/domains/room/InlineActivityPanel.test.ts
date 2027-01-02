import { createPinia, setActivePinia } from "pinia";
import { describe, expect, it, vi } from "vitest";
import { createRenderer, createSSRApp, h, nextTick, ssrContextKey, type Component } from "vue";
import { renderToString } from "vue/server-renderer";

import { shouldDismissActivityDrawerOnPointerDown } from "@/domains/room/MemberActivityDrawer.vue";
import MessageRow from "@/domains/room/MessageRow.vue";
import InlineActivityPanel from "@/domains/room/terminal/InlineActivityPanel.vue";
import {
  defaultInlineActivityItemExpanded,
  directStepsToActivityItems,
  formatStepDuration,
} from "@/domains/room/terminal/directStepsToActivityItems";
import { createAppI18n } from "@/i18n";
import type { DirectStepSummary, Member, RoomMessage } from "@/services/roomApi";

const steps: DirectStepSummary[] = [
  {
    itemId: "step-reason",
    kind: "reasoning",
    title: "思考",
    status: "completed",
    detail: "Checking **header chip** and drawer reuse.",
  },
  {
    itemId: "step-cmd",
    kind: "command",
    title: "pnpm test",
    status: "completed",
    durationMs: 1200,
    exitCode: 0,
    detail: "all passed",
  },
  {
    itemId: "step-mcp",
    kind: "mcp",
    title: "task_update",
    status: "running",
    confluaSummary: {
      tool: "task_update",
      category: "task",
      actionKey: "task_update",
      fields: {
        taskSeq: 13,
        status: "in_progress",
      },
    },
  },
  {
    itemId: "step-plan",
    kind: "plan",
    title: "Plan",
    status: "completed",
    planEntries: [{ text: "Reuse drawer activity rows", status: "completed" }],
  },
];

const managedMember: Member = {
  id: "m-agent",
  kind: "agent",
  sessionId: "s-1",
  name: "Claude",
  initials: "C",
  presence: "available",
  activity: "",
  activitySource: "session",
  hostingMode: "managed",
  observedAt: null,
  deletedAt: null,
};

const externalMember: Member = {
  ...managedMember,
  id: "m-external",
  sessionId: null,
  hostingMode: "external",
};

const baseMessage: RoomMessage = {
  id: "msg-steps-1",
  publicationId: "pub-1",
  seq: 5,
  senderId: "m-agent",
  senderName: "Claude",
  content: "Done.",
  mentionedMemberIds: [],
  recipientIds: [],
  replyToMessageId: null,
  createdAt: "2027-01-02T00:00:00.000Z",
  deliveries: [],
  messageKind: "chat",
  directMeta: {
    runtime: "claude",
    model: "claude-sonnet-4-6",
    turnId: "turn-5",
    durationMs: 2400,
    steps,
  },
};

function createRowProps(
  directMode: boolean,
  overrides?: Partial<{
    message: RoomMessage;
    authorActionMember: Member | undefined;
    isActivityOpen: boolean;
    showCollapseToggle: boolean;
    isCollapsed: boolean;
    sourceChannel: { id: string; label: string; navigable: boolean };
    recipients: Array<{ id: string; member: { id: string; name: string } }>;
  }>,
) {
  return {
    message: overrides?.message ?? baseMessage,
    isOptimistic: false,
    showDateDivider: false,
    dateLabel: "",
    showMinuteDivider: false,
    minuteLabel: "12:00",
    isSelected: false,
    isActivityOpen: overrides?.isActivityOpen ?? false,
    isSpeaking: false,
    isMenuOpen: false,
    isCollapsed: overrides?.isCollapsed ?? false,
    showCollapseToggle: overrides?.showCollapseToggle ?? false,
    isJumpTarget: false,
    isUser: false,
    authorName: "Claude",
    authorMember: managedMember,
    authorActionMember:
      overrides && "authorActionMember" in overrides ? overrides.authorActionMember : managedMember,
    sourceChannel: overrides?.sourceChannel,
    recipients: overrides?.recipients ?? [],
    renderedContent: "<p>Done.</p>",
    remainingCapabilities: [],
    skillDescriptions: new Map<string, string>(),
    referenceLabel: "#5",
    readonly: false,
    directMode,
    busy: false,
    speechSupported: false,
    interruptingMemberIds: [],
    resumingMemberIds: [],
    closingSessionMemberIds: [],
  };
}

describe("InlineActivityPanel and header activity chip", () => {
  it("maps DirectStepSummary entries to drawer ActivityItem models and computes default expansion", () => {
    expect(formatStepDuration(420)).toBe("420ms");
    expect(formatStepDuration(2400)).toBe("2.4s");
    expect(formatStepDuration(null)).toBe("");

    const items = directStepsToActivityItems(steps, "turn-5");
    expect(items).toHaveLength(4);
    expect(items[0]).toMatchObject({
      kind: "reasoning",
      id: "step-reason",
      turnId: "turn-5",
      status: "completed",
      text: "Checking **header chip** and drawer reuse.",
    });
    expect(items[1]).toMatchObject({
      kind: "step",
      stepKind: "command",
      title: "pnpm test",
      status: "completed",
      durationMs: 1200,
      exitCode: 0,
      output: "all passed",
    });
    expect(items[2]).toMatchObject({
      kind: "step",
      stepKind: "mcp",
      status: "running",
    });
    expect(items[3]).toMatchObject({
      kind: "plan",
      entries: [{ text: "Reuse drawer activity rows", status: "completed" }],
    });

    expect(defaultInlineActivityItemExpanded(items[0]!)).toBe(true);
    expect(defaultInlineActivityItemExpanded(items[1]!)).toBe(false);
    expect(defaultInlineActivityItemExpanded(items[2]!)).toBe(true);
    expect(defaultInlineActivityItemExpanded(items[3]!)).toBe(true);
  });

  it("renders ActivityReasoningRow, ActivityStepRow, and ActivityPlanCard inside InlineActivityPanel", async () => {
    const i18n = createAppI18n("zh-CN");
    const app = createSSRApp({
      render: () =>
        h(InlineActivityPanel, {
          steps,
          turnId: "turn-5",
        }),
    });
    app.use(i18n);
    const html = await renderToString(app);

    expect(html).toContain('data-testid="inline-activity-panel"');
    expect(html).toContain('data-testid="direct-steps-list"');
    expect(html).toContain("activity-reasoning-row");
    expect(html).toContain("<strong>header chip</strong>");
    expect(html).toContain("activity-step-row");
    expect(html).toContain("$ pnpm test");
    expect(html).toContain("is-conflua-mcp");
    expect(html).toContain("activity-plan-card");
    expect(html).toContain("Reuse drawer activity rows");
  });

  it("renders regular project header chip to open right drawer and keeps footer strictly for collapse toggle", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const i18n = createAppI18n("zh-CN");

    const regularApp = createSSRApp({
      render: () =>
        h(
          MessageRow,
          createRowProps(false, {
            showCollapseToggle: true,
            sourceChannel: { id: "ch-2", label: "ops", navigable: true },
            recipients: [{ id: "u-1", member: { id: "u-1", name: "用户" } }],
          }),
        ),
    });
    regularApp.use(pinia);
    regularApp.use(i18n);
    const regularHtml = await renderToString(regularApp);

    const headingEnd = regularHtml.indexOf("message-heading-meta");
    const chipIndex = regularHtml.indexOf('data-testid="message-steps-open-activity"');
    const sourceChannelIndex = regularHtml.indexOf("message-source-channel");
    const mentionsIndex = regularHtml.indexOf("message-mentions");
    const footerIndex = regularHtml.indexOf('data-testid="message-footer"');

    expect(chipIndex).toBeGreaterThan(-1);
    expect(chipIndex).toBeLessThan(headingEnd);
    expect(chipIndex).toBeLessThan(sourceChannelIndex);
    expect(chipIndex).toBeLessThan(mentionsIndex);
    expect(regularHtml).toContain("已执行 4 个步骤");
    expect(regularHtml).toContain("2.4s");
    expect(regularHtml).toContain('aria-expanded="false"');
    expect(regularHtml).not.toContain('data-testid="inline-activity-panel"');
    expect(regularHtml).not.toContain('data-testid="direct-steps-toggle"');
    expect(footerIndex).toBeGreaterThan(regularHtml.indexOf("message-content-shell"));
    const footerHtml = regularHtml.slice(footerIndex);
    expect(footerHtml).toContain('class="message-collapse-toggle"');
    expect(footerHtml).not.toContain('data-testid="message-steps-open-activity"');

    // Active drawer state highlights chip with aria-expanded="true"
    const openRegularApp = createSSRApp({
      render: () => h(MessageRow, createRowProps(false, { isActivityOpen: true })),
    });
    openRegularApp.use(pinia);
    openRegularApp.use(i18n);
    const openRegularHtml = await renderToString(openRegularApp);
    expect(openRegularHtml).toContain('data-testid="message-steps-open-activity"');
    expect(openRegularHtml).toContain('aria-expanded="true"');

    // External member degrades to static badge
    const externalApp = createSSRApp({
      render: () => h(MessageRow, createRowProps(false, { authorActionMember: externalMember })),
    });
    externalApp.use(pinia);
    externalApp.use(i18n);
    const externalHtml = await renderToString(externalApp);
    expect(externalHtml).toContain('data-testid="message-activity-summary"');
    expect(externalHtml).toContain("is-static");
    expect(externalHtml).not.toContain('data-testid="message-steps-open-activity"');
    expect(externalHtml).not.toContain('data-testid="message-footer"');

    // Clicking regular chip triggers toggleActivity with authorActionMember
    interface MockNode {
      tag: string;
      parent: MockNode | null;
      children: MockNode[];
    }
    const renderer = createRenderer<MockNode, MockNode>({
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
    const onToggleActivity = vi.fn();
    let exposed: { $: { setupState: { handleToggleAuthorActivity: () => void } } } | null = null;
    const RowMount = {
      ...MessageRow,
      ssrRender: undefined,
      render: () => null,
    } as unknown as Component;
    const mountApp = renderer.createApp({
      render: () =>
        h(RowMount, {
          ...createRowProps(false),
          onToggleActivity,
          ref: (instance: unknown) => {
            exposed = instance as {
              $: { setupState: { handleToggleAuthorActivity: () => void } };
            } | null;
          },
        }),
    });
    mountApp.provide(ssrContextKey, { modules: new Set() });
    mountApp.use(pinia);
    mountApp.use(i18n);
    mountApp.mount({ tag: "root", parent: null, children: [] });
    await nextTick();
    exposed!.$.setupState.handleToggleAuthorActivity();
    expect(onToggleActivity).toHaveBeenCalledTimes(1);
    expect(onToggleActivity).toHaveBeenCalledWith(managedMember);
    mountApp.unmount();
  });

  it("renders direct-mode header chip right after author identity without model suffix and toggles inline drawer activity panel", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const i18n = createAppI18n("zh-CN");

    const collapsedApp = createSSRApp({
      render: () => h(MessageRow, createRowProps(true)),
    });
    collapsedApp.use(pinia);
    collapsedApp.use(i18n);
    const collapsedHtml = await renderToString(collapsedApp);

    const authorIndex = collapsedHtml.indexOf("member-identity");
    const toggleIndex = collapsedHtml.indexOf('data-testid="direct-steps-toggle"');
    const headingMetaIndex = collapsedHtml.indexOf("message-heading-meta");
    expect(authorIndex).toBeGreaterThan(-1);
    expect(toggleIndex).toBeGreaterThan(authorIndex);
    expect(toggleIndex).toBeLessThan(headingMetaIndex);
    expect(collapsedHtml).not.toContain("claude-sonnet-4-6");
    expect(collapsedHtml).toContain('aria-expanded="false"');
    expect(collapsedHtml).toContain("已执行 4 个步骤");
    expect(collapsedHtml).toContain("2.4s");
    expect(collapsedHtml).not.toContain('data-testid="message-steps-open-activity"');
    expect(collapsedHtml).not.toContain('data-testid="inline-activity-panel"');

    // Expand activityExpanded in setup before SSR render to verify inline drawer components appear between heading and content
    const ExpandedMessageRow = {
      ...MessageRow,
      setup(
        props: Record<string, unknown>,
        ctx: Parameters<NonNullable<typeof MessageRow.setup>>[1],
      ) {
        const result = MessageRow.setup!(
          props as Parameters<NonNullable<typeof MessageRow.setup>>[0],
          ctx,
        ) as Record<string, { value: boolean }>;
        result.activityExpanded!.value = true;
        return result;
      },
    } as unknown as Component;

    const expandedApp = createSSRApp({
      render: () => h(ExpandedMessageRow, createRowProps(true)),
    });
    expandedApp.use(pinia);
    expandedApp.use(i18n);
    const expandedHtml = await renderToString(expandedApp);
    const headingEnd = expandedHtml.indexOf("message-heading-meta");
    const panelIndex = expandedHtml.indexOf('data-testid="inline-activity-panel"');
    const contentShellIndex = expandedHtml.indexOf("message-content-shell");
    expect(expandedHtml).toContain('aria-expanded="true"');
    expect(panelIndex).toBeGreaterThan(headingEnd);
    expect(panelIndex).toBeLessThan(contentShellIndex);
    expect(expandedHtml).toContain("activity-reasoning-row");
    expect(expandedHtml).toContain("activity-step-row");
    expect(expandedHtml).toContain("activity-plan-card");
  });

  it("exempts .message-activity-chip clicks from dismissing MemberActivityDrawer", () => {
    const drawer = { contains: () => false };
    const chipTarget = {
      closest: (selector: string) => selector.includes(".message-activity-chip"),
    };
    const shouldDismiss = shouldDismissActivityDrawerOnPointerDown(
      {
        pointerType: "mouse",
        button: 0,
        target: chipTarget as unknown as EventTarget,
      },
      drawer,
    );
    expect(shouldDismiss).toBe(false);
  });
});
