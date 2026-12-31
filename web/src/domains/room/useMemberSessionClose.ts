import { computed, ref } from "vue";

import {
  MEMBER_BATCH_CONCURRENCY,
  runWithConcurrency,
} from "@/domains/room/memberBatchConcurrency";
import { isExternalMember } from "@/domains/room/memberStatusHint";
import { describeApiError } from "@/services/api";
import { closeRoomMemberSession } from "@/services/roomApi";
import type { ChangedMember, Member } from "@/services/roomApi";
import { useToastsStore } from "@/stores/toasts";

export function isClosableSessionMember(member: Member): boolean {
  return (
    member.kind === "agent" &&
    !member.deletedAt &&
    !isExternalMember(member) &&
    Boolean(member.sessionId) &&
    member.presence === "available"
  );
}

export function useMemberSessionClose(
  roomId: () => string | undefined,
  channelId: () => string | undefined,
  refresh: (roomId: string, channelId: string, closed?: ChangedMember) => Promise<void>,
) {
  const toasts = useToastsStore();
  const pending = ref(new Map<string, { memberId: string; scope: string }>());
  const batchScopes = ref(new Set<string>());
  const scope = () => JSON.stringify([roomId(), channelId()]);
  const closingSessionMemberIds = computed(() =>
    [...pending.value.values()]
      .filter((request) => request.scope === scope())
      .map((request) => request.memberId),
  );
  const batchClosingSessions = computed(() => batchScopes.value.has(scope()));

  async function closeSingle(
    member: Member,
    currentRoom: string,
    currentChannel: string,
    currentScope: string,
    notify: boolean,
    deferRefresh = false,
  ): Promise<{ outcome: "closed" | "failed" | "skipped"; receipt?: ChangedMember }> {
    if (!isClosableSessionMember(member)) {
      return { outcome: "skipped" };
    }
    const key = JSON.stringify([currentRoom, currentChannel, member.id]);
    if (pending.value.has(key)) {
      return { outcome: "skipped" };
    }
    pending.value.set(key, { memberId: member.id, scope: currentScope });
    let closed: ChangedMember | undefined;
    let outcome: "closed" | "failed" = "closed";
    try {
      closed = await closeRoomMemberSession(currentRoom, member.id, currentChannel);
      if (scope() !== currentScope) {
        return { outcome, receipt: closed };
      }
      if (notify) {
        toasts.success({
          key: "notice.memberSessionClosed",
          params: { name: member.name },
        });
      }
    } catch (caught) {
      outcome = "failed";
      if (scope() !== currentScope) {
        return { outcome };
      }
      if (notify) {
        toasts.error(describeApiError(caught, "errors.memberCloseSession"));
      }
    } finally {
      try {
        if (!deferRefresh && scope() === currentScope) {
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
    return { outcome, receipt: closed };
  }

  async function closeMemberSession(member: Member): Promise<void> {
    const currentRoom = roomId();
    const currentChannel = channelId();
    if (!currentRoom || !currentChannel) {
      return;
    }
    await closeSingle(member, currentRoom, currentChannel, scope(), true);
  }

  async function closeMemberSessions(members: readonly Member[]): Promise<void> {
    const currentRoom = roomId();
    const currentChannel = channelId();
    if (!currentRoom || !currentChannel) {
      return;
    }
    const currentScope = scope();
    if (batchScopes.value.has(currentScope)) {
      return;
    }
    const seen = new Set<string>();
    const targets: Member[] = [];
    for (const member of members) {
      if (seen.has(member.id) || !isClosableSessionMember(member)) {
        continue;
      }
      seen.add(member.id);
      targets.push(member);
    }
    if (!targets.length) {
      return;
    }
    if (targets.length === 1) {
      await closeSingle(targets[0], currentRoom, currentChannel, currentScope, true);
      return;
    }
    batchScopes.value.add(currentScope);
    let succeeded = 0;
    let failed = 0;
    let latestReceipt: ChangedMember | undefined;
    try {
      await runWithConcurrency(
        targets,
        MEMBER_BATCH_CONCURRENCY,
        async (member) => {
          const { outcome, receipt } = await closeSingle(
            member,
            currentRoom,
            currentChannel,
            currentScope,
            false,
            true,
          );
          if (outcome === "closed") {
            succeeded += 1;
            if (
              receipt &&
              (!latestReceipt || receipt.metadata.eventId >= latestReceipt.metadata.eventId)
            ) {
              latestReceipt = receipt;
            }
          } else if (outcome === "failed") {
            failed += 1;
          }
        },
        () => scope() === currentScope,
      );
      if ((succeeded > 0 || failed > 0) && scope() === currentScope) {
        try {
          await refresh(currentRoom, currentChannel, failed === 0 ? latestReceipt : undefined);
        } catch (caught) {
          if (scope() === currentScope) {
            toasts.error(describeApiError(caught, "errors.sessionRefresh"));
          }
        }
      }
    } finally {
      batchScopes.value.delete(currentScope);
    }
    if (scope() !== currentScope) {
      return;
    }
    if (succeeded > 0 && failed === 0) {
      toasts.success({
        key: "notice.memberSessionsClosed",
        params: { count: succeeded },
      });
    } else if (succeeded > 0 && failed > 0) {
      toasts.error({
        key: "notice.memberSessionsClosePartial",
        params: { succeeded, failed },
      });
    } else if (failed > 0) {
      toasts.error({
        key: "notice.memberSessionsCloseFailed",
        params: { failed },
      });
    }
  }

  return {
    closingSessionMemberIds,
    batchClosingSessions,
    closeMemberSession,
    closeMemberSessions,
  };
}
