import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { computed, ref } from "vue";

import { useRoomEventStream } from "@/domains/room/useRoomEventStream";
import { useRoomPanel } from "@/domains/room/useRoomPanel";
import type { useMessageQueue } from "@/domains/room/useMessageQueue";
import { fetchRoomActivity, fetchRoomMessageUpdates, fetchRoomMetadata } from "@/services/roomApi";
import type { RoomEventPage, RoomMessage } from "@/services/roomApi";
import { subscribeRoomEvents } from "@/services/roomEvents";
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
  fetchRoomActivity: vi.fn(),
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
    vi.mocked(fetchRoomActivity).mockResolvedValue({
      summary: { ...snapshot.summary, totalMessages: 1 },
      eventId: 11,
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
