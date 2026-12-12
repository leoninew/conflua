import { computed, nextTick, ref, watch, type ComputedRef, type Ref } from "vue";
import { useI18n } from "vue-i18n";
import { useRouter } from "vue-router";

import type { ChannelArchiveConfirm } from "@/domains/channel/ChannelArchiveDialog.vue";
import { useChannelArchive } from "@/domains/channel/useChannelArchive";
import { memberSessionRuntime } from "@/domains/room/memberSessionName";
import type { DeleteOptions, DeleteTarget } from "@/domains/room/RoomDeleteDialog.vue";
import type { MetadataMutationToken } from "@/domains/room/roomMetadataLoader";
import type { useMessageQueue } from "@/domains/room/useMessageQueue";
import { channelRoute, type useRoomDataSync } from "@/domains/room/useRoomDataSync";
import {
  createdChannelMainTab,
  type RoomMainTab,
  type useRoomPanel,
} from "@/domains/room/useRoomPanel";
import { createNewSessionSelectionStorage } from "@/domains/room/useSessionModels";
import type { MessageDescriptor } from "@/i18n";
import {
  ApiClientError,
  describeApiError,
  isUnknownWrite,
  type GroupRemovalPartial,
  type SessionBinding,
} from "@/services/api";
import type { Channel, UpdateChannel } from "@/services/channelApi";
import {
  addRoomMember,
  deleteRoomMemberGroup,
  fetchRoomSessions,
  removeRoomMember,
  saveRoomMemberGroup,
  updateRoomMember,
  updateRoomMemberGroup,
  type AgentRuntime,
  type Member,
  type MemberGroup,
  type NewMember,
  type RoomSnapshot,
  type SaveMemberGroup,
  type SessionCandidate,
  type UpdateMember,
} from "@/services/roomApi";
import { useChannelsStore } from "@/stores/channels";
import { useRoomsStore } from "@/stores/rooms";
import { useToastsStore } from "@/stores/toasts";

export type ResourceDeleteTarget = Exclude<DeleteTarget, { kind: "room" }>;

export type RoomResourceMutationsOptions = {
  active: Ref<boolean>;
  mobile: Ref<boolean>;
  currentRoomId: Ref<string | undefined>;
  currentChannelId: Ref<string | undefined>;
  requestScope: ComputedRef<string | undefined>;
  snapshot: ComputedRef<RoomSnapshot | undefined>;
  currentChannel: ComputedRef<Channel | undefined>;
  orderedActiveChannels: ComputedRef<Channel[]>;
  activeAgents: ComputedRef<Member[]>;
  orderedGroups: ComputedRef<MemberGroup[]>;
  sending: Ref<boolean>;
  activeMainTab: Ref<RoomMainTab>;
  roomPanel: ReturnType<typeof useRoomPanel>;
  messageQueue: ReturnType<typeof useMessageQueue>;
  queueCursor: ReturnType<ReturnType<typeof useMessageQueue>["followEvents"]>;
  dataSync: ReturnType<typeof useRoomDataSync>;
  withoutMainTabPersist: (fn: () => void) => void;
  resetSearch: () => void;
  cancelReply: () => void;
  selectMember: (memberId: string) => Promise<void>;
  selectGroup: (group: MemberGroup | null) => Promise<void>;
  closeTerminalForMember: (memberId: string) => void;
};

