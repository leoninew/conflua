import { computed, ref } from "vue";

import type { MemberGroup, MessageQueueScope, RoomMessage } from "@/services/roomApi";

type PanelTarget =
  | { kind: "tasks" }
  | { kind: "message"; message: RoomMessage }
  | { kind: "channel"; id: string }
  | { kind: "member"; id: string }
  | { kind: "group"; id: string | null };

export function useRoomPanel(messages: () => RoomMessage[]) {
  const selectedMemberId = ref<string>();
  const target = ref<PanelTarget>();
  const selectedGroupId = computed(() =>
    target.value?.kind === "group" ? target.value.id : undefined,
  );
  const drawerOpen = ref(false);
  const queueScope = computed<MessageQueueScope>(() => {
    const selected = target.value;
    if (selected?.kind === "member") {
      return { memberId: selected.id };
    }
    return {};
  });
  const message = computed(() => {
    const selected = target.value;
    if (!selected) {
      return messages().at(-1);
    }
    return selected.kind === "message" ? selected.message : undefined;
  });

  function selectMember(memberId: string | undefined): boolean {
    const changed = selectedMemberId.value !== memberId;
    selectedMemberId.value = memberId;
    target.value = memberId === undefined ? undefined : { kind: "member", id: memberId };
    return changed;
  }

  function inspectMember(memberId: string): void {
    target.value = { kind: "member", id: memberId };
  }

  function selectGroup(group: MemberGroup | null): boolean {
    const memberCleared = selectedMemberId.value !== undefined;
    selectedMemberId.value = undefined;
    target.value = { kind: "group", id: group?.id ?? null };
    return memberCleared;
  }

  function selectMessage(selected: RoomMessage): void {
    target.value = { kind: "message", message: selected };
  }

  function selectChannel(channelId: string): void {
    target.value = { kind: "channel", id: channelId };
  }

  function openTasks(): void {
    target.value = { kind: "tasks" };
    openDrawer();
  }

  function changeChannel(): void {
    selectedMemberId.value = undefined;
    closeDetails();
  }

  function openDrawer(): void {
    drawerOpen.value = true;
  }

  function closeDetails(): void {
    target.value = undefined;
  }

  function syncMessages(messages: RoomMessage[]): void {
    const current = target.value;
    if (current?.kind !== "message") {
      return;
    }
    const updated = messages.find((candidate) => candidate.id === current.message.id);
    if (updated) {
      target.value = { kind: "message", message: updated };
    }
  }

  function followLatestMessage(latest: RoomMessage, previousLatestId?: string): void {
    const current = target.value;
    if (
      current?.kind === "message" &&
      previousLatestId !== undefined &&
      current.message.id === previousLatestId
    ) {
      target.value = { kind: "message", message: latest };
    }
  }

  function reset(): void {
    selectedMemberId.value = undefined;
    target.value = undefined;
    drawerOpen.value = false;
  }

  return {
    selectedMemberId,
    selectedGroupId,
    target,
    drawerOpen,
    message,
    queueScope,
    selectMember,
    inspectMember,
    selectGroup,
    selectMessage,
    selectChannel,
    changeChannel,
    openDrawer,
    openTasks,
    closeDetails,
    syncMessages,
    followLatestMessage,
    reset,
  };
}
