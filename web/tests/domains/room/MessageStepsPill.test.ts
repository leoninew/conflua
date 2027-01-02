import { createPinia, setActivePinia } from "pinia";
import { describe, expect, it, vi } from "vitest";
import { createSSRApp, h } from "vue";
import { renderToString } from "vue/server-renderer";

import MessageRow from "@/domains/room/MessageRow.vue";
import MessageStepsPill from "@/domains/room/MessageStepsPill.vue";
import { createAppI18n } from "@/i18n";
import type { DirectStepSummary, Member, RoomMessage } from "@/services/roomApi";

const steps: DirectStepSummary[] = [
  {
    itemId: "step-0",
    kind: "reasoning",
    title: "思考",
    status: "completed",
    detail: "Checking footer layout and non-floating collapse toggle.",
  },
  {
    itemId: "step-1",
    kind: "command",
    title: "pnpm test",
    status: "completed",
    durationMs: 1200,
    detail: "all passed",
  },
  {
    itemId: "step-2",
    kind: "plan",
    title: "Update UI",
    status: "completed",
    planEntries: [{ text: "Extract MessageStepsPill", status: "completed" }],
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
    showCollapseToggle: boolean;
    isCollapsed: boolean;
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
    isSpeaking: false,
    isMenuOpen: false,
    isCollapsed: overrides?.isCollapsed ?? false,
    showCollapseToggle: overrides?.showCollapseToggle ?? false,
    isJumpTarget: false,
    isUser: false,
    authorName: "Claude",
    authorMember: managedMember,
    authorActionMember: managedMember,
    recipients: [],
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

describe("MessageStepsPill", () => {
  it("renders compact footer trigger without latest tool title and expands reasoning and step details", async () => {
    const i18n = createAppI18n("zh-CN");
    const onOpenActivity = vi.fn();

    const collapsedApp = createSSRApp({
      render: () =>
        h(MessageStepsPill, {
          steps,
          durationMs: 2400,
          canOpenFullActivity: false,
        }),
    });
    collapsedApp.use(i18n);
    const collapsedHtml = await renderToString(collapsedApp);
    expect(collapsedHtml).toContain("is-footer");
    expect(collapsedHtml).toContain("message-footer-bar");
    expect(collapsedHtml).toContain('data-testid="direct-steps-toggle"');
    expect(collapsedHtml).toContain('aria-expanded="false"');
    expect(collapsedHtml).toContain("已执行 3 个步骤");
    expect(collapsedHtml).toContain("2.4s");
    expect(collapsedHtml).not.toContain("Update UI");
    expect(collapsedHtml).not.toContain("pnpm test");
    expect(collapsedHtml).not.toContain('data-testid="direct-steps-list"');
    expect(collapsedHtml).not.toContain('data-testid="message-steps-open-activity"');

    const expandedApp = createSSRApp({
      render: () =>
        h(MessageStepsPill, {
          steps,
          durationMs: 2400,
          expanded: true,
          canOpenFullActivity: true,
          onOpenActivity,
        }),
    });
    expandedApp.use(i18n);
    const expandedHtml = await renderToString(expandedApp);
    expect(expandedHtml).toContain('aria-expanded="true"');
    expect(expandedHtml).toContain('data-testid="direct-steps-list"');
    expect(expandedHtml).toContain('data-step-kind="reasoning"');
    expect(expandedHtml).toContain("Checking footer layout and non-floating collapse toggle.");
    expect(expandedHtml).toContain("pnpm test");
    expect(expandedHtml).toContain("all passed");
    expect(expandedHtml).toContain("Extract MessageStepsPill");
    expect(expandedHtml).toContain('data-testid="message-steps-open-activity"');
    expect(onOpenActivity).not.toHaveBeenCalled();
  });

  it("places steps trigger, activity action, and non-floating collapse toggle in MessageRow footer below content", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const i18n = createAppI18n("zh-CN");

    const regularApp = createSSRApp({
      render: () => h(MessageRow, createRowProps(false, { showCollapseToggle: true })),
    });
    regularApp.use(pinia);
    regularApp.use(i18n);
    const regularHtml = await renderToString(regularApp);

    const contentShellIndex = regularHtml.indexOf("message-content-shell");
    const footerIndex = regularHtml.indexOf('data-testid="message-footer"');
    const pillIndex = regularHtml.indexOf('data-testid="message-steps-pill"');
    const activityIndex = regularHtml.indexOf('data-testid="message-steps-open-activity"');
    const collapseIndex = regularHtml.indexOf('class="message-collapse-toggle"');

    expect(contentShellIndex).toBeGreaterThan(-1);
    expect(footerIndex).toBeGreaterThan(contentShellIndex);
    expect(pillIndex).toBeGreaterThan(footerIndex);
    expect(activityIndex).toBeGreaterThan(pillIndex);
    expect(collapseIndex).toBeGreaterThan(activityIndex);

    const contentShellSlice = regularHtml.slice(contentShellIndex, footerIndex);
    expect(contentShellSlice).not.toContain('data-testid="message-steps-pill"');
    expect(contentShellSlice).not.toContain("message-collapse-toggle");
    expect(regularHtml).toContain("已执行 3 个步骤");
    expect(regularHtml).toContain("2.4s");
    expect(regularHtml).not.toContain("Update UI");

    const directApp = createSSRApp({
      render: () => h(MessageRow, createRowProps(true, { showCollapseToggle: true })),
    });
    directApp.use(pinia);
    directApp.use(i18n);
    const directHtml = await renderToString(directApp);
    expect(directHtml).toContain('data-testid="message-footer"');
    expect(directHtml).toContain('data-testid="message-steps-pill"');
    expect(directHtml).toContain("已执行 3 个步骤");
    expect(directHtml).toContain("2.4s");
    expect(directHtml).toContain('class="message-collapse-toggle"');
    expect(directHtml).not.toContain('data-testid="message-steps-open-activity"');
    expect(directHtml).not.toContain("Update UI");

    const noStepsLongApp = createSSRApp({
      render: () =>
        h(
          MessageRow,
          createRowProps(false, {
            message: { ...baseMessage, id: "msg-long-only", directMeta: null },
            showCollapseToggle: true,
            isCollapsed: true,
          }),
        ),
    });
    noStepsLongApp.use(pinia);
    noStepsLongApp.use(i18n);
    const noStepsLongHtml = await renderToString(noStepsLongApp);
    expect(noStepsLongHtml.indexOf('data-testid="message-footer"')).toBeGreaterThan(
      noStepsLongHtml.indexOf("message-content-shell"),
    );
    expect(noStepsLongHtml).not.toContain('data-testid="message-steps-pill"');
    expect(noStepsLongHtml).toContain("message-footer-bar");
    expect(noStepsLongHtml).toContain('class="message-collapse-toggle"');
  });
});
