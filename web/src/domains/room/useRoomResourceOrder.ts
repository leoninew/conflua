import { computed } from "vue";

import { useStoredOrder } from "@/composables/useStoredOrder";
import { channelCacheKey } from "@/services/cacheKeys";
import type { RoomSnapshot } from "@/services/roomApi";

export function useRoomResourceOrder(
  snapshot: () => RoomSnapshot | undefined,
  channelId: () => string | undefined,
) {
  const { orderedItems: activeAgents, moveItem: moveMember } = useStoredOrder(
    () => channelCacheKey(snapshot()?.room.id ?? "", channelId() ?? "", "members-order"),
    () =>
      snapshot()?.members.filter((member) => member.kind === "agent" && !member.deletedAt) ?? [],
  );
  const members = computed(() => [
    ...(snapshot()?.members.filter((member) => member.kind === "human") ?? []),
    ...activeAgents.value,
    ...(snapshot()?.members.filter((member) => member.kind === "agent" && member.deletedAt) ?? []),
  ]);

  return { members, activeAgents, moveMember };
}