export function useRoomResourceMutations(options: RoomResourceMutationsOptions) {
  const { t } = useI18n();
  const router = useRouter();
  const roomsStore = useRoomsStore();
  const channelsStore = useChannelsStore();
  const toasts = useToastsStore();

  const {
    active,
    mobile,
    currentRoomId,
    currentChannelId,
    requestScope,
    snapshot,
    currentChannel,
    orderedActiveChannels,
    activeAgents,
    orderedGroups,
    sending,
    activeMainTab,
    roomPanel,
    messageQueue,
    queueCursor,
    dataSync,
  } = options;
  const { selectedMemberId, target: detailTarget } = roomPanel;

  const channelCreateOpen = ref(false);
  const restoreTarget = ref<Channel>();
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

  const editingGroup = ref<MemberGroup>();
  const groupDialogOpen = ref(false);
  const newGroupParentId = ref<string | null>(null);
  const editingChannel = ref<Channel>();
  const deleteTarget = ref<ResourceDeleteTarget>();
  const groupRemovalPartial = ref<GroupRemovalPartial>();
  const saving = ref(false);
  const clearTarget = ref<Channel>();
  const clearing = ref(false);

  const {
    target: archiveTarget,
    busy: archiving,
    error: archiveError,
    partialResult: archivePartial,
    open: openArchive,
    close: closeArchive,
    confirm: confirmArchive,
  } = useChannelArchive(
    () => currentRoomId.value,
    () => currentChannelId.value,
    () => saving.value || sending.value || clearing.value,
  );

  const clearError = ref<MessageDescriptor | null>(null);
  const setupError = ref<MessageDescriptor | null>(null);
  const newMemberSessionId = ref<string>();
  const newMemberGroupId = ref<string>();

  const deleteGroupHasContents = computed(() => {
    if (deleteTarget.value?.kind !== "group") {
      return false;
    }
    const groupId = deleteTarget.value.node.id;
    return (
      orderedGroups.value.some((group) => group.parentGroupId === groupId) ||
      activeAgents.value.some((member) => member.groupId === groupId)
    );
  });
  const deleteLocked = ref(false);
  const memberDeleted = ref(false);
  const deleteSessionBindings = ref<SessionBinding[]>([]);
  const deleteRecoverySessionId = ref<string>();

  const sessions = ref<SessionCandidate[]>([]);
  const sessionsLoading = ref(false);
  const sessionsError = ref<MessageDescriptor | null>(null);
  let sessionsVersion = 0;
  let sessionsController: AbortController | undefined;

  const newSessionStorage = createNewSessionSelectionStorage();
  const setupRuntime = ref<AgentRuntime>(newSessionStorage.load().runtime ?? "codex");

  watch(requestScope, () => {
    groupDialogOpen.value = false;
  });

  watch(currentChannelId, () => {
    restoreTarget.value = undefined;
  });

  function invalidateSessions(): void {
    sessionsVersion++;
  }

  function abortSessionReads(): void {
    sessionsVersion++;
    sessionsController?.abort();
    sessionsLoading.value = false;
  }

  function resetChannelScopedState(): void {
    setupMode.value = undefined;
    editingMember.value = undefined;
    editingChannel.value = undefined;
    deleteTarget.value = undefined;
    clearTarget.value = undefined;
    clearError.value = null;
    sessionsVersion++;
    sessionsController?.abort();
    sessions.value = [];
    sessionsLoading.value = false;
    sessionsError.value = null;
  }

  function closeArchivedDialogs(): void {
    editingChannel.value = undefined;
    editingMember.value = undefined;
    setupMode.value = undefined;
    groupDialogOpen.value = false;
    if (clearTarget.value?.id === currentChannelId.value) {
      clearTarget.value = undefined;
    }
    if (deleteTarget.value?.kind !== "channel") {
      deleteTarget.value = undefined;
    }
  }

  function openChannelCreate(): void {
    if (!currentChannelId.value) {
      return;
    }
    channelCreateOpen.value = true;
  }

  function closeChannelCreate(): void {
    channelCreateOpen.value = false;
  }

  function closeChannelEdit(): void {
    editingChannel.value = undefined;
  }

  function openRestore(channel: Channel): void {
    restoreTarget.value = channel;
  }

  function closeRestore(): void {
    restoreTarget.value = undefined;
  }

  function closeSetup(): void {
    setupMode.value = undefined;
  }

  function closeMemberEdit(): void {
    editingMember.value = undefined;
  }

  function closeMemberGroup(): void {
    groupDialogOpen.value = false;
  }

  function closeDelete(): void {
    deleteTarget.value = undefined;
  }

  function closeClear(): void {
    clearTarget.value = undefined;
  }

  async function openCreatedChannel(channelId: string): Promise<void> {
    channelCreateOpen.value = false;
    toasts.success({ key: "notice.channelCreated" });
    if (!currentRoomId.value) {
      return;
    }
    await dataSync.selectChannel(channelId);
    activeMainTab.value = createdChannelMainTab(activeMainTab.value, mobile.value);
  }

  async function onRestored(channel: Channel): Promise<void> {
    restoreTarget.value = undefined;
    toasts.success({ key: "notice.channelRestored" });
    if (channel.id !== currentChannelId.value || channel.roomId !== currentRoomId.value) {
      return;
    }
    if (snapshot.value) {
      snapshot.value.status = "active";
      snapshot.value.archivedAt = null;
    }
    channelsStore.remember(channel.roomId, channel.id);
    await dataSync.loadRoom();
  }

  function openMemberSetup(groupId?: string): void {
    setupError.value = null;
    editingMember.value = undefined;
    deleteTarget.value = undefined;
    newMemberGroupId.value = groupId;
    const initialRuntime = newSessionStorage.load().runtime ?? "codex";
    setupRuntime.value = initialRuntime;
    setupMode.value = "member";
    newMemberSessionId.value = undefined;
    void loadSessions(initialRuntime);
  }

  async function loadSessions(runtime: AgentRuntime = setupRuntime.value): Promise<void> {
    if (!currentRoomId.value || !currentChannelId.value || !active.value) {
      return;
    }
    setupRuntime.value = runtime;
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const version = ++sessionsVersion;
    sessionsController?.abort();
    sessionsController = new AbortController();
    sessionsLoading.value = true;
    sessionsError.value = null;
    try {
      const result = await fetchRoomSessions(roomId, sessionsController.signal, channelId, runtime);
      if (version === sessionsVersion) {
        sessions.value = result;
      }
    } catch (caught) {
      if (version === sessionsVersion) {
        sessions.value = [];
        sessionsError.value = describeApiError(caught, "errors.sessionLoad");
      }
    } finally {
      if (version === sessionsVersion) {
        sessionsLoading.value = false;
      }
    }
  }

  async function saveSetup(action: () => Promise<void>, successMessage: string): Promise<void> {
    if (saving.value) {
      return;
    }
    saving.value = true;
    setupError.value = null;
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    try {
      await action();
      toasts.success({ key: successMessage });
      if (roomId === currentRoomId.value && channelId === currentChannelId.value) {
        setupMode.value = undefined;
        editingMember.value = undefined;
        editingChannel.value = undefined;
      }
    } catch (caught) {
      const message = describeApiError(caught, "errors.save");
      if (roomId === currentRoomId.value && channelId === currentChannelId.value) {
        setupError.value = message;
      }
      toasts.error(message);
    } finally {
      saving.value = false;
    }
  }

  function editChannel(channel: Channel): void {
    if (channel.isDefault) {
      return;
    }
    setupError.value = null;
    editingChannel.value = channel;
  }

  async function archiveChannel({ name, closeSession }: ChannelArchiveConfirm): Promise<void> {
    const target = archiveTarget.value;
    const archived = await confirmArchive(name, closeSession);
    if (archived) {
      toasts.success({ key: "notice.channelArchived" });
    }
    const current = currentChannel.value;
    if (
      !target ||
      current?.id !== target.id ||
      current.roomId !== target.roomId ||
      current.status !== "archived" ||
      (!archived && archivePartial.value?.channelId !== target.id)
    ) {
      return;
    }
    if (snapshot.value) {
      snapshot.value.status = current.status;
      snapshot.value.archivedAt = current.archivedAt ?? null;
    }
    channelsStore.retainArchived(current.roomId, current.id);
    await dataSync.loadRoom();
  }

  async function saveChannel(channelId: string, request: UpdateChannel): Promise<void> {
    if (!currentRoomId.value || channelsStore.channel(currentRoomId.value, channelId)?.isDefault) {
      return;
    }
    const roomId = currentRoomId.value;
    await saveSetup(async () => {
      await channelsStore.update(roomId, channelId, request);
    }, "notice.channelSaved");
  }

  function editMember(member: Member): void {
    setupError.value = null;
    deleteTarget.value = undefined;
    editingMember.value = member;
    setupMode.value = undefined;
  }

  function openMemberGroup(group?: MemberGroup, parentGroupId: string | null = null): void {
    if (saving.value) {
      return;
    }
    setupError.value = null;
    editingGroup.value = group;
    newGroupParentId.value = group ? null : parentGroupId;
    groupDialogOpen.value = true;
  }

  async function refreshMemberTreeMetadata(
    roomId: string,
    channelId: string,
    mutation?: MetadataMutationToken,
  ): Promise<boolean> {
    try {
      const metadata = mutation
        ? await dataSync.metadataLoader.loadPostMutation(roomId, channelId, mutation)
        : await dataSync.loadChannelMetadata(roomId, channelId, undefined, true);
      dataSync.applyResourceChange(metadata, channelId);
      return true;
    } catch {
      return false;
    }
  }

  async function saveMemberGroup(
    groupId: string | undefined,
    request: SaveMemberGroup,
  ): Promise<void> {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const scope = requestScope.value;
    if (!groupDialogOpen.value || saving.value || !roomId || !channelId || !scope) {
      return;
    }
    await saveSetup(async () => {
      const mutation = dataSync.metadataLoader.beginMutation(roomId, channelId);
      const savedGroup = await saveRoomMemberGroup(roomId, channelId, request, groupId);
      if (scope === requestScope.value) {
        groupDialogOpen.value = false;
      }
      try {
        dataSync.applyResourceChange(
          await dataSync.metadataLoader.loadPostMutation(roomId, channelId, mutation),
          channelId,
        );
      } catch (caught) {
        toasts.error(describeApiError(caught, "errors.roomLoad"));
        return;
      }
      if (groupId === undefined) {
        await nextTick();
        if (scope === requestScope.value) {
          const group = snapshot.value?.groups?.find((candidate) => candidate.id === savedGroup.id);
          if (group) {
            await options.selectGroup(group);
          }
        }
      }
    }, "groups.saved");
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

  async function moveGroupToParent(groupId: string, parentGroupId: string | null): Promise<void> {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const group = snapshot.value?.groups?.find((candidate) => candidate.id === groupId);
    if (
      !roomId ||
      !channelId ||
      !requestScope.value ||
      sending.value ||
      clearing.value ||
      !group ||
      group.parentGroupId === parentGroupId
    ) {
      return;
    }
    await saveSetup(async () => {
      const mutation = dataSync.metadataLoader.beginMutation(roomId, channelId);
      try {
        await updateRoomMemberGroup(roomId, channelId, groupId, { parentGroupId });
      } catch (caught) {
        await refreshMemberTreeMetadata(roomId, channelId);
        throw caught;
      }
      if (!(await refreshMemberTreeMetadata(roomId, channelId, mutation))) {
        toasts.error({ key: "groups.moveRefreshFailed" });
      }
    }, "groups.saved");
  }

  function openDelete(target: ResourceDeleteTarget): void {
    if (target.kind === "channel" && target.node.isDefault) {
      return;
    }
    setupMode.value = undefined;
    editingMember.value = undefined;
    setupError.value = null;
    deleteLocked.value = false;
    groupRemovalPartial.value = undefined;
    memberDeleted.value = false;
    deleteSessionBindings.value = [];
    deleteRecoverySessionId.value = undefined;
    deleteTarget.value = target;
  }

  function openClear(channel: Channel | undefined = currentChannel.value): void {
    if (
      !channel ||
      channel.status === "archived" ||
      clearing.value ||
      saving.value ||
      sending.value
    ) {
      return;
    }
    clearError.value = null;
    clearTarget.value = channel;
  }

  async function clearSelectedChannel(): Promise<void> {
    const roomId = currentRoomId.value;
    const target = clearTarget.value;
    if (!roomId || !target || target.roomId !== roomId || saving.value || sending.value) {
      return;
    }
    const targetChannelId = target.id;
    const isCurrent = targetChannelId === currentChannelId.value;
    clearing.value = true;
    saving.value = true;
    clearError.value = null;
    const version = isCurrent ? dataSync.cancelQueries() : dataSync.getLoadVersion();
    if (isCurrent) {
      messageQueue.cancel();
    }
    try {
      const result = await roomsStore.clear(roomId, targetChannelId);
      toasts.success({
        key: "notice.cleared",
        params: { messages: result.removedMessages, members: result.removedMembers },
      });
      if (currentRoomId.value !== roomId) {
        return;
      }
      clearTarget.value = undefined;
      if (!isCurrent || currentChannelId.value !== targetChannelId) {
        return;
      }
      options.withoutMainTabPersist(() => {
        roomPanel.reset(activeMainTab.value);
      });
      queueCursor.reset();
      messageQueue.reset();
      options.cancelReply();
      options.resetSearch();
      await dataSync.loadLatest();
    } catch (caught) {
      const message = describeApiError(caught, "errors.clear");
      if (currentRoomId.value === roomId && clearTarget.value?.id === targetChannelId) {
        clearError.value = message;
        if (isCurrent && currentChannelId.value === targetChannelId) {
          dataSync.startEvents(roomsStore.snapshotKey(roomId, targetChannelId), roomId, version);
          void messageQueue.refresh();
        }
      }
      toasts.error(message);
    } finally {
      clearing.value = false;
      saving.value = false;
    }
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

  async function deleteNode({ closeSession }: DeleteOptions): Promise<void> {
    if (
      saving.value ||
      deleteLocked.value ||
      sending.value ||
      clearing.value ||
      !currentRoomId.value ||
      !currentChannelId.value ||
      !deleteTarget.value
    ) {
      return;
    }
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const target = deleteTarget.value;
    const current = () =>
      deleteTarget.value === target &&
      roomId === currentRoomId.value &&
      channelId === currentChannelId.value;
    if (target.kind === "channel" && target.node.isDefault) {
      return;
    }
    saving.value = true;
    setupError.value = null;
    deleteSessionBindings.value = [];
    deleteRecoverySessionId.value = undefined;
    try {
      if (target.kind === "channel") {
        await channelsStore.remove(roomId, target.node.id);
        delete roomsStore.snapshots[roomsStore.snapshotKey(roomId, target.node.id)];
        if (currentRoomId.value === roomId) {
          deleteTarget.value = undefined;
          if (currentChannelId.value === target.node.id) {
            await router.replace({ name: "room-entry", params: { roomId } });
          } else if (
            detailTarget.value?.kind === "channel" &&
            detailTarget.value.id === target.node.id
          ) {
            roomPanel.closeDetails();
          }
        }
        toasts.success({ key: "notice.channelDeleted" });
        return;
      }
      if (target.kind === "group") {
        const mutation = dataSync.metadataLoader.beginMutation(roomId, channelId);
        await deleteRoomMemberGroup(roomId, channelId, target.node.id);
        if (current()) {
          deleteTarget.value = undefined;
          groupDialogOpen.value = false;
          if (detailTarget.value?.kind === "group" && detailTarget.value.id === target.node.id) {
            roomPanel.closeDetails();
          }
        }
        toasts.success({ key: "groups.deleted" });
        const metadata = await dataSync.metadataLoader.loadPostMutation(
          roomId,
          channelId,
          mutation,
        );
        dataSync.applyResourceChange(metadata, channelId);
        return;
      }
      const sessionId = target.kind === "member" ? target.node.sessionId : null;
      const result = await removeRoomMember(
        roomId,
        target.node.id,
        { closeSession, expectedSessionId: sessionId },
        channelId,
      );
      dataSync.applyResourceChange(result.metadata, channelId);
      toasts.success({
        key:
          result.sessionClose?.status === "not_found"
            ? "notice.memberDeletedSessionNotFound"
            : result.sessionClose
              ? "notice.memberDeletedAndClosed"
              : "notice.memberDeleted",
      });
      if (current()) {
        deleteTarget.value = undefined;
      }
    } catch (caught) {
      if (
        target.kind === "group" &&
        caught instanceof ApiClientError &&
        caught.groupRemovalPartial?.groupId === target.node.id
      ) {
        const message = describeApiError(caught, "errors.member_group_removal_partial");
        if (current()) {
          groupRemovalPartial.value = caught.groupRemovalPartial;
          deleteLocked.value = true;
          groupDialogOpen.value = false;
          setupError.value = message;
          void dataSync.loadRoom();
        } else {
          toasts.error(message);
        }
        return;
      }
      if (
        target.kind === "member" &&
        caught instanceof ApiClientError &&
        caught.outcome === "partial" &&
        caught.removedMember?.id === target.node.id
      ) {
        dataSync.applyResourceChange(caught.removedMember.metadata, channelId);
        const message = describeApiError(
          caught,
          isUnknownWrite(caught) ? "errors.sessionCloseUnknown" : "errors.sessionCloseFailed",
        );
        if (current()) {
          memberDeleted.value = true;
          deleteLocked.value = true;
          deleteSessionBindings.value = caught.bindings ?? [];
          deleteRecoverySessionId.value = caught.sessionId;
          setupError.value = message;
        } else {
          toasts.success({ key: "notice.memberDeleted" });
          toasts.error(message);
        }
        return;
      }
      const unknown =
        (target.kind === "member" || target.kind === "group") && isUnknownWrite(caught);
      const message = describeApiError(
        caught,
        unknown
          ? target.kind === "group"
            ? "errors.groupDeleteUnknown"
            : "errors.memberDeleteUnknown"
          : "errors.remove",
      );
      if (current()) {
        setupError.value = message;
        deleteLocked.value = unknown;
        deleteSessionBindings.value =
          caught instanceof ApiClientError ? (caught.bindings ?? []) : [];
        if (unknown) {
          void dataSync.loadRoom();
        }
      } else {
        toasts.error(message);
      }
    } finally {
      saving.value = false;
    }
  }

  return {
    channelCreateOpen,
    restoreTarget,
    setupMode,
    editingMember,
    editingLinkedSession,
    editingGroup,
    groupDialogOpen,
    newGroupParentId,
    editingChannel,
    deleteTarget,
    groupRemovalPartial,
    saving,
    clearTarget,
    clearing,
    archiveTarget,
    archiving,
    archiveError,
    archivePartial,
    openArchive,
    closeArchive,
    clearError,
    setupError,
    newMemberSessionId,
    newMemberGroupId,
    deleteGroupHasContents,
    deleteLocked,
    memberDeleted,
    deleteSessionBindings,
    deleteRecoverySessionId,
    sessions,
    sessionsLoading,
    sessionsError,
    invalidateSessions,
    abortSessionReads,
    resetChannelScopedState,
    closeArchivedDialogs,
    openChannelCreate,
    closeChannelCreate,
    closeChannelEdit,
    openRestore,
    closeRestore,
    closeSetup,
    closeMemberEdit,
    closeMemberGroup,
    closeDelete,
    closeClear,
    openCreatedChannel,
    onRestored,
    openMemberSetup,
    loadSessions,
    editChannel,
    archiveChannel,
    saveChannel,
    editMember,
    openMemberGroup,
    saveMemberGroup,
    moveMemberToGroup,
    moveGroupToParent,
    openDelete,
    openClear,
    clearSelectedChannel,
    saveNewMember,
    saveMember,
    deleteNode,
  };
}
