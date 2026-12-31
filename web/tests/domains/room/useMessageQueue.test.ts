import { beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope, nextTick, ref } from "vue";

import { useMessageQueue } from "@/domains/room/useMessageQueue";
import { deleteQueueMessage, fetchMessageQueue } from "@/services/roomApi";
import type { MessageQueuePage, MessageQueueScope } from "@/services/roomApi";

import { roomFixture } from "../../fixtures/room";

vi.mock("@/services/roomApi", () => ({
  deleteQueueMessage: vi.fn(),
  fetchMessageQueue: vi.fn(),
}));
const fetchQueue = vi.mocked(fetchMessageQueue);
const deleteMessage = vi.mocked(deleteQueueMessage);

function page(overrides: Partial<MessageQueuePage> = {}): MessageQueuePage {
  return {
    messages: [...roomFixture().messages].reverse(),
    totalMessages: 2,
    hasMore: false,
    nextBeforeSeq: null,
    ...overrides,
  };
}

describe("message queue", () => {
  beforeEach(() => vi.resetAllMocks());

  it("keeps a pending queue page when a timeline search replaces the snapshot", async () => {
    const effects = effectScope();
    const queue = useMessageQueue(
      () => "room",
      () => ({}),
      () => "channel",
    );
    const cursor = effects.run(queue.followEvents)!;
    const snapshot = roomFixture();
    const older = snapshot.messages[0];
    const firstPage = Array.from({ length: 50 }, (_, index) => ({
      ...older,
      id: `item-${index}`,
      seq: 51 - index,
    }));
    try {
      fetchQueue.mockResolvedValueOnce(
        page({ messages: firstPage, hasMore: true, nextBeforeSeq: 2 }),
      );
      cursor.resume(snapshot.eventId);
      await nextTick();
      expect(fetchQueue).toHaveBeenCalledOnce();
      let finishPage!: (result: MessageQueuePage) => void;
      fetchQueue.mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            finishPage = resolve;
          }),
      );
      const more = queue.loadMore();
      const filteredSnapshot = { ...snapshot, messages: [older] };
      cursor.resume(filteredSnapshot.eventId);
      await nextTick();
      expect(fetchQueue).toHaveBeenCalledTimes(2);
      expect(fetchQueue.mock.calls[1][2]?.aborted).toBe(false);
      finishPage(page({ messages: [older] }));
      await more;
      expect(queue.messages.value).toEqual([...firstPage, older]);
    } finally {
      effects.stop();
    }
  });

  it("catches up queue events across a search and reloads once on full resync", async () => {
    const effects = effectScope();
    const queue = useMessageQueue(
      () => "room",
      () => ({}),
      () => "channel",
    );
    const cursor = effects.run(queue.followEvents)!;
    fetchQueue.mockResolvedValue(page());
    try {
      cursor.resume(10);
      await nextTick();
      expect(cursor.resume(13)).toBe(10);
      const batch = {
        nextEventId: 13,
        hasMore: false,
        resyncRequired: false,
        events: [
          { eventId: 12, kind: "delivery" as const, entityId: "first", messageId: "message" },
          { eventId: 13, kind: "delivery" as const, entityId: "second", messageId: "message" },
        ],
      };
      cursor.advance(batch);
      await nextTick();
      cursor.advance(batch);
      await nextTick();
      expect(fetchQueue).toHaveBeenCalledTimes(2);
      cursor.reset();
      cursor.resume(13);
      await nextTick();
      expect(fetchQueue).toHaveBeenCalledTimes(3);
    } finally {
      effects.stop();
    }
  });

  it("loads the newest room queue messages and appends an older page", async () => {
    const sample = roomFixture().messages[0];
    const first = Array.from({ length: 50 }, (_, index) => ({
      ...sample,
      id: `msg-${51 - index}`,
      seq: 51 - index,
    }));
    const second = { ...sample, id: "msg-1", seq: 1 };
    fetchQueue.mockResolvedValueOnce(
      page({ messages: first, totalMessages: 51, hasMore: true, nextBeforeSeq: 2 }),
    );
    const queue = useMessageQueue(
      () => "room/one",
      () => ({}),
      () => "channel-default",
    );
    await queue.refresh();
    expect(queue.messages.value).toEqual(first);
    fetchQueue.mockResolvedValueOnce(page({ messages: [second], totalMessages: 51 }));
    await queue.loadMore();
    expect(fetchQueue).toHaveBeenLastCalledWith(
      "room/one",
      { beforeSeq: 2, limit: 50 },
      expect.any(AbortSignal),
      "channel-default",
    );
    expect(queue.messages.value).toEqual([...first, second]);
    expect(queue.hasMore.value).toBe(false);
  });

  it("refreshes completed messages out of the list and keeps previous content on failure", async () => {
    fetchQueue.mockResolvedValueOnce(page());
    const queue = useMessageQueue(
      () => "room",
      () => ({}),
      () => "channel-default",
    );
    await queue.refresh();
    fetchQueue.mockRejectedValueOnce(new Error("offline"));
    await queue.refresh();
    expect(queue.messages.value).toEqual([...roomFixture().messages].reverse());
    expect(queue.error.value).toBeTruthy();
    fetchQueue.mockResolvedValueOnce(page({ messages: [], totalMessages: 0 }));
    await queue.refresh();
    expect(queue.messages.value).toEqual([]);
    expect(queue.error.value).toBeNull();
  });

  it("retains the expanded list capacity when refreshing", async () => {
    const sample = roomFixture().messages[0];
    const messages = Array.from({ length: 70 }, (_, index) => ({
      ...sample,
      id: `msg-${70 - index}`,
      seq: 70 - index,
    }));
    fetchQueue.mockResolvedValueOnce(
      page({
        messages: messages.slice(0, 50),
        totalMessages: 70,
        hasMore: true,
        nextBeforeSeq: 21,
      }),
    );
    const queue = useMessageQueue(
      () => "room",
      () => ({}),
      () => "channel-default",
    );
    await queue.refresh();
    fetchQueue.mockResolvedValueOnce(page({ messages: messages.slice(50), totalMessages: 70 }));
    await queue.loadMore();
    fetchQueue.mockResolvedValueOnce(page({ messages, totalMessages: 70 }));
    await queue.refresh();
    expect(fetchQueue).toHaveBeenLastCalledWith(
      "room",
      { beforeSeq: undefined, limit: 70 },
      expect.any(AbortSignal),
      "channel-default",
    );
    expect(queue.messages.value).toHaveLength(70);
  });

  it("keeps the detail scope while paging and resets it when the detail changes", async () => {
    let scope: MessageQueueScope = { memberId: "frontend-worker" };
    const sample = roomFixture().messages[0];
    const first = Array.from({ length: 50 }, (_, index) => ({
      ...sample,
      id: `msg-${51 - index}`,
      seq: 51 - index,
    }));
    const queue = useMessageQueue(
      () => "room",
      () => scope,
      () => "channel-default",
    );
    fetchQueue.mockResolvedValueOnce(
      page({ messages: first, totalMessages: 51, hasMore: true, nextBeforeSeq: 2 }),
    );
    await queue.refresh();
    fetchQueue.mockResolvedValueOnce(page({ messages: [sample] }));
    await queue.loadMore();
    expect(fetchQueue).toHaveBeenLastCalledWith(
      "room",
      { memberId: "frontend-worker", beforeSeq: 2, limit: 50 },
      expect.any(AbortSignal),
      "channel-default",
    );
    scope = { memberId: "test-worker" };
    queue.reset();
    expect(queue.messages.value).toEqual([]);
    fetchQueue.mockResolvedValueOnce(page());
    await queue.refresh();
    expect(fetchQueue).toHaveBeenLastCalledWith(
      "room",
      { memberId: "test-worker", beforeSeq: undefined, limit: 50 },
      expect.any(AbortSignal),
      "channel-default",
    );
    scope = {};
    queue.reset();
    fetchQueue.mockResolvedValueOnce(page());
    await queue.refresh();
    expect(fetchQueue).toHaveBeenLastCalledWith(
      "room",
      { beforeSeq: undefined, limit: 50 },
      expect.any(AbortSignal),
      "channel-default",
    );
  });

  it("removes one message and reloads the current scope without clearing other pages", async () => {
    const sample = roomFixture().messages[0];
    const first = Array.from({ length: 50 }, (_, index) => ({
      ...sample,
      id: `msg-${125 - index}`,
      seq: 125 - index,
    }));
    fetchQueue.mockResolvedValueOnce(
      page({ messages: first, totalMessages: 125, hasMore: true, nextBeforeSeq: 76 }),
    );
    const queue = useMessageQueue(
      () => "room",
      () => ({ memberId: "frontend-worker" }),
      () => "channel-default",
    );
    await queue.refresh();
    deleteMessage.mockResolvedValueOnce({ removedMessages: 1 });
    const remaining = [...first.slice(1), { ...sample, id: "msg-75", seq: 75 }];
    fetchQueue.mockResolvedValueOnce(
      page({ messages: remaining, totalMessages: 124, hasMore: true, nextBeforeSeq: 75 }),
    );
    const removing = queue.remove(first[0].id);
    expect(queue.removingId.value).toBe(first[0].id);
    await removing;
    expect(deleteMessage).toHaveBeenCalledOnce();
    expect(deleteMessage).toHaveBeenLastCalledWith("room", first[0].id, "channel-default");
    expect(fetchQueue).toHaveBeenLastCalledWith(
      "room",
      { memberId: "frontend-worker", beforeSeq: undefined, limit: 50 },
      expect.any(AbortSignal),
      "channel-default",
    );
    expect(queue.messages.value).toEqual(remaining);
    expect(queue.hasMore.value).toBe(true);
    expect(queue.removingId.value).toBeNull();
    expect(queue.removeError.value).toBeNull();
  });

  it("keeps the list and reports a deletion failure without retrying the mutation", async () => {
    fetchQueue.mockResolvedValueOnce(page());
    const queue = useMessageQueue(
      () => "room",
      () => ({}),
      () => "channel-default",
    );
    await queue.refresh();
    deleteMessage.mockRejectedValueOnce(new Error("offline"));
    const messageId = queue.messages.value[0].id;
    await queue.remove(messageId);
    expect(queue.messages.value).toEqual(page().messages);
    expect(queue.removeError.value).toEqual({ key: "errors.queueRemove" });
    expect(queue.removingId.value).toBeNull();
    expect(deleteMessage).toHaveBeenCalledOnce();
    expect(deleteMessage).toHaveBeenLastCalledWith("room", messageId, "channel-default");
    expect(fetchQueue).toHaveBeenCalledOnce();
  });

  it("does not read or remove queue messages without a selected channel", async () => {
    const queue = useMessageQueue(
      () => "room",
      () => ({}),
      () => undefined,
    );
    await queue.refresh();
    await queue.remove("message");
    expect(fetchQueue).not.toHaveBeenCalled();
    expect(deleteMessage).not.toHaveBeenCalled();
  });

  it("defers queue refreshes while disabled and reloads when visible again if dirty", async () => {
    const effects = effectScope();
    const enabled = ref(false);
    const queue = useMessageQueue(
      () => "room",
      () => ({}),
      () => "channel",
      () => enabled.value,
    );
    const cursor = effects.run(queue.followEvents)!;
    fetchQueue.mockResolvedValue(page());
    try {
      cursor.resume(10);
      await nextTick();
      expect(fetchQueue).not.toHaveBeenCalled();

      cursor.advance({
        nextEventId: 11,
        hasMore: false,
        resyncRequired: false,
        events: [{ eventId: 11, kind: "delivery", entityId: "d1", messageId: "m1" }],
      });
      await nextTick();
      expect(fetchQueue).not.toHaveBeenCalled();

      enabled.value = true;
      await nextTick();
      expect(fetchQueue).toHaveBeenCalledTimes(1);

      // Hiding and re-showing without new queue events avoids redundant requests
      enabled.value = false;
      await nextTick();
      enabled.value = true;
      await nextTick();
      expect(fetchQueue).toHaveBeenCalledTimes(1);

      // A delivery event while hidden marks dirty and triggers refresh upon becoming visible
      enabled.value = false;
      await nextTick();
      cursor.advance({
        nextEventId: 12,
        hasMore: false,
        resyncRequired: false,
        events: [{ eventId: 12, kind: "delivery", entityId: "d2", messageId: "m2" }],
      });
      await nextTick();
      expect(fetchQueue).toHaveBeenCalledTimes(1);

      enabled.value = true;
      await nextTick();
      expect(fetchQueue).toHaveBeenCalledTimes(2);
    } finally {
      effects.stop();
    }
  });

  it("throttles rapid event-driven queue refreshes within a 250ms window", async () => {
    vi.useFakeTimers();
    const effects = effectScope();
    const queue = useMessageQueue(
      () => "room",
      () => ({}),
      () => "channel",
    );
    const cursor = effects.run(queue.followEvents)!;
    fetchQueue.mockResolvedValue(page());
    try {
      cursor.resume(10);
      await nextTick();
      expect(fetchQueue).toHaveBeenCalledTimes(1);

      // Advance past initial cooldown so first event-driven delivery triggers leading refresh
      vi.advanceTimersByTime(300);
      cursor.advance({
        nextEventId: 11,
        hasMore: false,
        resyncRequired: false,
        events: [{ eventId: 11, kind: "delivery", entityId: "d1", messageId: "m1" }],
      });
      await nextTick();
      expect(fetchQueue).toHaveBeenCalledTimes(2);

      // Burst of delivery events within 250ms coalesces into a single trailing refresh
      vi.advanceTimersByTime(50);
      cursor.advance({
        nextEventId: 12,
        hasMore: false,
        resyncRequired: false,
        events: [{ eventId: 12, kind: "delivery", entityId: "d2", messageId: "m2" }],
      });
      await nextTick();
      vi.advanceTimersByTime(50);
      cursor.advance({
        nextEventId: 13,
        hasMore: false,
        resyncRequired: false,
        events: [{ eventId: 13, kind: "delivery", entityId: "d3", messageId: "m3" }],
      });
      await nextTick();
      expect(fetchQueue).toHaveBeenCalledTimes(2);

      await vi.advanceTimersByTimeAsync(150);
      expect(fetchQueue).toHaveBeenCalledTimes(3);
    } finally {
      effects.stop();
      vi.useRealTimers();
    }
  });
});
