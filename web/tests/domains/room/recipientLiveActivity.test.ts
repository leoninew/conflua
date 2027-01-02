import { createPinia, setActivePinia } from "pinia";
import { describe, expect, it } from "vitest";
import { createSSRApp, h } from "vue";
import { renderToString } from "vue/server-renderer";

import MessageRow from "@/domains/room/MessageRow.vue";
import { resolveRecipientLiveActivities } from "@/domains/room/recipientLiveActivity";
import { createAppI18n } from "@/i18n";
import type { Delivery, Member, RoomMessage } from "@/services/roomApi";
import type { LiveMemberActivityProgress } from "@/stores/memberActivity";

function makeAgent(overrides: Partial<Member> = {}): Member {
  return {
    id: "m-product",
    kind: "agent",
    sessionId: "sess-product",
    name: "产品",
    initials: "产",
    presence: "busy",
    activity: "",
    activitySource: "session",
    hostingMode: "managed",
    observedAt: null,
    deletedAt: null,
    ...overrides,
  };
}

function makeDelivery(overrides: Partial<Delivery> = {}): Delivery {
  return {
    id: "del-1",
    targetMemberId: "m-product",
    targetSessionId: "sess-product",
    clientMessageId: "c-1",
    status: "received",
    updatedAt: "2027-01-02T10:00:00.000Z",
    queuedAt: null,
    receivedAt: "2027-01-02T10:00:01.000Z",
    receivedItemId: null,
    receivedTurnId: null,
    activationAttemptedAt: null,
    note: null,
    queuedSubmissionId: null,
    receipt: null,
    error: null,
    ...overrides,
  };
}

function makeMessage(overrides: Partial<RoomMessage> = {}): RoomMessage {
  return {
    id: "msg-1",
    publicationId: "pub-1",
    seq: 1,
    senderId: "m-user",
    senderName: "用户",
    content: "Please check this.",
    mentionedMemberIds: ["m-product"],
    recipientIds: ["m-product"],
    replyToMessageId: null,
    createdAt: "2027-01-02T10:00:00.000Z",
    deliveries: [],
    messageKind: "chat",
    directMeta: null,
    ...overrides,
  };
}

