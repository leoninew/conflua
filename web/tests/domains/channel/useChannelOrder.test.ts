import { createPinia, setActivePinia } from "pinia";
import { effectScope, ref } from "vue";
import type { EffectScope } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { useChannelOrder } from "@/domains/channel/useChannelOrder";
import type { Channel } from "@/services/channelApi";
import { fetchUiOrder, updateUiOrder } from "@/services/uiOrderApi";
import { useUiOrderStore } from "@/stores/uiOrder";

vi.mock("@/services/uiOrderApi", () => ({
  fetchUiOrder: vi.fn(),
  updateUiOrder: vi.fn(),
}));

const DEFAULT_CHANNEL_ID = "0000000000123";

function channel(id: string): Channel {
  return {
    id,
    roomId: "room",
    name: id,
    description: "",
    workingPath: "D:/work/conflua",
    isDefault: id === DEFAULT_CHANNEL_ID,
    status: "active",
    workspaceKind: "existing",
    createdAt: null,
  };
}

describe("channel order", () => {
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
      channels: Object.fromEntries(
        Object.entries(patch.channels ?? {}).filter(([, value]) => Array.isArray(value)),
      ) as Record<string, string[]>,
      memberTrees: {},
    }));
    setActivePinia(createPinia());
    scope = effectScope();
  });

  afterEach(() => scope.stop());

  it("pins the default channel, ignores stale IDs, appends new channels, and persists to server ui-order", async () => {
    const uiOrder = useUiOrderStore();
    uiOrder.channels = { room: ["second", "deleted-channel", DEFAULT_CHANNEL_ID, "first"] };
    const channels = ref([
      channel("first"),
      channel(DEFAULT_CHANNEL_ID),
      channel("second"),
      channel("third-new"),
    ]);
    const order = scope.run(() =>
      useChannelOrder(
        () => "room",
        () => channels.value,
      ),
    )!;

    expect(order.defaultChannel.value?.id).toBe(DEFAULT_CHANNEL_ID);
    expect(order.sortableChannels.value.map((item) => item.id)).toEqual([
      "second",
      "first",
      "third-new",
    ]);
    expect(order.availableChannels.value.map((item) => item.id)).toEqual([
      DEFAULT_CHANNEL_ID,
      "second",
      "first",
      "third-new",
    ]);

    order.sortableChannels.value = order.sortableChannels.value.toReversed();
    await uiOrder.flush();
    expect(updateUiOrder).toHaveBeenCalledWith({
      channels: { room: ["third-new", "first", "second"] },
    });
    expect(order.availableChannels.value[0].id).toBe(DEFAULT_CHANNEL_ID);
    expect(channels.value.map((item) => item.id)).toEqual([
      "first",
      DEFAULT_CHANNEL_ID,
      "second",
      "third-new",
    ]);
  });

  it("prevents keyboard moves from moving the default channel or crossing its position", () => {
    const channels = [channel(DEFAULT_CHANNEL_ID), channel("first"), channel("second")];
    const order = scope.run(() =>
      useChannelOrder(
        () => "room",
        () => channels,
      ),
    )!;

    order.moveChannel(DEFAULT_CHANNEL_ID, 1);
    order.moveChannel("first", -1);
    expect(order.availableChannels.value).toEqual(channels);

    order.moveChannel("second", -1);
    expect(order.availableChannels.value.map((item) => item.id)).toEqual([
      DEFAULT_CHANNEL_ID,
      "second",
      "first",
    ]);
  });

  it("isolates each room's channel order in uiOrderStore", async () => {
    const uiOrder = useUiOrderStore();
    const roomId = ref("room-a");
    const channels = [channel(DEFAULT_CHANNEL_ID), channel("first"), channel("second")];
    const order = scope.run(() =>
      useChannelOrder(
        () => roomId.value,
        () => channels,
      ),
    )!;

    order.moveChannel("second", -1);
    await uiOrder.flush();
    expect(updateUiOrder).toHaveBeenCalledWith({
      channels: { "room-a": ["second", "first"] },
    });

    roomId.value = "room-b";
    expect(order.availableChannels.value).toEqual(channels);
    roomId.value = "room-a";
    expect(order.availableChannels.value.map((item) => item.id)).toEqual([
      DEFAULT_CHANNEL_ID,
      "second",
      "first",
    ]);
  });
});
