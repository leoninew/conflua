import { defineStore } from "pinia";
import { computed, ref } from "vue";

import { memberSessionName, memberSessionRuntime } from "@/domains/room/memberSessionName";
import { isExternalMember } from "@/domains/room/memberStatusHint";
import { describeApiError } from "@/services/api";
import { canOpenMemberActivity } from "@/services/memberTerminal";
import {
  fetchRoomMetadata,
  interruptRoomMember,
  type AgentRuntime,
  type Member,
  type RoomSnapshot,
} from "@/services/roomApi";
import type { MemberActivityProgressEvent } from "@/services/roomEvents";
import { useAssistantDrawerStore } from "@/stores/assistantDrawer";
import { useRoomsStore } from "@/stores/rooms";
import { useToastsStore } from "@/stores/toasts";

export interface MemberActivityTargetState {
  roomId: string;
  roomName: string;
  channelId: string;
  channelName: string;
  isDefaultChannel: boolean;
  member: Member;
  sessionName?: string;
  runtime?: AgentRuntime;
}

export interface MemberActivityScopeRef {
  roomId: string;
  channelId: string;
}

export interface MemberActivityMessageRequest extends MemberActivityScopeRef {
  memberId: string;
}

export interface LiveMemberActivityProgress {
  channelId: string;
  sessionId: string;
  turnId: string;
  stepCount: number;
  startedAt: string | null;
  isRunning: boolean;
}

function makeTargetKey(roomId: string, channelId: string, memberId: string): string {
  return JSON.stringify([roomId, channelId, memberId]);
}

