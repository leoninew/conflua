import { createPinia, setActivePinia } from "pinia";
import { effectScope, ref } from "vue";
import type { EffectScope } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { orderResourceIds } from "@/domains/room/orderResourceIds";
import { useRoomResourceOrder } from "@/domains/room/useRoomResourceOrder";
import { fetchUiOrder, updateUiOrder } from "@/services/uiOrderApi";
import { memberTreeOrderKey, useUiOrderStore } from "@/stores/uiOrder";
import { roomFixture } from "../../fixtures/room";

vi.mock("@/services/uiOrderApi", () => ({
  fetchUiOrder: vi.fn(),
  updateUiOrder: vi.fn(),
}));

describe("room resource order", () => {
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
      rooms: [],
      channels: {},
      memberTrees: Object.fromEntries(
        Object.entries(patch.memberTrees ?? {}).filter(([, value]) => Array.isArray(value)),
      ) as Record<string, string[]>,
    }));
    setActivePinia(createPinia());
    scope = effectScope();
  });

  afterEach(() => scope.stop());

  it("shares tree order with composer and detail lists while retaining deleted history at the end", async () => {
    const uiOrder = useUiOrderStore();
    const snapshot = ref(roomFixture());
    snapshot.value.members[1].deletedAt = "2026-11-15T00:00:00Z";
    const order = scope.run(() =>
      useRoomResourceOrder(
        () => snapshot.value,
        () => "default",
      ),
    )!;

    order.treeOrder.value = ["member:test-worker", "member:frontend-worker"];
    await uiOrder.flush();

    expect(updateUiOrder).toHaveBeenCalledWith({
      memberTrees: {
        [memberTreeOrderKey("conflua", "default")]: [
          "member:test-worker",
          "member:frontend-worker",
        ],
      },
    });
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
    expect(snapshot.value.members[0].id).toBe("frontend-worker");
  });

  it("lists active members and groups in sidebar tree order across groups and the root", () => {
    const snapshot = roomFixture();
    snapshot.groups = [
      { id: "backend", name: "后端", parentGroupId: null },
      { id: "frontend", name: "前端", parentGroupId: null },
    ];
    snapshot.members[0].groupId = "frontend";
    snapshot.members[1].groupId = "backend";
    const order = scope.run(() =>
      useRoomResourceOrder(
        () => snapshot,
        () => "default",
      ),
    )!;
    const memberIds = () => order.members.value.map(({ id }) => id);

    expect(memberIds()).toEqual(["user", "backend-worker", "frontend-worker", "test-worker"]);

    order.treeOrder.value = ["member:test-worker", "group:frontend", "group:backend"];
    expect(memberIds()).toEqual(["user", "test-worker", "frontend-worker", "backend-worker"]);
    expect(order.groups.value.map((group) => group.id)).toEqual(["frontend", "backend"]);
  });

  it("follows server group ownership, ignores stale IDs, and appends newly added members/groups", () => {
    const uiOrder = useUiOrderStore();
    uiOrder.memberTrees = {
      [memberTreeOrderKey("conflua", "channel-a")]: [
        "member:deleted-member",
        "group:deleted-group",
        "group:g2",
        "member:test-worker",
        "group:g1",
      ],
    };
    const snapshot = {
      ...roomFixture(),
      groups: [
        { id: "g1", name: "Alpha", parentGroupId: null },
        { id: "g2", name: "Beta", parentGroupId: null },
        { id: "g3", name: "Gamma", parentGroupId: null },
      ],
    };
    // Server moved test-worker into g1 even though saved treeOrder placed it at root
    snapshot.members[2].groupId = "g1";
    const order = scope.run(() =>
      useRoomResourceOrder(
        () => snapshot,
        () => "channel-a",
      ),
    )!;

    // Root order: g2 (saved) -> g1 (saved) -> g3 (new, appended) -> root members (new, appended)
    expect(order.groups.value.map((group) => group.id)).toEqual(["g2", "g1", "g3"]);
    // test-worker stays inside g1 (server truth) before root members
    expect(order.activeAgents.value.map((member) => member.id)).toEqual([
      "test-worker",
      "frontend-worker",
      "backend-worker",
    ]);
  });

  it("isolates saved member tree orders between channels", () => {
    const uiOrder = useUiOrderStore();
    uiOrder.memberTrees = {
      [memberTreeOrderKey("conflua", "channel-a")]: ["member:backend-worker"],
    };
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
    expect(order.treeOrder.value).toEqual([]);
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
