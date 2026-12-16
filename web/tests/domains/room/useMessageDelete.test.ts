import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { computed, ref } from "vue";

import { useMessageDelete } from "@/domains/room/useMessageDelete";
import { useRoomPanel } from "@/domains/room/useRoomPanel";
import type { useMessageQueue } from "@/domains/room/useMessageQueue";
import { ApiClientError } from "@/services/api";
import { deleteRoomMessage, type RoomMessage } from "@/services/roomApi";
import { resetSpeechPlaybackForTest, useSpeechPlayback } from "@/services/speechPlayback";
import { useRoomsStore } from "@/stores/rooms";
import { useToastsStore } from "@/stores/toasts";

import { roomFixture } from "../../fixtures/room";

vi.mock("@/services/roomApi", () => ({
  clearRoom: vi.fn(),
  createRoom: vi.fn(),
  deleteRoom: vi.fn(),
  deleteRoomMessage: vi.fn(),
  fetchRooms: vi.fn(),
  updateRoom: vi.fn(),
}));

class FakeUtterance {
  lang = "";
  onend: (() => void) | null = null;
  onerror: (() => void) | null = null;
  constructor(readonly text: string) {}
}

describe("useMessageDelete", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    setActivePinia(createPinia());
    resetSpeechPlaybackForTest();
  });

  afterEach(() => {
    resetSpeechPlaybackForTest();
    vi.unstubAllGlobals();
  });

  it("deletes a message, removes it locally, stops speech, clears reply, closes details, and refreshes queue", async () => {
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
    const toasts = useToastsStore();
    const snapshot = roomFixture();
    const targetMessage = snapshot.messages[0]!;
    const roomId = snapshot.room.id;
    const channelId = "channel-default";
    roomsStore.sync(snapshot, channelId);

    const speech = useSpeechPlayback();
    expect(speech.toggleMessageSpeech(targetMessage.id, targetMessage.content)).toBe(true);
    expect(speech.speakingMessageId.value).toBe(targetMessage.id);

    const roomPanel = useRoomPanel(
      () => roomsStore.snapshots[roomsStore.snapshotKey(roomId, channelId)]?.messages ?? [],
    );
    roomPanel.selectMessage(targetMessage);

    const replyTo = ref<RoomMessage | undefined>(targetMessage);
    const cancelReply = vi.fn(() => {
      replyTo.value = undefined;
    });
    const refreshQueue = vi.fn().mockResolvedValue(undefined);
    const messageQueue = {
      refresh: refreshQueue,
    } as unknown as ReturnType<typeof useMessageQueue>;

    let resolveDelete!: () => void;
    vi.mocked(deleteRoomMessage).mockImplementationOnce(
      () =>
        new Promise<void>((resolve) => {
          resolveDelete = resolve;
        }),
    );

    const flow = useMessageDelete({
      currentRoomId: ref(roomId),
      currentChannelId: ref(channelId),
      isArchivedChannel: computed(() => false),
      replyTo,
      cancelReply,
      roomPanel,
      messageQueue,
    });

    flow.open(targetMessage);
    expect(flow.target.value).toEqual(targetMessage);

    const pending = flow.confirm();
    expect(flow.deleting.value).toBe(true);
    // Cannot close while request is in flight
    flow.close();
    expect(flow.target.value).toEqual(targetMessage);

    resolveDelete();
    await expect(pending).resolves.toBe(true);

    expect(deleteRoomMessage).toHaveBeenCalledOnce();
    expect(deleteRoomMessage).toHaveBeenCalledWith(roomId, targetMessage.id, channelId);
    expect(flow.deleting.value).toBe(false);
    expect(flow.target.value).toBeUndefined();
    expect(flow.error.value).toBeNull();
    expect(
      roomsStore.snapshots[roomsStore.snapshotKey(roomId, channelId)]!.messages.map((m) => m.id),
    ).toEqual(["msg-0002"]);
    expect(speech.speakingMessageId.value).toBeNull();
    expect(cancel).toHaveBeenCalled();
    expect(cancelReply).toHaveBeenCalledOnce();
    expect(replyTo.value).toBeUndefined();
    expect(roomPanel.target.value).toBeUndefined();
    expect(refreshQueue).toHaveBeenCalledOnce();
    expect(toasts.items.at(-1)?.message).toEqual({ key: "notice.messageDeleted" });
  });

  it("keeps the dialog open and shows inline error when deletion fails (e.g. 404 message_not_found)", async () => {
    const roomsStore = useRoomsStore();
    const snapshot = roomFixture();
    const targetMessage = snapshot.messages[0]!;
    const roomId = snapshot.room.id;
    const channelId = "channel-default";
    roomsStore.sync(snapshot, channelId);

    const roomPanel = useRoomPanel(
      () => roomsStore.snapshots[roomsStore.snapshotKey(roomId, channelId)]?.messages ?? [],
    );
    roomPanel.selectMessage(targetMessage);
    const replyTo = ref<RoomMessage | undefined>(targetMessage);
    const cancelReply = vi.fn();
    const refreshQueue = vi.fn();

    vi.mocked(deleteRoomMessage).mockRejectedValueOnce(
      new ApiClientError("消息不存在", "http_error", {
        code: "message_not_found",
        status: 404,
        requestId: "req-404",
      }),
    );

    const flow = useMessageDelete({
      currentRoomId: ref(roomId),
      currentChannelId: ref(channelId),
      isArchivedChannel: computed(() => false),
      replyTo,
      cancelReply,
      roomPanel,
      messageQueue: { refresh: refreshQueue } as unknown as ReturnType<typeof useMessageQueue>,
    });

    flow.open(targetMessage);
    await expect(flow.confirm()).resolves.toBe(false);

    expect(flow.deleting.value).toBe(false);
    expect(flow.target.value).toEqual(targetMessage);
    expect(flow.error.value).toEqual({
      key: "errors.message_not_found",
      requestId: "req-404",
    });
    expect(
      roomsStore.snapshots[roomsStore.snapshotKey(roomId, channelId)]!.messages.map((m) => m.id),
    ).toEqual(["msg-0001", "msg-0002"]);
    expect(cancelReply).not.toHaveBeenCalled();
    expect(roomPanel.target.value).toEqual({ kind: "message", message: targetMessage });
    expect(refreshQueue).not.toHaveBeenCalled();
  });

  it("blocks opening in archived channels and clears state on reset", () => {
    const snapshot = roomFixture();
    const targetMessage = snapshot.messages[0]!;
    const archived = ref(true);
    const flow = useMessageDelete({
      currentRoomId: ref(snapshot.room.id),
      currentChannelId: ref("ch-arch"),
      isArchivedChannel: computed(() => archived.value),
      replyTo: ref(undefined),
      cancelReply: vi.fn(),
      roomPanel: useRoomPanel(() => []),
      messageQueue: { refresh: vi.fn() } as unknown as ReturnType<typeof useMessageQueue>,
    });

    flow.open(targetMessage);
    expect(flow.target.value).toBeUndefined();

    archived.value = false;
    flow.open(targetMessage);
    expect(flow.target.value).toEqual(targetMessage);
    flow.reset();
    expect(flow.target.value).toBeUndefined();
    expect(flow.error.value).toBeNull();
  });
});
