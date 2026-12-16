import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  loadRoomEventUpdates,
  queueChangedSince,
  tasksChanged,
} from "@/domains/room/roomEventUpdates";
import { fetchRoomActivity, fetchRoomMessageUpdates, fetchRoomMetadata } from "@/services/roomApi";
import type { RoomEvent } from "@/services/roomApi";
import { roomFixture } from "../../fixtures/room";

vi.mock("@/services/roomApi", () => ({
  fetchRoomActivity: vi.fn(),
  fetchRoomMessageUpdates: vi.fn(),
  fetchRoomMetadata: vi.fn(),
}));

describe("event update queries", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    vi.mocked(fetchRoomActivity).mockResolvedValue(roomFixture());
    vi.mocked(fetchRoomMetadata).mockResolvedValue(roomFixture());
    vi.mocked(fetchRoomMessageUpdates).mockResolvedValue([]);
  });

  it("batches changed IDs with current filters and retains only changed visible or detail messages", async () => {
    const events: RoomEvent[] = [
      { eventId: 11, kind: "message", entityId: "new", messageId: "new" },
      { eventId: 12, kind: "delivery", entityId: "delivery", messageId: "new" },
      { eventId: 13, kind: "delivery", entityId: "delivery2", messageId: "detail" },
    ];
    const query = { memberId: "worker", keyword: "needle", beforeSeq: 5 };
    const signal = new AbortController().signal;
    await loadRoomEventUpdates(
      "room",
      "channel",
      events,
      query,
      new Set(["detail", "old"]),
      signal,
    );
    expect(fetchRoomMessageUpdates).toHaveBeenCalledOnce();
    expect(queueChangedSince(events, 10)).toBe(true);
    expect(fetchRoomMessageUpdates).toHaveBeenCalledWith(
      "room",
      {
        messageIds: ["new", "detail"],
        retainedIds: ["detail"],
        memberId: "worker",
        keyword: "needle",
      },
      signal,
      "channel",
    );
    expect(fetchRoomActivity).toHaveBeenCalledOnce();
    expect(fetchRoomActivity).toHaveBeenCalledWith("room", signal, "channel");
    expect(fetchRoomMetadata).not.toHaveBeenCalled();
  });

  it.each([
    ["task", false],
    ["room", false],
    ["member", false],
    ["session", false],
    ["message", false],
    ["message_deleted", true],
    ["clear", true],
  ] as const)("marks queue changes for %s: %s", (kind, expected) => {
    const events = [{ eventId: 11, kind, entityId: "entity", messageId: null }];
    expect(queueChangedSince(events, 10)).toBe(expected);
    expect(queueChangedSince(events, 11)).toBe(false);
  });

  it("refreshes the task panel independently of message and activity queries", async () => {
    const events: RoomEvent[] = [
      { eventId: 12, kind: "task", entityId: "channel", messageId: null },
    ];
    expect(tasksChanged(events)).toBe(true);
    expect(tasksChanged([{ ...events[0], kind: "clear" }])).toBe(false);
    await loadRoomEventUpdates("room", "channel", events, {}, new Set());
    expect(fetchRoomActivity).not.toHaveBeenCalled();
    expect(fetchRoomMessageUpdates).not.toHaveBeenCalled();
    expect(fetchRoomMetadata).not.toHaveBeenCalled();
  });

  it("loads resources for member changes without issuing an empty message query", async () => {
    await loadRoomEventUpdates(
      "room",
      "channel",
      [{ eventId: 11, kind: "member", entityId: "worker", messageId: null }],
      {},
      new Set(),
    );
    expect(fetchRoomMetadata).toHaveBeenCalledOnce();
    expect(fetchRoomMetadata).toHaveBeenCalledWith("room", undefined, "channel");
    expect(fetchRoomActivity).not.toHaveBeenCalled();
    expect(fetchRoomMessageUpdates).not.toHaveBeenCalled();
  });

  it("skips metadata and activity fetches when known versions already cover the events", async () => {
    const result = await loadRoomEventUpdates(
      "room",
      "channel",
      [{ eventId: 12, kind: "room", entityId: "room", messageId: null }],
      {},
      new Set(),
      undefined,
      { metadataEventId: 12, activityEventId: 12 },
    );
    expect(result).toEqual({ state: undefined, messages: [], deletedMessageIds: [] });
    expect(fetchRoomMetadata).not.toHaveBeenCalled();
    expect(fetchRoomActivity).not.toHaveBeenCalled();
    expect(fetchRoomMessageUpdates).not.toHaveBeenCalled();
  });

  it("fetches only activity when resource events are already synced but a newer message arrives", async () => {
    const fetchMetadata = vi.fn();
    await loadRoomEventUpdates(
      "room",
      "channel",
      [
        { eventId: 12, kind: "room", entityId: "room", messageId: null },
        { eventId: 13, kind: "message", entityId: "msg1", messageId: "msg1" },
      ],
      {},
      new Set(),
      undefined,
      { metadataEventId: 12, activityEventId: 12, fetchMetadata },
    );
    expect(fetchMetadata).not.toHaveBeenCalled();
    expect(fetchRoomMetadata).not.toHaveBeenCalled();
    expect(fetchRoomActivity).toHaveBeenCalledOnce();
    expect(fetchRoomMessageUpdates).toHaveBeenCalledOnce();
  });

  it("extracts deletedMessageIds, excludes them from message update queries, and still refreshes activity", async () => {
    const events: RoomEvent[] = [
      { eventId: 11, kind: "message", entityId: "msg-removed", messageId: "msg-removed" },
      { eventId: 12, kind: "message_deleted", entityId: "msg-removed", messageId: "msg-removed" },
      { eventId: 13, kind: "message_deleted", entityId: "msg-fallback", messageId: null },
      { eventId: 14, kind: "message", entityId: "msg-live", messageId: "msg-live" },
    ];
    const result = await loadRoomEventUpdates(
      "room",
      "channel",
      events,
      {},
      new Set(["msg-removed", "msg-live"]),
    );

    expect(result.deletedMessageIds).toEqual(["msg-removed", "msg-fallback"]);
    expect(fetchRoomActivity).toHaveBeenCalledOnce();
    expect(fetchRoomMessageUpdates).toHaveBeenCalledOnce();
    expect(fetchRoomMessageUpdates).toHaveBeenCalledWith(
      "room",
      {
        messageIds: ["msg-live"],
        retainedIds: ["msg-live"],
        memberId: undefined,
        keyword: undefined,
      },
      undefined,
      "channel",
    );
  });

  it("skips fetchRoomMessageUpdates when batch contains only message_deleted events", async () => {
    const result = await loadRoomEventUpdates(
      "room",
      "channel",
      [{ eventId: 20, kind: "message_deleted", entityId: "msg-1", messageId: "msg-1" }],
      {},
      new Set(["msg-1"]),
    );

    expect(result.deletedMessageIds).toEqual(["msg-1"]);
    expect(result.messages).toEqual([]);
    expect(fetchRoomMessageUpdates).not.toHaveBeenCalled();
    expect(fetchRoomActivity).toHaveBeenCalledOnce();
  });

  it("propagates a failed batch so the caller does not advance its event cursor", async () => {
    vi.mocked(fetchRoomMessageUpdates).mockRejectedValue(new Error("unavailable"));
    await expect(
      loadRoomEventUpdates(
        "room",
        "channel",
        [{ eventId: 11, kind: "message", entityId: "new", messageId: "new" }],
        {},
        new Set(),
      ),
    ).rejects.toThrow("unavailable");
  });
});