describe("resolveRecipientLiveActivities", () => {
  it("matches exact delivery.receivedTurnId first and attaches live step count and startedAt", () => {
    const product = makeAgent();
    const olderMsg = makeMessage({
      id: "msg-1",
      seq: 1,
      deliveries: [makeDelivery({ receivedTurnId: "turn-active" })],
    });
    const newerMsg = makeMessage({
      id: "msg-2",
      seq: 2,
      deliveries: [makeDelivery({ id: "del-2", status: "queued", receivedTurnId: null })],
    });
    const liveProgress: Record<string, LiveMemberActivityProgress> = {
      "sess-product": {
        channelId: "ch-1",
        sessionId: "sess-product",
        turnId: "turn-active",
        stepCount: 4,
        startedAt: "2027-01-02T10:00:02.000Z",
        isRunning: true,
      },
    };

    const attributed = resolveRecipientLiveActivities({
      directMode: false,
      channelId: "ch-1",
      messages: [olderMsg, newerMsg],
      members: [product],
      liveProgressBySession: liveProgress,
    });

    expect(attributed.get("msg-1")?.get("m-product")).toEqual({
      stepCount: 4,
      startedAt: "2027-01-02T10:00:02.000Z",
    });
    expect(attributed.has("msg-2")).toBe(false);
  });

  it("falls back to latest unreplied target message and hides automatically once the agent replies", () => {
    const product = makeAgent();
    const msg1 = makeMessage({
      id: "msg-1",
      seq: 1,
      deliveries: [makeDelivery({ status: "received", receivedAt: "2027-01-02T10:00:01.000Z" })],
    });
    const msg2 = makeMessage({
      id: "msg-2",
      seq: 2,
      deliveries: [makeDelivery({ id: "del-2", status: "pending", receivedAt: null })],
      createdAt: "2027-01-02T10:01:00.000Z",
    });

    const beforeReply = resolveRecipientLiveActivities({
      directMode: false,
      channelId: "ch-1",
      messages: [msg1, msg2],
      members: [product],
      liveProgressBySession: {},
    });
    expect(beforeReply.has("msg-1")).toBe(false);
    expect(beforeReply.get("msg-2")?.get("m-product")).toEqual({
      stepCount: 0,
      startedAt: "2027-01-02T10:01:00.000Z",
    });

    const replyMsg = makeMessage({
      id: "msg-3",
      seq: 3,
      senderId: "m-product",
      senderName: "产品",
      recipientIds: ["m-user"],
      mentionedMemberIds: ["m-user"],
      deliveries: [],
    });
    const afterReply = resolveRecipientLiveActivities({
      directMode: false,
      channelId: "ch-1",
      messages: [msg1, msg2, replyMsg],
      members: [product],
      liveProgressBySession: {},
    });
    expect(afterReply.size).toBe(0);
  });

  it("isolates multi-agent concurrent attribution and prevents cross-channel leakage", () => {
    const product = makeAgent({ id: "m-product", sessionId: "sess-p" });
    const backend = makeAgent({ id: "m-backend", name: "后端", sessionId: "sess-b" });
    const msg = makeMessage({
      id: "msg-10",
      seq: 10,
      recipientIds: ["m-product", "m-backend"],
      mentionedMemberIds: ["m-product", "m-backend"],
      deliveries: [
        makeDelivery({
          id: "del-p",
          targetMemberId: "m-product",
          targetSessionId: "sess-p",
          receivedTurnId: "turn-p",
        }),
        makeDelivery({
          id: "del-b",
          targetMemberId: "m-backend",
          targetSessionId: "sess-b",
          receivedTurnId: "turn-b",
        }),
      ],
    });

    const attributed = resolveRecipientLiveActivities({
      directMode: false,
      channelId: "ch-1",
      messages: [msg],
      members: [product, backend],
      liveProgressBySession: {
        "sess-p": {
          channelId: "ch-1",
          sessionId: "sess-p",
          turnId: "turn-p",
          stepCount: 2,
          startedAt: "2027-01-02T10:00:02.000Z",
          isRunning: true,
        },
        "sess-b": {
          channelId: "ch-other",
          sessionId: "sess-b",
          turnId: "turn-b",
          stepCount: 5,
          startedAt: "2027-01-02T10:00:03.000Z",
          isRunning: true,
        },
      },
    });

    expect(attributed.get("msg-10")?.get("m-product")).toEqual({
      stepCount: 2,
      startedAt: "2027-01-02T10:00:02.000Z",
    });
    expect(attributed.get("msg-10")?.has("m-backend")).toBe(false);
  });

  it("renders recipient live thinking and step chips directly beside target agents in MessageRow", async () => {
    const pinia = createPinia();
    setActivePinia(pinia);
    const i18n = createAppI18n("zh-CN");
    const product = makeAgent({ id: "m-product", name: "产品" });
    const backend = makeAgent({ id: "m-backend", name: "后端", sessionId: "sess-b" });

    const app = createSSRApp({
      render: () =>
        h(MessageRow, {
          message: makeMessage({
            id: "msg-20",
            seq: 20,
            recipientIds: ["m-product", "m-backend"],
            mentionedMemberIds: ["m-product", "m-backend"],
          }),
          isOptimistic: false,
          showDateDivider: false,
          dateLabel: "",
          showMinuteDivider: false,
          minuteLabel: "10:00",
          isSelected: false,
          isSpeaking: false,
          isMenuOpen: false,
          isCollapsed: false,
          showCollapseToggle: false,
          isJumpTarget: false,
          isUser: true,
          authorName: "用户",
          authorMember: { id: "m-user", name: "用户", kind: "human" },
          recipients: [
            {
              id: "m-product",
              member: product,
              actionMember: product,
              liveActivity: { stepCount: 0, startedAt: "2027-01-02T00:00:00.000Z" },
              isActivityOpen: false,
            },
            {
              id: "m-backend",
              member: backend,
              actionMember: backend,
              liveActivity: { stepCount: 3, startedAt: "2027-01-02T00:00:00.000Z" },
              isActivityOpen: true,
            },
          ],
          renderedContent: "<p>Please check this.</p>",
          remainingCapabilities: [],
          skillDescriptions: new Map<string, string>(),
          referenceLabel: "#20",
          readonly: false,
          directMode: false,
          busy: false,
          speechSupported: false,
          interruptingMemberIds: [],
          resumingMemberIds: [],
          closingSessionMemberIds: [],
        }),
    });
    app.use(pinia);
    app.use(i18n);
    const html = await renderToString(app);

    const productChipMatch = html.match(
      /<button[^>]*data-testid="recipient-live-activity-m-product"[\s\S]*?<\/button>/,
    );
    expect(productChipMatch).not.toBeNull();
    expect(productChipMatch![0]).toContain("正在思考…");
    expect(productChipMatch![0]).toContain('aria-expanded="false"');

    const backendChipMatch = html.match(
      /<button[^>]*data-testid="recipient-live-activity-m-backend"[\s\S]*?<\/button>/,
    );
    expect(backendChipMatch).not.toBeNull();
    expect(backendChipMatch![0]).toContain("已执行 3 个步骤");
    expect(backendChipMatch![0]).toContain('aria-expanded="true"');
  });
});