export const useMemberActivityStore = defineStore("memberActivity", () => {
  const roomsStore = useRoomsStore();
  const toasts = useToastsStore();

  const targetsByRoom = ref<Record<string, MemberActivityTargetState>>({});
  const overrideTarget = ref<MemberActivityTargetState | null>(null);
  const activeScope = ref<MemberActivityScopeRef | null>(null);
  const pendingInterruptKeys = ref<string[]>([]);
  const pendingMessageRequest = ref<MemberActivityMessageRequest | null>(null);
  const liveProgressBySession = ref<Record<string, LiveMemberActivityProgress>>({});
  let generation = 0;

  const target = computed<MemberActivityTargetState | null>(() => {
    if (overrideTarget.value) {
      return overrideTarget.value;
    }
    const scope = activeScope.value;
    if (!scope) {
      return null;
    }
    return targetsByRoom.value[scope.roomId] ?? null;
  });

  const isOpen = computed(() => Boolean(target.value));
  const interrupting = computed(() => {
    const current = target.value;
    if (!current) {
      return false;
    }
    return pendingInterruptKeys.value.includes(
      makeTargetKey(current.roomId, current.channelId, current.member.id),
    );
  });

  function setRoomTarget(roomId: string, value: MemberActivityTargetState | null): void {
    if (value) {
      targetsByRoom.value = {
        ...targetsByRoom.value,
        [roomId]: value,
      };
      return;
    }
    if (!(roomId in targetsByRoom.value)) {
      return;
    }
    const next = { ...targetsByRoom.value };
    delete next[roomId];
    targetsByRoom.value = next;
  }

  function open(next: MemberActivityTargetState): boolean {
    if (
      !next.roomId ||
      !next.channelId ||
      isExternalMember(next.member) ||
      !canOpenMemberActivity(next.member)
    ) {
      return false;
    }
    overrideTarget.value = null;
    setRoomTarget(next.roomId, {
      ...next,
      member: { ...next.member },
    });
    // Strictly mutually exclusive with the global assistant drawer.
    useAssistantDrawerStore().close();
    return true;
  }

  function toggle(next: MemberActivityTargetState): boolean {
    const current = target.value;
    if (
      !overrideTarget.value &&
      current &&
      current.roomId === next.roomId &&
      current.channelId === next.channelId &&
      current.member.id === next.member.id
    ) {
      close();
      return false;
    }
    return open(next);
  }

  /**
   * Opens a member activity drawer from another room (e.g. GlobalAssistantDrawer inspecting
   * the built-in direct room) without mutating the current workspace `activeScope`.
   */
  function openCrossScope(next: MemberActivityTargetState): boolean {
    if (
      !next.roomId ||
      !next.channelId ||
      isExternalMember(next.member) ||
      !canOpenMemberActivity(next.member)
    ) {
      return false;
    }
    overrideTarget.value = {
      ...next,
      member: { ...next.member },
    };
    useAssistantDrawerStore().close();
    return true;
  }

  function close(): void {
    if (overrideTarget.value) {
      overrideTarget.value = null;
      return;
    }
    const scope = activeScope.value;
    if (!scope) {
      return;
    }
    setRoomTarget(scope.roomId, null);
  }

  function closeForMember(roomId: string, channelId: string, memberId: string): void {
    const override = overrideTarget.value;
    if (
      override &&
      override.roomId === roomId &&
      override.channelId === channelId &&
      override.member.id === memberId
    ) {
      overrideTarget.value = null;
    }
    const current = targetsByRoom.value[roomId];
    if (current && current.channelId === channelId && current.member.id === memberId) {
      setRoomTarget(roomId, null);
    }
  }

  function setActiveScope(scope: MemberActivityScopeRef | null): void {
    const prev = activeScope.value;
    if (prev?.roomId === scope?.roomId && prev?.channelId === scope?.channelId) {
      return;
    }
    activeScope.value = scope ? { roomId: scope.roomId, channelId: scope.channelId } : null;
  }

  function syncFromRoom(payload: {
    roomId: string;
    roomName?: string;
    channelId: string;
    channelName?: string;
    isDefaultChannel?: boolean;
    snapshot: RoomSnapshot;
  }): void {
    const current = targetsByRoom.value[payload.roomId];
    if (!current || current.channelId !== payload.channelId) {
      return;
    }
    const candidate = payload.snapshot.members.find((item) => item.id === current.member.id);
    if (!candidate || isExternalMember(candidate) || !canOpenMemberActivity(candidate)) {
      setRoomTarget(payload.roomId, null);
      return;
    }
    setRoomTarget(payload.roomId, {
      roomId: current.roomId,
      roomName: payload.roomName || current.roomName,
      channelId: current.channelId,
      channelName: payload.channelName ?? current.channelName,
      isDefaultChannel: payload.isDefaultChannel ?? current.isDefaultChannel,
      member: { ...candidate },
      sessionName: memberSessionName(
        candidate,
        payload.snapshot.members,
        payload.snapshot.sessions,
      ),
      runtime: memberSessionRuntime(candidate, payload.snapshot.members, payload.snapshot.sessions),
    });
  }

  function setPendingMessage(roomId: string, channelId: string, memberId: string): void {
    pendingMessageRequest.value = { roomId, channelId, memberId };
  }

  function consumePendingMessage(roomId: string, channelId: string): string | undefined {
    const req = pendingMessageRequest.value;
    if (!req || req.roomId !== roomId || req.channelId !== channelId) {
      return undefined;
    }
    pendingMessageRequest.value = null;
    return req.memberId;
  }

  async function interruptTarget(): Promise<void> {
    const current = target.value;
    if (
      !current ||
      current.member.kind !== "agent" ||
      current.member.presence !== "busy" ||
      current.member.deletedAt ||
      !current.member.sessionId
    ) {
      return;
    }
    const key = makeTargetKey(current.roomId, current.channelId, current.member.id);
    if (pendingInterruptKeys.value.includes(key)) {
      return;
    }
    const requestGeneration = generation;
    pendingInterruptKeys.value = [...pendingInterruptKeys.value, key];
    try {
      const result = await interruptRoomMember(
        current.roomId,
        current.member.id,
        current.channelId,
      );
      if (generation !== requestGeneration) {
        return;
      }
      const message = {
        key: {
          interrupted: "notice.memberInterrupted",
          not_running: "notice.memberNotRunning",
        }[result.status],
        params: { name: current.member.name },
      };
      if (result.status === "interrupted") {
        toasts.success(message);
      } else {
        toasts.info(message);
      }
    } catch (caught) {
      if (generation !== requestGeneration) {
        return;
      }
      toasts.error(describeApiError(caught, "errors.memberInterrupt"));
    } finally {
      try {
        if (generation === requestGeneration) {
          const metadata = await fetchRoomMetadata(current.roomId, undefined, current.channelId);
          if (generation === requestGeneration) {
            roomsStore.syncMetadata(metadata, current.channelId);
            const updated = metadata.members.find((item) => item.id === current.member.id);
            if (
              overrideTarget.value &&
              overrideTarget.value.roomId === current.roomId &&
              overrideTarget.value.channelId === current.channelId
            ) {
              if (!updated || isExternalMember(updated) || !canOpenMemberActivity(updated)) {
                overrideTarget.value = null;
              } else {
                overrideTarget.value = {
                  ...overrideTarget.value,
                  member: { ...updated },
                  sessionName: memberSessionName(updated, metadata.members, metadata.sessions),
                  runtime: memberSessionRuntime(updated, metadata.members, metadata.sessions),
                };
              }
            }
            const saved = targetsByRoom.value[current.roomId];
            if (saved && saved.channelId === current.channelId) {
              if (!updated || isExternalMember(updated) || !canOpenMemberActivity(updated)) {
                setRoomTarget(current.roomId, null);
              } else {
                setRoomTarget(current.roomId, {
                  ...saved,
                  member: { ...updated },
                  sessionName: memberSessionName(updated, metadata.members, metadata.sessions),
                  runtime: memberSessionRuntime(updated, metadata.members, metadata.sessions),
                });
              }
            }
          }
        }
      } catch (caught) {
        if (generation === requestGeneration) {
          toasts.error(describeApiError(caught, "errors.sessionRefresh"));
        }
      } finally {
        pendingInterruptKeys.value = pendingInterruptKeys.value.filter((item) => item !== key);
      }
    }
  }

  function applyLiveProgress(event: MemberActivityProgressEvent): void {
    const key = event.sessionId.trim().toLowerCase();
    if (!key) {
      return;
    }
    if (!event.isRunning) {
      if (!(key in liveProgressBySession.value)) {
        return;
      }
      const next = { ...liveProgressBySession.value };
      delete next[key];
      liveProgressBySession.value = next;
      return;
    }
    const existing = liveProgressBySession.value[key];
    liveProgressBySession.value = {
      ...liveProgressBySession.value,
      [key]: {
        channelId: event.channelId,
        sessionId: event.sessionId,
        turnId: event.turnId,
        stepCount: Math.max(0, Math.floor(event.stepCount)),
        startedAt:
          event.startedAt ??
          (existing && existing.turnId === event.turnId ? existing.startedAt : null),
        isRunning: true,
      },
    };
  }

  function getLiveProgress(
    sessionId: string | null | undefined,
  ): LiveMemberActivityProgress | undefined {
    const key = sessionId?.trim().toLowerCase();
    if (!key) {
      return undefined;
    }
    return liveProgressBySession.value[key];
  }

  function reset(): void {
    generation += 1;
    targetsByRoom.value = {};
    overrideTarget.value = null;
    activeScope.value = null;
    pendingInterruptKeys.value = [];
    pendingMessageRequest.value = null;
    liveProgressBySession.value = {};
  }

  return {
    target,
    targetsByRoom,
    overrideTarget,
    activeScope,
    pendingMessageRequest,
    liveProgressBySession,
    isOpen,
    interrupting,
    open,
    toggle,
    openCrossScope,
    close,
    closeForMember,
    setActiveScope,
    syncFromRoom,
    setPendingMessage,
    consumePendingMessage,
    interruptTarget,
    applyLiveProgress,
    getLiveProgress,
    reset,
  };
});
