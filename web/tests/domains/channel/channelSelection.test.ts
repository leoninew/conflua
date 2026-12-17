import { describe, expect, it } from "vitest";

import type { JSONStorage } from "@/services/storage";
import {
  createChannelSelectionStorage,
  stepActiveChannelId,
} from "@/domains/channel/channelSelection";

function memoryStorage(): JSONStorage {
  const values = new Map<string, string>();
  return {
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => values.set(key, value),
    removeItem: (key) => void values.delete(key),
  };
}

describe("channel selection storage", () => {
  it("restores selections independently per room", () => {
    const storage = memoryStorage();
    const first = createChannelSelectionStorage(storage);
    first.save("room-a", "channel-api");
    first.save("room-b", "channel-design");

    const restored = createChannelSelectionStorage(storage);

    expect(restored.load("room-a")).toBe("channel-api");
    expect(restored.load("room-b")).toBe("channel-design");
    expect(restored.load("room-c")).toBeUndefined();
  });

  it("removes only the selected room's cached channel", () => {
    const storage = memoryStorage();
    const selection = createChannelSelectionStorage(storage);
    selection.save("room-a", "channel-api");
    selection.save("room-b", "channel-design");

    selection.remove("room-a");

    expect(selection.load("room-a")).toBeUndefined();
    expect(selection.load("room-b")).toBe("channel-design");
  });
});

describe("stepActiveChannelId", () => {
  it("returns undefined when fewer than two active channels exist or delta is zero", () => {
    expect(stepActiveChannelId([], undefined, 1)).toBeUndefined();
    expect(stepActiveChannelId([{ id: "c1", status: "active" }], "c1", 1)).toBeUndefined();
    expect(
      stepActiveChannelId(
        [
          { id: "c1", status: "active" },
          { id: "c2", status: "archived", archivedAt: "2026-12-17T00:00:00Z" },
        ],
        "c2",
        1,
      ),
    ).toBeUndefined();
    expect(
      stepActiveChannelId(
        [
          { id: "c1", status: "active" },
          { id: "c2", status: "active" },
        ],
        "c1",
        0,
      ),
    ).toBeUndefined();
  });

  it("cycles forward and backward across active channels while skipping archived ones", () => {
    const channels = [
      { id: "c-default", status: "active" as const },
      { id: "c-dev", status: "active" as const },
      { id: "c-archived", status: "archived" as const, archivedAt: "2026-12-17T00:00:00Z" },
      { id: "c-ops", status: "active" as const },
    ];

    expect(stepActiveChannelId(channels, "c-default", 1)).toBe("c-dev");
    expect(stepActiveChannelId(channels, "c-dev", 1)).toBe("c-ops");
    expect(stepActiveChannelId(channels, "c-ops", 1)).toBe("c-default");

    expect(stepActiveChannelId(channels, "c-default", -1)).toBe("c-ops");
    expect(stepActiveChannelId(channels, "c-ops", -1)).toBe("c-dev");
    expect(stepActiveChannelId(channels, "c-dev", -1)).toBe("c-default");
  });

  it("jumps from an archived or unknown channel to the first or last active channel", () => {
    const channels = [
      { id: "c-default", status: "active" as const },
      { id: "c-dev", status: "active" as const },
      { id: "c-ops", status: "active" as const },
      { id: "c-old", status: "archived" as const },
    ];

    expect(stepActiveChannelId(channels, "c-old", 1)).toBe("c-default");
    expect(stepActiveChannelId(channels, "c-old", -1)).toBe("c-ops");
    expect(stepActiveChannelId(channels, undefined, 1)).toBe("c-default");
    expect(stepActiveChannelId(channels, undefined, -1)).toBe("c-ops");
  });
});
