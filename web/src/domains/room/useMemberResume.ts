import { computed, ref } from "vue";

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

export function useMemberResume(
  roomId: () => string | undefined,
  channelId: () => string | undefined,
  refresh: (roomId: string, channelId: string, resumed?: ChangedMember) => Promise<void>,
) {
  const toasts = useToastsStore();
  const pending = ref(new Map<string, { memberId: string; scope: string }>());
  const scope = () => JSON.stringify([roomId(), channelId()]);
  const resumingMemberIds = computed(() =>
    [...pending.value.values()]
      .filter((request) => request.scope === scope())
      .map((request) => request.memberId),
  );

  async function resumeMember(member: Member): Promise<void> {
    const currentRoom = roomId();
    const currentChannel = channelId();
    if (
      !currentRoom ||
      !currentChannel ||
      member.kind !== "agent" ||
      member.deletedAt ||
      !member.sessionId ||
      (member.presence !== "offline" && member.presence !== "unknown")
    ) {
      return;
    }
    const key = JSON.stringify([currentRoom, currentChannel, member.id]);
    if (pending.value.has(key)) {
      return;
    }
    const currentScope = scope();
    pending.value.set(key, { memberId: member.id, scope: currentScope });
    let resumed: ChangedMember | undefined;
    try {
      resumed = await resumeRoomMember(currentRoom, member.id, currentChannel);
      if (scope() !== currentScope) {
        return;
      }
      toasts.success({
        key: "notice.memberResumed",
        params: { name: member.name },
      });
    } catch (caught) {
      if (scope() !== currentScope) {
        return;
      }
      toasts.error(describeResumeError(caught));
    } finally {
      try {
        if (scope() === currentScope) {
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
  }

  return { resumingMemberIds, resumeMember };
}
