import { computed, ref } from "vue";

import type { MemberGroup, MessageQueueScope, RoomMessage } from "@/services/roomApi";

type PanelTarget =
  | { kind: "message"; message: RoomMessage }
  | { kind: "channel"; id: string }
  | { kind: "member"; id: string }
  | { kind: "group"; id: string };

export function useRoomPanel(messages: () => RoomMessage[]) {
  const selectedMemberId = ref<string>();
  const selectedGroupId = ref<string>();
  const target = ref<PanelTarget>();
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
    selectedGroupId.value = undefined;
    target.value = memberId === undefined ? undefined : { kind: "member", id: memberId };
    return changed;
  }

  function selectGroup(group: MemberGroup): boolean {
    const memberCleared = selectedMemberId.value !== undefined;
    selectedMemberId.value = undefined;
    selectedGroupId.value = group.id;
    target.value = { kind: "group", id: group.id };
    return memberCleared;
  }

  function selectMessage(selected: RoomMessage): void {
    selectedGroupId.value = undefined;
    target.value = { kind: "message", message: selected };
  }

  function selectChannel(channelId: string): void {
    selectedGroupId.value = undefined;
    target.value = { kind: "channel", id: channelId };
  }

  function changeChannel(): void {
    selectedMemberId.value = undefined;
    selectedGroupId.value = undefined;
    closeDetails();
  }

  function openDrawer(): void {
    drawerOpen.value = true;
  }

  function closeDetails(): void {
    selectedGroupId.value = undefined;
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

  function reset(): void {
    selectedMemberId.value = undefined;
    selectedGroupId.value = undefined;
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
    selectGroup,
    selectMessage,
    selectChannel,
    changeChannel,
    openDrawer,
    closeDetails,
    syncMessages,
    reset,
  };
}
