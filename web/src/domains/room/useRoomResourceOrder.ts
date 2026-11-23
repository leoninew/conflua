import { computed } from "vue";

import { useSidebarOrder } from "@/domains/room/useSidebarOrder";
import type { RoomSnapshot } from "@/services/roomApi";

export function useRoomResourceOrder(
  snapshot: () => RoomSnapshot | undefined,
  channelId: () => string | undefined,
) {
  const roomId = () => snapshot()?.room.id ?? "";
  const channel = () => channelId() ?? "";
  const { orderedItems: currentTopics } = useSidebarOrder(
    roomId,
    channel,
    "topics",
    () => snapshot()?.topics.filter((topic) => !topic.deletedAt) ?? [],
  );
  const disabledTopics = computed(() => currentTopics.value.filter((topic) => !topic.isActive));
  const activeTopics = computed({
    get: () => currentTopics.value.filter((topic) => topic.isActive),
    set: (reordered) => {
      let index = 0;
      currentTopics.value = currentTopics.value.map((topic) =>
        topic.isActive ? reordered[index++] : topic,
      );
    },
  });
  const { orderedItems: activeAgents, moveItem: moveMember } = useSidebarOrder(
    roomId,
    channel,
    "members",
    () =>
      snapshot()?.members.filter((member) => member.kind === "agent" && !member.deletedAt) ?? [],
  );
  const topics = computed(() => [
    ...currentTopics.value,
    ...(snapshot()?.topics.filter((topic) => topic.deletedAt) ?? []),
  ]);
  const members = computed(() => [
    ...(snapshot()?.members.filter((member) => member.kind === "human") ?? []),
    ...activeAgents.value,
    ...(snapshot()?.members.filter((member) => member.kind === "agent" && member.deletedAt) ?? []),
  ]);

  function moveTopic(topicId: string, offset: number): void {
    const reordered = [...activeTopics.value];
    const index = reordered.findIndex((topic) => topic.id === topicId);
    const target = index + offset;
    if (index < 0 || target < 0 || target >= reordered.length) {
      return;
    }
    const [topic] = reordered.splice(index, 1);
    reordered.splice(target, 0, topic);
    activeTopics.value = reordered;
  }

  return { topics, members, activeTopics, disabledTopics, activeAgents, moveTopic, moveMember };
}
