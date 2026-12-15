import { computed, ref } from "vue";

import { describeApiError } from "@/services/api";
import { closeRoomMemberSession } from "@/services/roomApi";
import type { ChangedMember, Member } from "@/services/roomApi";
import { useToastsStore } from "@/stores/toasts";

export function useMemberSessionClose(
  roomId: () => string | undefined,
  channelId: () => string | undefined,
  refresh: (roomId: string, channelId: string, closed?: ChangedMember) => Promise<void>,
) {
  const toasts = useToastsStore();
  const pending = ref(new Map<string, { memberId: string; scope: string }>());
  const scope = () => JSON.stringify([roomId(), channelId()]);
  const closingSessionMemberIds = computed(() =>
    [...pending.value.values()]
      .filter((request) => request.scope === scope())
      .map((request) => request.memberId),
  );

  async function closeMemberSession(member: Member): Promise<void> {
    const currentRoom = roomId();
    const currentChannel = channelId();
    if (
      !currentRoom ||
      !currentChannel ||
      member.kind !== "agent" ||
      member.deletedAt ||
      !member.sessionId ||
      member.presence !== "available"
    ) {
      return;
    }
    const key = JSON.stringify([currentRoom, currentChannel, member.id]);
    if (pending.value.has(key)) {
      return;
    }
    const currentScope = scope();
    pending.value.set(key, { memberId: member.id, scope: currentScope });
    let closed: ChangedMember | undefined;
    try {
      closed = await closeRoomMemberSession(currentRoom, member.id, currentChannel);
      if (scope() !== currentScope) {
        return;
      }
      toasts.success({
        key: "notice.memberSessionClosed",
        params: { name: member.name },
      });
    } catch (caught) {
      if (scope() !== currentScope) {
        return;
      }
      toasts.error(describeApiError(caught, "errors.memberCloseSession"));
    } finally {
      try {
        if (scope() === currentScope) {
          await refresh(currentRoom, currentChannel, closed);
        }
      } catch (caught) {
        if (scope() === currentScope) {
          toasts.error(describeApiError(caught, "errors.sessionRefresh"));
        }
      } finally {
        pending.value.delete(key);
      }
    }
  }

  return { closingSessionMemberIds, closeMemberSession };
}
