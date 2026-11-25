import { effectScope, ref } from "vue";
import type { EffectScope } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { orderResourceIds } from "@/domains/room/orderResourceIds";
import { useRoomResourceOrder } from "@/domains/room/useRoomResourceOrder";
import type * as storage from "@/services/storage";
import { roomFixture } from "../../fixtures/room";
import { channelCacheKey } from "@/services/cacheKeys";

const saved = vi.hoisted(() => new Map<string, string>());
vi.mock("@/services/storage", async (importOriginal) => ({
  ...(await importOriginal<typeof storage>()),
  browserStorage: () => ({
    getItem: (key: string) => saved.get(key) ?? null,
    setItem: (key: string, value: string) => saved.set(key, value),
    removeItem: (key: string) => saved.delete(key),
  }),
}));

describe("room resource order", () => {
  let scope: EffectScope;
  beforeEach(() => {
    saved.clear();
    scope = effectScope();
  });
  afterEach(() => scope.stop());

  it("shares drag and keyboard order with composer and detail lists, retaining history", () => {
    const snapshot = ref(roomFixture());
    snapshot.value.members[1].deletedAt = "2026-11-15T00:00:00Z";
    const order = scope.run(() =>
      useRoomResourceOrder(
        () => snapshot.value,
        () => "default",
      ),
    )!;

    order.moveMember("test-worker", -1);
    expect(order.activeAgents.value.map((member) => member.id)).toEqual([
      "test-worker",
      "frontend-worker",
    ]);
    expect(order.members.value.map((member) => member.id)).toEqual([
      "user",
      "test-worker",
      "frontend-worker",
      "backend-worker",
    ]);

    order.activeAgents.value = order.activeAgents.value.toReversed();
    expect(order.members.value[1].id).toBe("frontend-worker");
    expect(snapshot.value.members[0].id).toBe("frontend-worker");
  });

  it("restores saved room and channel orders without leaking changes between channels", () => {
    saved.set(channelCacheKey("conflua", "channel-a", "members-order"), '["backend-worker"]');
    const channel = ref("channel-a");
    const snapshot = roomFixture();
    const order = scope.run(() =>
      useRoomResourceOrder(
        () => snapshot,
        () => channel.value,
      ),
    )!;
    expect(order.activeAgents.value[0].id).toBe("backend-worker");
    channel.value = "channel-b";
    expect(order.activeAgents.value[0].id).toBe("frontend-worker");
    channel.value = "channel-a";
    expect(order.activeAgents.value[0].id).toBe("backend-worker");
  });

  it("orders referenced subsets by panel order and retains unknown historical IDs at the end", () => {
    const ids = ["missing-a", "first", "second", "missing-b"];
    expect(orderResourceIds(ids, [{ id: "second" }, { id: "first" }])).toEqual([
      "second",
      "first",
      "missing-a",
      "missing-b",
    ]);
    expect(ids).toEqual(["missing-a", "first", "second", "missing-b"]);
  });
});
