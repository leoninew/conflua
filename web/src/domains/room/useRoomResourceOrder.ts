import { computed, ref, watch } from "vue";

import { useStoredOrder } from "@/composables/useStoredOrder";
import { buildMemberTree, flattenMemberTree } from "@/domains/room/memberTree";
import { channelCacheKey } from "@/services/cacheKeys";
import type { RoomSnapshot } from "@/services/roomApi";
import { browserStorage, readJSON, writeJSON } from "@/services/storage";

export function useRoomResourceOrder(
  snapshot: () => RoomSnapshot | undefined,
  channelId: () => string | undefined,
) {
  const { orderedItems: activeAgents, moveItem: moveMember } = useStoredOrder(
    () => channelCacheKey(snapshot()?.room.id ?? "", channelId() ?? "", "members-order"),
    () =>
      snapshot()?.members.filter((member) => member.kind === "agent" && !member.deletedAt) ?? [],
  );
  const { orderedItems: groups, moveItem: moveGroup } = useStoredOrder(
    () => channelCacheKey(snapshot()?.room.id ?? "", channelId() ?? "", "groups-order"),
    () => snapshot()?.groups ?? [],
  );
  const treeOrderKey = computed(() =>
    channelCacheKey(snapshot()?.room.id ?? "", channelId() ?? "", "tree-order"),
  );
  const savedTreeOrder = ref<string[]>([]);
  watch(
    treeOrderKey,
    (key) => {
      const storage = browserStorage();
      const saved = storage ? readJSON<unknown>(storage, key, []) : [];
      savedTreeOrder.value =
        Array.isArray(saved) && saved.every((id) => typeof id === "string") ? saved : [];
    },
    { immediate: true, flush: "sync" },
  );
  const treeOrder = computed({
    get: () => savedTreeOrder.value,
    set: (value: string[]) => {
      savedTreeOrder.value = [...value];
      const storage = browserStorage();
      if (storage) {
        writeJSON(storage, treeOrderKey.value, savedTreeOrder.value);
      }
    },
  });
  const members = computed(() => {
    const agents = activeAgents.value;
    const tree = buildMemberTree(groups.value, agents, treeOrder.value);
    const { memberIds } = flattenMemberTree(tree);
    const positions = new Map(memberIds.map((id, index) => [id, index]));
    const orderedAgents = agents.toSorted(
      (left, right) =>
        (positions.get(left.id) ?? positions.size) - (positions.get(right.id) ?? positions.size),
    );
    return [
      ...(snapshot()?.members.filter((member) => member.kind === "human") ?? []),
      ...orderedAgents,
      ...(snapshot()?.members.filter((member) => member.kind === "agent" && member.deletedAt) ??
        []),
    ];
  });

  return { members, activeAgents, groups, treeOrder, moveMember, moveGroup };
}
