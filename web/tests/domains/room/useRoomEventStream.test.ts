import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { computed, ref } from "vue";

import { useRoomEventStream } from "@/domains/room/useRoomEventStream";
import { useRoomPanel } from "@/domains/room/useRoomPanel";
import type { useMessageQueue } from "@/domains/room/useMessageQueue";
import {
  resetMessageAlertsForTest,
  subscribeIncomingAlerts,
  useAlertPreferences,
  type IncomingAlertPayload,
} from "@/services/messageAlerts";
import { fetchRoomMessageUpdates, fetchRoomMetadata } from "@/services/roomApi";
import type { RoomEventPage, RoomMessage } from "@/services/roomApi";
import { subscribeRoomEvents, type SyncState } from "@/services/roomEvents";
import { resetSpeechPlaybackForTest, useSpeechPlayback } from "@/services/speechPlayback";
import { useRoomsStore } from "@/stores/rooms";

import { roomFixture } from "../../fixtures/room";

vi.mock("@/services/roomEvents", () => ({
  subscribeRoomEvents: vi.fn(),
}));

vi.mock("@/services/roomApi", () => ({
  clearRoom: vi.fn(),
  createRoom: vi.fn(),
  deleteRoom: vi.fn(),
  fetchRooms: vi.fn(),
  updateRoom: vi.fn(),
  fetchRoomMessageUpdates: vi.fn(),
  fetchRoomMetadata: vi.fn(),
}));

class FakeUtterance {
  lang = "";
  onend: (() => void) | null = null;
  onerror: (() => void) | null = null;
  constructor(readonly text: string) {}
}

describe("useRoomEventStream message_deleted handling", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    setActivePinia(createPinia());
    resetSpeechPlaybackForTest();
  });

  afterEach(() => {
    resetSpeechPlaybackForTest();
    vi.unstubAllGlobals();
  });

  it("removes deleted messages in place and cleans up speech, reply, details, and queue cursor", async () => {
    const cancel = vi.fn();
    vi.stubGlobal("SpeechSynthesisUtterance", FakeUtterance);
    vi.stubGlobal("window", {
      speechSynthesis: {
        speak: vi.fn(),
        cancel,
      },
    });
    resetSpeechPlaybackForTest();

    const roomsStore = useRoomsStore();
    const snapshot = roomFixture();
    const roomId = snapshot.room.id;
    const channelId = "channel-default";
    const deletedMessage = snapshot.messages[0]!;
    roomsStore.sync(snapshot, channelId);

    const speech = useSpeechPlayback();
    expect(speech.toggleMessageSpeech(deletedMessage.id, deletedMessage.content)).toBe(true);
    expect(speech.speakingMessageId.value).toBe(deletedMessage.id);

    const roomPanel = useRoomPanel(
      () => roomsStore.snapshots[roomsStore.snapshotKey(roomId, channelId)]?.messages ?? [],
    );
    roomPanel.selectMessage(deletedMessage);

    const replyTo = ref<RoomMessage | undefined>(deletedMessage);
    const cancelReply = vi.fn(() => {
      replyTo.value = undefined;
    });
    const queueCursor = {
      reset: vi.fn(),
      resume: vi.fn((eventId: number) => eventId),
      advance: vi.fn(),
    };
    const messageQueue = {
      reset: vi.fn(),
    } as unknown as ReturnType<typeof useMessageQueue>;

    let onPage!: (page: RoomEventPage) => Promise<void>;
    vi.mocked(subscribeRoomEvents).mockImplementation((_room, _after, handler) => {
      onPage = handler;
      return vi.fn();
    });
    vi.mocked(fetchRoomMessageUpdates).mockResolvedValue([]);
    vi.mocked(fetchRoomMetadata).mockResolvedValue(snapshot);

    const stream = useRoomEventStream({
      active: ref(true),
      locale: ref("zh-CN"),
      currentChannelId: ref(channelId),
      isArchivedChannel: computed(() => false),
      replyTo,
      cancelReply,
      filters: () => ({}),
      roomPanel,
      messageQueue,
      queueCursor,
      timeline: ref(undefined),
      getLoadVersion: () => 1,
      getSignal: () => undefined,
      markTasksStale: vi.fn(),
      refreshRoomChannels: vi.fn().mockResolvedValue(undefined),
      loadChannelMetadata: vi.fn().mockResolvedValue(snapshot),
      clearUnavailableFilters: () => false,
      loadRoom: vi.fn().mockResolvedValue(true),
    });

    stream.start(roomsStore.snapshotKey(roomId, channelId), roomId, 1);

    const page: RoomEventPage = {
      events: [
        {
          eventId: 11,
          kind: "message_deleted",
          entityId: deletedMessage.id,
          messageId: deletedMessage.id,
        },
      ],
      nextEventId: 11,
      hasMore: false,
      resyncRequired: false,
    };
    await onPage(page);

    expect(
      roomsStore.snapshots[roomsStore.snapshotKey(roomId, channelId)]!.messages.map((m) => m.id),
    ).toEqual(["msg-0002"]);
    expect(
      roomsStore.snapshots[roomsStore.snapshotKey(roomId, channelId)]!.summary.totalMessages,
    ).toBe(1);
    expect(speech.speakingMessageId.value).toBeNull();
    expect(cancel).toHaveBeenCalled();
    expect(cancelReply).toHaveBeenCalledOnce();
    expect(replyTo.value).toBeUndefined();
    expect(roomPanel.target.value).toBeUndefined();
    expect(queueCursor.advance).toHaveBeenCalledWith(page);
    expect(fetchRoomMessageUpdates).not.toHaveBeenCalled();
  });
});

