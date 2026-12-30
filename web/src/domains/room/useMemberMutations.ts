import { computed, nextTick, ref, type ComputedRef, type Ref } from "vue";
import { useI18n } from "vue-i18n";
import { useRouter } from "vue-router";

import { memberSessionRuntime } from "@/domains/room/memberSessionName";
import { isExternalMember } from "@/domains/room/memberStatusHint";
import type { MetadataMutationToken } from "@/domains/room/roomMetadataLoader";
import { channelRoute, type useRoomDataSync } from "@/domains/room/useRoomDataSync";
import type { useSessionCandidateLoader } from "@/domains/room/useSessionCandidateLoader";
import type { MessageDescriptor } from "@/i18n";
import { ApiClientError, describeApiError } from "@/services/api";
import type { Channel } from "@/services/channelApi";
import {
  addRoomMember,
  updateRoomMember,
  type Member,
  type MemberHostingMode,
  type NewMember,
  type RoomSnapshot,
  type UpdateMember,
} from "@/services/roomApi";
import { useToastsStore } from "@/stores/toasts";

export type MemberMutationsOptions = {
  currentRoomId: Ref<string | undefined>;
  currentChannelId: Ref<string | undefined>;
  requestScope: ComputedRef<string | undefined>;
  snapshot: ComputedRef<RoomSnapshot | undefined>;
  orderedActiveChannels: ComputedRef<Channel[]>;
  activeAgents: ComputedRef<Member[]>;
  sending: Ref<boolean>;
  clearing: Ref<boolean>;
  saving: Ref<boolean>;
  setupError: Ref<MessageDescriptor | null>;
  selectedMemberId: Ref<string | undefined>;
  dataSync: ReturnType<typeof useRoomDataSync>;
  sessionLoader: ReturnType<typeof useSessionCandidateLoader>;
  saveSetup: (action: () => Promise<void>, successMessage: string) => Promise<void>;
  refreshMemberTreeMetadata: (
    roomId: string,
    channelId: string,
    mutation?: MetadataMutationToken,
  ) => Promise<boolean>;
  selectMember: (memberId: string) => Promise<void>;
  closeTerminalForMember: (memberId: string) => void;
  clearDeleteTarget: () => void;
};

