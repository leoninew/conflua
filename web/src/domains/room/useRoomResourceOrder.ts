import { computed } from "vue";

import { applyItemOrder } from "@/composables/useStoredOrder";
import { buildMemberTree, flattenMemberTree } from "@/domains/room/memberTree";
import type { RoomSnapshot } from "@/services/roomApi";
import { useUiOrderStore } from "@/stores/uiOrder";

export function useRoomResourceOrder(
  snapshot: () => RoomSnapshot | undefined,
  channelId: () => string | undefined,
) {
  const uiOrderStore = useUiOrderStore();
  const rawAgents = computed(
    () =>
      snapshot()?.members.filter((member) => member.kind === "agent" && !member.deletedAt) ?? [],
  );
  const rawGroups = computed(() => snapshot()?.groups ?? []);
  const treeOrder = computed({
    get: () => uiOrderStore.getMemberTreeOrder(snapshot()?.room.id, channelId()),
    set: (value: string[]) => {
      uiOrderStore.setMemberTreeOrder(snapshot()?.room.id, channelId(), value);
    },
  });
  const flattened = computed(() =>
    flattenMemberTree(buildMemberTree(rawGroups.value, rawAgents.value, treeOrder.value)),
  );
  const activeAgents = computed(() => applyItemOrder(rawAgents.value, flattened.value.memberIds));
  const groups = computed(() => applyItemOrder(rawGroups.value, flattened.value.groupIds));
  const members = computed(() => [
    ...(snapshot()?.members.filter((member) => member.kind === "human") ?? []),
    ...activeAgents.value,
    ...(snapshot()?.members.filter((member) => member.kind === "agent" && member.deletedAt) ?? []),
  ]);

  return { members, activeAgents, groups, treeOrder };
}