describe("useRoomEventStream sync banner & arrival alerts", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    vi.useFakeTimers();
    setActivePinia(createPinia());
    resetSpeechPlaybackForTest();
    resetMessageAlertsForTest();
  });

  afterEach(() => {
    resetSpeechPlaybackForTest();
    resetMessageAlertsForTest();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it("debounces showReconnectBanner by 1500ms on reconnecting and clears on connected or stop", () => {
    const roomsStore = useRoomsStore();
    const snapshot = roomFixture();
    const roomId = snapshot.room.id;
    const channelId = "channel-default";
    roomsStore.sync(snapshot, channelId);

    const roomPanel = useRoomPanel(
      () => roomsStore.snapshots[roomsStore.snapshotKey(roomId, channelId)]?.messages ?? [],
    );
    let onStatus: ((state: SyncState) => void) | undefined;
    vi.mocked(subscribeRoomEvents).mockImplementation((_room, _after, _handler, status) => {
      onStatus = status;
      return vi.fn();
    });

    const stream = useRoomEventStream({
      active: ref(true),
      locale: ref("zh-CN"),
      currentChannelId: ref(channelId),
      isArchivedChannel: computed(() => false),
      replyTo: ref(undefined),
      cancelReply: vi.fn(),
      filters: () => ({}),
      roomPanel,
      messageQueue: { reset: vi.fn() } as unknown as ReturnType<typeof useMessageQueue>,
      queueCursor: {
        reset: vi.fn(),
        resume: (eventId: number) => eventId,
        advance: vi.fn(),
      },
      timeline: ref(undefined),
      getLoadVersion: () => 1,
      getSignal: () => undefined,
      markTasksStale: vi.fn(),
      refreshRoomChannels: vi.fn().mockResolvedValue(undefined),
      loadChannelMetadata: vi.fn().mockResolvedValue(snapshot),
      clearUnavailableFilters: () => false,
      loadRoom: vi.fn().mockResolvedValue(true),
    });

    stream.start(roomsStore.snapshotKey(roomId, channelId), roomId, 1);
    expect(stream.syncState.value).toBe("connecting");
    expect(stream.showReconnectBanner.value).toBe(false);

    // Quick recovery before 1500ms does not flash the banner
    onStatus?.("reconnecting");
    vi.advanceTimersByTime(1499);
    expect(stream.showReconnectBanner.value).toBe(false);
    onStatus?.("connected");
    vi.advanceTimersByTime(500);
    expect(stream.syncState.value).toBe("connected");
    expect(stream.showReconnectBanner.value).toBe(false);

    // Sustained reconnecting >= 1500ms shows the banner until connected or stop()
    onStatus?.("reconnecting");
    vi.advanceTimersByTime(1500);
    expect(stream.showReconnectBanner.value).toBe(true);
    onStatus?.("connected");
    expect(stream.showReconnectBanner.value).toBe(false);

    onStatus?.("reconnecting");
    vi.advanceTimersByTime(1500);
    expect(stream.showReconnectBanner.value).toBe(true);
    stream.stop();
    expect(stream.showReconnectBanner.value).toBe(false);
    expect(stream.syncState.value).toBe("connected");
  });

  it("emits incoming agent alerts with mentions check and triggers desktop notification when away/unfocused", async () => {
    const notifications: Array<{
      title: string;
      options?: NotificationOptions;
      onclick: ((event: Event) => unknown) | null;
      close: ReturnType<typeof vi.fn>;
    }> = [];
    class FakeNotification {
      static permission: NotificationPermission = "granted";
      static requestPermission = vi.fn(async () => "granted" as NotificationPermission);
      onclick: ((event: Event) => unknown) | null = null;
      close = vi.fn();
      constructor(
        public title: string,
        public options?: NotificationOptions,
      ) {
        notifications.push(this);
      }
    }
    vi.stubGlobal("Notification", FakeNotification);
    vi.stubGlobal("window", { focus: vi.fn() });
    vi.stubGlobal("document", { visibilityState: "hidden", hasFocus: () => false });

    const { setDesktopNotification } = useAlertPreferences();
    setDesktopNotification(true);

    const received: IncomingAlertPayload[] = [];
    const unsubscribe = subscribeIncomingAlerts((payload) => received.push(payload));

    const roomsStore = useRoomsStore();
    const snapshot = roomFixture();
    const roomId = snapshot.room.id;
    const channelId = "channel-default";
    roomsStore.sync(snapshot, channelId);

    const roomPanel = useRoomPanel(
      () => roomsStore.snapshots[roomsStore.snapshotKey(roomId, channelId)]?.messages ?? [],
    );

    let onPage!: (page: RoomEventPage) => Promise<void>;
    vi.mocked(subscribeRoomEvents).mockImplementation((_room, _after, handler) => {
      onPage = handler;
      return vi.fn();
    });

    const longBody = `${"A".repeat(140)} end`;
    const humanMessage: RoomMessage = {
      id: "msg-0003",
      publicationId: "pub-3",
      seq: 3,
      senderId: "user",
      senderName: "用户",
      content: "Human question",
      mentionedMemberIds: ["frontend-worker"],
      recipientIds: ["frontend-worker"],
      replyToMessageId: null,
      createdAt: "2026-12-17T08:01:00Z",
      deliveries: [],
    };
    const agentReply: RoomMessage = {
      id: "msg-0004",
      publicationId: "pub-4",
      seq: 4,
      senderId: "frontend-worker",
      senderName: "前端 Worker",
      content: longBody,
      mentionedMemberIds: ["user"],
      recipientIds: ["user"],
      replyToMessageId: null,
      createdAt: "2026-12-17T08:02:00Z",
      deliveries: [],
    };

    vi.mocked(fetchRoomMessageUpdates).mockResolvedValue([humanMessage, agentReply]);
    vi.mocked(fetchRoomMetadata).mockResolvedValue(snapshot);

    const onAlertNavigate = vi.fn();
    const stream = useRoomEventStream({
      active: ref(true),
      locale: ref("zh-CN"),
      currentChannelId: ref(channelId),
      isArchivedChannel: computed(() => false),
      replyTo: ref(undefined),
      cancelReply: vi.fn(),
      filters: () => ({}),
      roomPanel,
      messageQueue: { reset: vi.fn() } as unknown as ReturnType<typeof useMessageQueue>,
      queueCursor: {
        reset: vi.fn(),
        resume: (eventId: number) => eventId,
        advance: vi.fn(),
      },
      timeline: ref(undefined),
      getLoadVersion: () => 1,
      getSignal: () => undefined,
      markTasksStale: vi.fn(),
      refreshRoomChannels: vi.fn().mockResolvedValue(undefined),
      loadChannelMetadata: vi.fn().mockResolvedValue(snapshot),
      clearUnavailableFilters: () => false,
      loadRoom: vi.fn().mockResolvedValue(true),
      getChannelName: () => "General",
      formatAlertTitle: (sender, room) => `${sender} · ${room}`,
      onAlertNavigate,
    });

    stream.start(roomsStore.snapshotKey(roomId, channelId), roomId, 1);
    await onPage({
      events: [
        { eventId: 11, kind: "message", entityId: humanMessage.id, messageId: humanMessage.id },
        { eventId: 12, kind: "message", entityId: agentReply.id, messageId: agentReply.id },
      ],
      nextEventId: 12,
      hasMore: false,
      resyncRequired: false,
    });

    // Human message ignored; agent reply emits alert with truncated <= 120 preview and navigation handler
    expect(received).toHaveLength(1);
    expect(received[0]).toMatchObject({
      roomId,
      roomName: snapshot.room.name,
      channelId,
      channelName: "General",
      seq: 4,
      messageId: "msg-0004",
      senderName: "前端 Worker",
      mentionsUser: true,
    });
    expect(received[0]!.preview.length).toBeLessThanOrEqual(120);
    expect(notifications).toHaveLength(1);
    expect(notifications[0]!.title).toBe(`前端 Worker · ${snapshot.room.name}`);

    notifications[0]!.onclick?.({} as Event);
    expect(onAlertNavigate).toHaveBeenCalledWith(channelId, 4);
    unsubscribe();
  });

  it("excludes optimistic IDs from retainedIds and merges incoming WS messages replacing optimistic placeholders", async () => {
    const roomsStore = useRoomsStore();
    const snapshot = roomFixture();
    const roomId = snapshot.room.id;
    const channelId = "channel-default";
    roomsStore.sync(snapshot, channelId);

    const optimisticMsg: RoomMessage = {
      id: "optimistic:pub-ws-merge",
      publicationId: "pub-ws-merge",
      seq: 3,
      senderId: "user",
      senderName: "用户",
      content: "Optimistic WS test",
      mentionedMemberIds: ["frontend-worker"],
      recipientIds: ["frontend-worker"],
      replyToMessageId: null,
      createdAt: "2026-12-17T08:01:00Z",
      deliveries: [],
    };
    roomsStore.insertOptimisticMessage(roomId, channelId, optimisticMsg);

    const roomPanel = useRoomPanel(
      () => roomsStore.snapshots[roomsStore.snapshotKey(roomId, channelId)]?.messages ?? [],
    );

    let onPage!: (page: RoomEventPage) => Promise<void>;
    vi.mocked(subscribeRoomEvents).mockImplementation((_room, _after, handler) => {
      onPage = handler;
      return vi.fn();
    });

    const confirmedFromWs: RoomMessage = {
      ...optimisticMsg,
      id: "msg-0003",
      seq: 3,
    };
    vi.mocked(fetchRoomMessageUpdates).mockResolvedValue([confirmedFromWs]);

    const stream = useRoomEventStream({
      active: ref(true),
      locale: ref("zh-CN"),
      currentChannelId: ref(channelId),
      isArchivedChannel: computed(() => false),
      replyTo: ref(undefined),
      cancelReply: vi.fn(),
      filters: () => ({}),
      roomPanel,
      messageQueue: { reset: vi.fn() } as unknown as ReturnType<typeof useMessageQueue>,
      queueCursor: {
        reset: vi.fn(),
        resume: (eventId: number) => eventId,
        advance: vi.fn(),
      },
      timeline: ref(undefined),
      getLoadVersion: () => 1,
      getSignal: () => undefined,
      markTasksStale: vi.fn(),
      refreshRoomChannels: vi.fn().mockResolvedValue(undefined),
      loadChannelMetadata: vi.fn().mockResolvedValue(snapshot),
      clearUnavailableFilters: () => false,
      loadRoom: vi.fn().mockResolvedValue(true),
    });

    stream.start(roomsStore.snapshotKey(roomId, channelId), roomId, 1);
    await onPage({
      events: [{ eventId: 11, kind: "message", entityId: "msg-0003", messageId: "msg-0003" }],
      nextEventId: 11,
      hasMore: false,
      resyncRequired: false,
    });

    expect(fetchRoomMessageUpdates).toHaveBeenCalledOnce();
    const requestedIds = vi.mocked(fetchRoomMessageUpdates).mock.calls[0]?.[1] ?? [];
    expect(requestedIds).not.toContain("optimistic:pub-ws-merge");

    const finalMessages = roomsStore.snapshots[roomsStore.snapshotKey(roomId, channelId)]!.messages;
    expect(finalMessages.map((m) => m.id)).toEqual(["msg-0001", "msg-0002", "msg-0003"]);
  });

  it("coalesces burst WS pages arriving while an initial batch is in flight into a single follow-up update fetch", async () => {
    const roomsStore = useRoomsStore();
    const snapshot = roomFixture();
    const roomId = snapshot.room.id;
    const channelId = "channel-default";
    roomsStore.sync(snapshot, channelId);

    const roomPanel = useRoomPanel(
      () => roomsStore.snapshots[roomsStore.snapshotKey(roomId, channelId)]?.messages ?? [],
    );

    let onPage!: (page: RoomEventPage) => Promise<void>;
    vi.mocked(subscribeRoomEvents).mockImplementation((_room, _after, handler) => {
      onPage = handler;
      return vi.fn();
    });

    const msg3: RoomMessage = {
      ...snapshot.messages[1]!,
      id: "msg-0003",
      publicationId: "pub-3",
      seq: 3,
      content: "First frame",
    };
    const msg4: RoomMessage = {
      ...snapshot.messages[1]!,
      id: "msg-0004",
      publicationId: "pub-4",
      seq: 4,
      content: "Burst 1",
    };
    const msg5: RoomMessage = {
      ...snapshot.messages[1]!,
      id: "msg-0005",
      publicationId: "pub-5",
      seq: 5,
      content: "Burst 2",
    };

    let resolveFirst!: (messages: RoomMessage[]) => void;
    vi.mocked(fetchRoomMessageUpdates)
      .mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            resolveFirst = resolve;
          }),
      )
      .mockResolvedValueOnce([msg4, msg5]);

    const stream = useRoomEventStream({
      active: ref(true),
      locale: ref("zh-CN"),
      currentChannelId: ref(channelId),
      isArchivedChannel: computed(() => false),
      replyTo: ref(undefined),
      cancelReply: vi.fn(),
      filters: () => ({}),
      roomPanel,
      messageQueue: { reset: vi.fn() } as unknown as ReturnType<typeof useMessageQueue>,
      queueCursor: {
        reset: vi.fn(),
        resume: (eventId: number) => eventId,
        advance: vi.fn(),
      },
      timeline: ref(undefined),
      getLoadVersion: () => 1,
      getSignal: () => undefined,
      markTasksStale: vi.fn(),
      refreshRoomChannels: vi.fn().mockResolvedValue(undefined),
      loadChannelMetadata: vi.fn().mockResolvedValue(snapshot),
      clearUnavailableFilters: () => false,
      loadRoom: vi.fn().mockResolvedValue(true),
    });

    stream.start(roomsStore.snapshotKey(roomId, channelId), roomId, 1);

    const p1 = onPage({
      events: [{ eventId: 11, kind: "message", entityId: "msg-0003", messageId: "msg-0003" }],
      nextEventId: 11,
      hasMore: false,
      resyncRequired: false,
    });
    const p2 = onPage({
      events: [{ eventId: 12, kind: "message", entityId: "msg-0004", messageId: "msg-0004" }],
      nextEventId: 12,
      hasMore: false,
      resyncRequired: false,
    });
    const p3 = onPage({
      events: [{ eventId: 13, kind: "message", entityId: "msg-0005", messageId: "msg-0005" }],
      nextEventId: 13,
      hasMore: false,
      resyncRequired: false,
    });

    expect(fetchRoomMessageUpdates).toHaveBeenCalledTimes(1);
    resolveFirst([msg3]);
    await Promise.all([p1, p2, p3]);

    expect(fetchRoomMessageUpdates).toHaveBeenCalledTimes(2);
    expect(vi.mocked(fetchRoomMessageUpdates).mock.calls[1]?.[1].messageIds).toEqual([
      "msg-0004",
      "msg-0005",
    ]);
    expect(
      roomsStore.snapshots[roomsStore.snapshotKey(roomId, channelId)]!.messages.map((m) => m.id),
    ).toEqual(["msg-0001", "msg-0002", "msg-0003", "msg-0004", "msg-0005"]);
  });
});
