import { describe, expect, it, vi } from "vitest";

import { createRoomMetadataLoader } from "@/domains/room/roomMetadataLoader";
import type { RoomMetadata } from "@/services/roomApi";

import { roomFixture } from "../../fixtures/room";

function metadataFixture(eventId: number): RoomMetadata {
  const { room, groups, members, sessions, summary } = roomFixture();
  return { room, groups, members, sessions, summary, eventId };
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

describe("roomMetadataLoader", () => {
  it("shares an in-flight event-triggered room metadata fetch with post-mutation reload", async () => {
    const request = deferred<RoomMetadata>();
    const fetchMetadata = vi.fn(() => request.promise);
    const loader = createRoomMetadataLoader(fetchMetadata);

    const mutation = loader.beginMutation("room-1", "channel-1");
    const controller = new AbortController();
    const fromEvent = loader.load("room-1", "channel-1", {
      signal: controller.signal,
      fromRoomEvent: true,
    });
    const afterMutation = loader.loadPostMutation("room-1", "channel-1", mutation);

    expect(fetchMetadata).toHaveBeenCalledTimes(1);

    const payload = metadataFixture(42);
    request.resolve(payload);

    await expect(fromEvent).resolves.toBe(payload);
    await expect(afterMutation).resolves.toBe(payload);
  });

  it("reuses room metadata already resolved from a post-mutation room event", async () => {
    const payload = metadataFixture(55);
    const fetchMetadata = vi.fn(async () => payload);
    const loader = createRoomMetadataLoader(fetchMetadata);

    const mutation = loader.beginMutation("room-1", "channel-1");
    await expect(
      loader.load("room-1", "channel-1", {
        signal: new AbortController().signal,
        fromRoomEvent: true,
      }),
    ).resolves.toBe(payload);

    await expect(loader.loadPostMutation("room-1", "channel-1", mutation)).resolves.toBe(payload);
    expect(fetchMetadata).toHaveBeenCalledTimes(1);
  });

  it("does not abort shared fetches when an event signal aborts", async () => {
    const request = deferred<RoomMetadata>();
    const fetchMetadata = vi.fn(() => request.promise);
    const loader = createRoomMetadataLoader(fetchMetadata);

    const mutation = loader.beginMutation("room-1", "channel-1");
    const controller = new AbortController();
    const fromEvent = loader.load("room-1", "channel-1", {
      signal: controller.signal,
      fromRoomEvent: true,
    });
    const afterMutation = loader.loadPostMutation("room-1", "channel-1", mutation);

    controller.abort();
    await expect(fromEvent).rejects.toMatchObject({ name: "AbortError" });

    const payload = metadataFixture(60);
    request.resolve(payload);
    await expect(afterMutation).resolves.toBe(payload);
    expect(fetchMetadata).toHaveBeenCalledTimes(1);
  });

  it("does not reuse a pre-mutation in-flight or non-room-event fetch after a mutation", async () => {
    const stale = deferred<RoomMetadata>();
    const sessionFetch = deferred<RoomMetadata>();
    const fresh = metadataFixture(70);
    const fetchMetadata = vi
      .fn()
      .mockReturnValueOnce(stale.promise)
      .mockReturnValueOnce(sessionFetch.promise)
      .mockResolvedValueOnce(fresh);
    const loader = createRoomMetadataLoader(fetchMetadata);

    const preMutation = loader.load("room-1", "channel-1");
    const mutation = loader.beginMutation("room-1", "channel-1");
    const sessionTriggered = loader.load("room-1", "channel-1", {
      signal: new AbortController().signal,
      fromRoomEvent: false,
    });
    const afterMutation = loader.loadPostMutation("room-1", "channel-1", mutation);

    expect(fetchMetadata).toHaveBeenCalledTimes(3);
    stale.resolve(metadataFixture(68));
    sessionFetch.resolve(metadataFixture(69));

    await expect(preMutation).resolves.toMatchObject({ eventId: 68 });
    await expect(sessionTriggered).resolves.toMatchObject({ eventId: 69 });
    await expect(afterMutation).resolves.toBe(fresh);
  });
});
