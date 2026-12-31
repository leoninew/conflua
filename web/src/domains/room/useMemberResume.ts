import { computed, ref } from "vue";

import {
  MEMBER_BATCH_CONCURRENCY,
  runWithConcurrency,
} from "@/domains/room/memberBatchConcurrency";
import { isExternalMember } from "@/domains/room/memberStatusHint";
import { ApiClientError, describeApiError } from "@/services/api";
import { resumeRoomMember } from "@/services/roomApi";
import type { ChangedMember, Member } from "@/services/roomApi";
import { useToastsStore } from "@/stores/toasts";

function describeResumeError(caught: unknown) {
  if (!(caught instanceof ApiClientError)) {
    return { key: "errors.memberResumeUnknown" };
  }
  const { kind, code, phase, outcome, requestId, unarchived } = caught;
  if (kind !== "http_error" || outcome === "unknown") {
    const key =
      kind === "http_error" && unarchived === true
        ? "errors.memberResumeUnarchivedUnknown"
        : "errors.memberResumeUnknown";
    return { key, requestId };
  }
  if (outcome === "partial") {
    if (phase === "binding_check" && code === "session_binding_changed") {
      return { key: "errors.memberResumeBindingChanged", requestId };
    }
    if (phase === "observation_save" && code === "session_resume_unknown") {
      return { key: "errors.memberResumeObservationSave", requestId };
    }
    if (unarchived === true) {
      if (code === "session_error") {
        return { key: "errors.memberResumeUnarchivedError", requestId };
      }
      if (code === "session_identity_mismatch") {
        return { key: "errors.memberResumeUnarchivedIdentity", requestId };
      }
      if (phase === "thread_resume" && code === "session_resume_rejected") {
        return { key: "errors.memberResumeUnarchivedRejected", requestId };
      }
      return { key: "errors.memberResumeUnarchivedUnknown", requestId };
    }
    return { key: "errors.memberResumeUnknown", requestId };
  }
  if (phase === "thread_history" && code === "session_not_found") {
    return { key: "errors.memberResumeSessionLost", requestId };
  }
  return describeApiError(caught, "errors.memberResume");
}

export function isResumableMember(member: Member): boolean {
  return (
    member.kind === "agent" &&
    !member.deletedAt &&
    !isExternalMember(member) &&
    Boolean(member.sessionId) &&
    (member.presence === "offline" || member.presence === "unknown")
  );
}

export function useMemberResume(
  roomId: () => string | undefined,
  channelId: () => string | undefined,
  refresh: (roomId: string, channelId: string, resumed?: ChangedMember) => Promise<void>,
) {
  const toasts = useToastsStore();
  const pending = ref(new Map<string, { memberId: string; scope: string }>());
  const batchScopes = ref(new Set<string>());
  const scope = () => JSON.stringify([roomId(), channelId()]);
  const resumingMemberIds = computed(() =>
    [...pending.value.values()]
      .filter((request) => request.scope === scope())
      .map((request) => request.memberId),
  );
  const batchResuming = computed(() => batchScopes.value.has(scope()));

  async function resumeSingle(
    member: Member,
    currentRoom: string,
    currentChannel: string,
    currentScope: string,
    notify: boolean,
    deferRefresh = false,
  ): Promise<{ outcome: "resumed" | "failed" | "skipped"; receipt?: ChangedMember }> {
    if (!isResumableMember(member)) {
      return { outcome: "skipped" };
    }
    const key = JSON.stringify([currentRoom, currentChannel, member.id]);
    if (pending.value.has(key)) {
      return { outcome: "skipped" };
    }
    pending.value.set(key, { memberId: member.id, scope: currentScope });
    let resumed: ChangedMember | undefined;
    let outcome: "resumed" | "failed" = "resumed";
    try {
      resumed = await resumeRoomMember(currentRoom, member.id, currentChannel);
      if (scope() !== currentScope) {
        return { outcome, receipt: resumed };
      }
      if (notify) {
        toasts.success({
          key: "notice.memberResumed",
          params: { name: member.name },
        });
      }
    } catch (caught) {
      outcome = "failed";
      if (scope() !== currentScope) {
        return { outcome };
      }
      if (notify) {
        toasts.error(describeResumeError(caught));
      }
    } finally {
      try {
        if (!deferRefresh && scope() === currentScope) {
          await refresh(currentRoom, currentChannel, resumed);
        }
      } catch (caught) {
        if (scope() === currentScope) {
          toasts.error(describeApiError(caught, "errors.sessionRefresh"));
        }
      } finally {
        pending.value.delete(key);
      }
    }
    return { outcome, receipt: resumed };
  }

  async function resumeMember(member: Member): Promise<void> {
    const currentRoom = roomId();
    const currentChannel = channelId();
    if (!currentRoom || !currentChannel) {
      return;
    }
    await resumeSingle(member, currentRoom, currentChannel, scope(), true);
  }

  async function resumeMembers(members: readonly Member[]): Promise<void> {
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
      if (seen.has(member.id) || !isResumableMember(member)) {
        continue;
      }
      seen.add(member.id);
      targets.push(member);
    }
    if (!targets.length) {
      return;
    }
    if (targets.length === 1) {
      await resumeSingle(targets[0], currentRoom, currentChannel, currentScope, true);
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
          const { outcome, receipt } = await resumeSingle(
            member,
            currentRoom,
            currentChannel,
            currentScope,
            false,
            true,
          );
          if (outcome === "resumed") {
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
        key: "notice.membersResumed",
        params: { count: succeeded },
      });
    } else if (succeeded > 0 && failed > 0) {
      toasts.error({
        key: "notice.membersResumePartial",
        params: { succeeded, failed },
      });
    } else if (failed > 0) {
      toasts.error({
        key: "notice.membersResumeFailed",
        params: { failed },
      });
    }
  }

  return { resumingMemberIds, batchResuming, resumeMember, resumeMembers };
}
