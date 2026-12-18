import { createPinia, setActivePinia } from "pinia";
import { computed, effectScope } from "vue";
import type { EffectScope } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { useRoomCrud } from "@/domains/room/useRoomCrud";
import { appCacheKey } from "@/services/cacheKeys";
import { fetchUiOrder, updateUiOrder } from "@/services/uiOrderApi";
import { useRoomsStore } from "@/stores/rooms";
import { useUiOrderStore } from "@/stores/uiOrder";
import { roomFixture } from "../../fixtures/room";

vi.mock("vue-router", () => ({
  useRouter: () => ({
    push: vi.fn(),
    replace: vi.fn(),
  }),
}));

vi.mock("@/services/uiOrderApi", () => ({
  fetchUiOrder: vi.fn(),
  updateUiOrder: vi.fn(),
}));

describe("useRoomCrud server-backed order", () => {
  let scope: EffectScope;

  beforeEach(() => {
    vi.resetAllMocks();
    vi.mocked(fetchUiOrder).mockResolvedValue({
      version: 1,
      rooms: [],
      channels: {},
      memberTrees: {},
    });
    vi.mocked(updateUiOrder).mockImplementation(async (patch) => ({
      version: 1,
      rooms: patch.rooms ?? [],
      channels: {},
      memberTrees: {},
    }));
    const localValues = new Map<string, string>([
      [appCacheKey("rooms-order"), JSON.stringify(["r3", "r2", "r1"])],
    ]);
    vi.stubGlobal("window", {
      localStorage: {
        getItem: (key: string) => localValues.get(key) ?? null,
        setItem: (key: string, value: string) => void localValues.set(key, value),
        removeItem: (key: string) => void localValues.delete(key),
      },
    });
    setActivePinia(createPinia());
    scope = effectScope();
  });

  afterEach(() => {
    scope.stop();
    vi.unstubAllGlobals();
  });

  it("applies server room order, ignores stale/localStorage IDs, appends new rooms, and saves reorder", async () => {
    const roomsStore = useRoomsStore();
    const uiOrderStore = useUiOrderStore();
    const base = roomFixture().room;
    roomsStore.rooms = [
      { ...base, id: "r1", name: "Alpha" },
      { ...base, id: "r2", name: "Beta" },
      { ...base, id: "r3", name: "Gamma" },
    ];

    const crud = scope.run(() =>
      useRoomCrud({
        activeRoomId: computed(() => "r1"),
      }),
    )!;

    // Does not read or auto-migrate localStorage rooms-order
    expect(crud.rooms.value.map((room) => room.id)).toEqual(["r1", "r2", "r3"]);

    // Applies server order while ignoring deleted IDs and appending new rooms
    uiOrderStore.rooms = ["r2", "deleted-room", "r1"];
    expect(crud.rooms.value.map((room) => room.id)).toEqual(["r2", "r1", "r3"]);

    // Keyboard/drag reorder persists via PATCH /api/ui-order
    crud.moveRoom("r3", -1);
    await uiOrderStore.flush();
    expect(crud.rooms.value.map((room) => room.id)).toEqual(["r2", "r3", "r1"]);
    expect(updateUiOrder).toHaveBeenCalledWith({ rooms: ["r2", "r3", "r1"] });
  });
});