export function useMemberMutations(options: MemberMutationsOptions) {
  const { t } = useI18n();
  const router = useRouter();
  const toasts = useToastsStore();

  const {
    currentRoomId,
    currentChannelId,
    requestScope,
    snapshot,
    orderedActiveChannels,
    activeAgents,
    sending,
    clearing,
    saving,
    setupError,
    selectedMemberId,
    dataSync,
    sessionLoader,
    saveSetup,
    refreshMemberTreeMetadata,
  } = options;

  const setupMode = ref<"member">();
  const editingMember = ref<Member>();
  const editingLinkedSession = computed(() => {
    const member = editingMember.value;
    const currentSnapshot = snapshot.value;
    if (!member?.sessionId || !currentSnapshot) {
      return undefined;
    }
    const matched = currentSnapshot.sessions.find((session) => session.id === member.sessionId);
    if (!matched) {
      return undefined;
    }
    return {
      ...matched,
      runtime:
        matched.runtime ??
        memberSessionRuntime(member, currentSnapshot.members, currentSnapshot.sessions),
    };
  });
  const newMemberSessionId = ref<string>();
  const newMemberGroupId = ref<string>();

  function closeSetup(): void {
    setupMode.value = undefined;
  }

  function closeMemberEdit(): void {
    editingMember.value = undefined;
  }

  function openMemberSetup(groupId?: string): void {
    setupError.value = null;
    editingMember.value = undefined;
    options.clearDeleteTarget();
    newMemberGroupId.value = groupId;
    const initialRuntime = sessionLoader.resetSetupRuntime();
    setupMode.value = "member";
    newMemberSessionId.value = undefined;
    void sessionLoader.loadSessions(initialRuntime);
  }

  function editMember(member: Member): void {
    setupError.value = null;
    options.clearDeleteTarget();
    editingMember.value = member;
    setupMode.value = undefined;
  }

  async function moveMemberToGroup(memberId: string, groupId: string | null): Promise<void> {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const member = snapshot.value?.members.find((candidate) => candidate.id === memberId);
    if (
      !roomId ||
      !channelId ||
      !requestScope.value ||
      sending.value ||
      clearing.value ||
      !member ||
      member.kind !== "agent" ||
      member.deletedAt ||
      (member.groupId ?? null) === groupId
    ) {
      return;
    }
    await saveSetup(async () => {
      try {
        const result = await updateRoomMember(roomId, memberId, { groupId }, channelId);
        dataSync.applyResourceChange(result.metadata, channelId);
      } catch (caught) {
        await refreshMemberTreeMetadata(roomId, channelId);
        throw caught;
      }
    }, "notice.memberSaved");
  }

  async function toggleMemberHostingMode(member: Member): Promise<void> {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    if (
      !roomId ||
      !channelId ||
      !requestScope.value ||
      sending.value ||
      clearing.value ||
      member.kind !== "agent" ||
      member.deletedAt ||
      !member.sessionId
    ) {
      return;
    }
    const nextHostingMode: MemberHostingMode = isExternalMember(member) ? "managed" : "external";
    await saveSetup(
      async () => {
        const result = await updateRoomMember(
          roomId,
          member.id,
          { hostingMode: nextHostingMode },
          channelId,
        );
        dataSync.applyResourceChange(result.metadata, channelId);
        if (nextHostingMode === "external") {
          options.closeTerminalForMember(member.id);
        }
      },
      nextHostingMode === "external" ? "notice.memberSetExternal" : "notice.memberSetManaged",
    );
  }

  async function saveNewMember(request: NewMember): Promise<void> {
    if (!currentRoomId.value || !currentChannelId.value) {
      return;
    }
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const version = dataSync.getInitializationVersion();
    const current = () =>
      version === dataSync.getInitializationVersion() &&
      roomId === currentRoomId.value &&
      channelId === currentChannelId.value;
    if (saving.value) {
      return;
    }
    const memberListWasEmpty = activeAgents.value.length === 0;
    saving.value = true;
    setupError.value = null;
    const submitted =
      request.session.kind === "new" && newMemberSessionId.value
        ? {
            ...request,
            session: {
              kind: "existing" as const,
              id: newMemberSessionId.value,
              runtime: request.session.runtime,
            },
          }
        : request;
    try {
      const added = await addRoomMember(roomId, submitted, channelId);
      dataSync.applyResourceChange(added.metadata, channelId);
      toasts.success({ key: "notice.memberAdded" });
      await nextTick();
      if (current()) {
        setupMode.value = undefined;
        if (
          memberListWasEmpty &&
          activeAgents.value.length === 1 &&
          activeAgents.value[0]?.id === added.id &&
          !selectedMemberId.value
        ) {
          await options.selectMember(added.id);
        }
      }
    } catch (caught) {
      if (
        current() &&
        request.session.kind === "new" &&
        caught instanceof ApiClientError &&
        caught.code === "member_add_failed" &&
        caught.sessionId
      ) {
        newMemberSessionId.value = caught.sessionId;
      }
      const message = describeApiError(caught, "errors.memberAddFailed");
      if (current()) {
        setupError.value = message;
      } else {
        toasts.error(message);
      }
    } finally {
      saving.value = false;
    }
  }

  async function saveMember(memberId: string, request: UpdateMember): Promise<void> {
    if (!currentRoomId.value || !currentChannelId.value) {
      return;
    }
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const targetChannelId = request.targetChannelId?.trim() || undefined;
    const isMigrating = Boolean(targetChannelId && targetChannelId !== channelId);

    if (!isMigrating) {
      await saveSetup(async () => {
        try {
          const result = await updateRoomMember(roomId, memberId, request, channelId);
          dataSync.applyResourceChange(result.metadata, channelId);
          if (request.hostingMode === "external") {
            options.closeTerminalForMember(memberId);
          }
        } catch (caught) {
          if (caught instanceof ApiClientError && caught.code === "member_update_partial") {
            await refreshMemberTreeMetadata(roomId, channelId);
            const updated = snapshot.value?.members.find((candidate) => candidate.id === memberId);
            if (updated && editingMember.value?.id === memberId) {
              editingMember.value = updated;
            }
          }
          throw caught;
        }
      }, "notice.memberSaved");
      return;
    }

    if (saving.value || !targetChannelId) {
      return;
    }
    saving.value = true;
    setupError.value = null;
    const targetChannel = orderedActiveChannels.value.find(
      (channel) => channel.id === targetChannelId,
    );
    const targetChannelName = targetChannel
      ? targetChannel.isDefault
        ? t("channel.default")
        : targetChannel.name
      : targetChannelId;
    const goToTargetChannel = {
      label: { key: "notice.goToChannel" },
      onClick: () => {
        if (currentRoomId.value === roomId) {
          void dataSync.selectChannel(targetChannelId);
        } else {
          void router.push(channelRoute(roomId, targetChannelId));
        }
      },
    };
    const closeMigratedMemberUi = () => {
      if (roomId === currentRoomId.value && channelId === currentChannelId.value) {
        if (editingMember.value?.id === memberId) {
          editingMember.value = undefined;
        }
        options.closeTerminalForMember(memberId);
      }
    };

    try {
      const result = await updateRoomMember(roomId, memberId, request, channelId);
      dataSync.applyResourceChange(result.metadata, channelId);
      closeMigratedMemberUi();
      toasts.success(
        { key: "notice.memberMigrated", params: { channel: targetChannelName } },
        { action: goToTargetChannel },
      );
    } catch (caught) {
      if (caught instanceof ApiClientError && caught.code === "member_update_partial") {
        await refreshMemberTreeMetadata(roomId, channelId);
        closeMigratedMemberUi();
        toasts.error(
          {
            key: "notice.memberMigratedSessionRenameFailed",
            params: { channel: targetChannelName },
            requestId: caught.requestId,
          },
          { action: goToTargetChannel },
        );
        return;
      }
      const message =
        caught instanceof ApiClientError && caught.code === "member_name_conflict"
          ? { key: "errors.memberMigrateNameConflict", requestId: caught.requestId }
          : caught instanceof ApiClientError && caught.code === "member_session_conflict"
            ? { key: "errors.memberMigrateSessionConflict", requestId: caught.requestId }
            : describeApiError(caught, "errors.save");
      if (roomId === currentRoomId.value && channelId === currentChannelId.value) {
        setupError.value = message;
      }
      toasts.error(message);
    } finally {
      saving.value = false;
    }
  }

  return {
    setupMode,
    editingMember,
    editingLinkedSession,
    newMemberSessionId,
    newMemberGroupId,
    closeSetup,
    closeMemberEdit,
    openMemberSetup,
    editMember,
    moveMemberToGroup,
    toggleMemberHostingMode,
    saveNewMember,
    saveMember,
  };
}
