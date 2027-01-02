import { ref, type ComputedRef, type Ref } from "vue";

import type { MetadataMutationToken } from "@/domains/room/roomMetadataLoader";
import { useChannelMutations } from "@/domains/room/useChannelMutations";
import { useMemberGroupMutations } from "@/domains/room/useMemberGroupMutations";
import { useMemberMutations } from "@/domains/room/useMemberMutations";
import type { useMessageQueue } from "@/domains/room/useMessageQueue";
import { useResourceDelete, type ResourceDeleteTarget } from "@/domains/room/useResourceDelete";
import type { useRoomDataSync } from "@/domains/room/useRoomDataSync";
import type { RoomMainTab, useRoomPanel } from "@/domains/room/useRoomPanel";
import { useSessionCandidateLoader } from "@/domains/room/useSessionCandidateLoader";
import type { MessageDescriptor } from "@/i18n";
import { describeApiError } from "@/services/api";
import type { Channel } from "@/services/channelApi";
import type { Member, MemberGroup, RoomSnapshot } from "@/services/roomApi";
import { useToastsStore } from "@/stores/toasts";

export type { ResourceDeleteTarget };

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
  closeActivityForMember: (memberId: string) => void;
  defaultNewChannelName?: () => string;
  onChannelCreated?: (channelId: string) => void;
};

export function useRoomResourceMutations(options: RoomResourceMutationsOptions) {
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

  const saving = ref(false);
  const setupError = ref<MessageDescriptor | null>(null);
  let clearSetupDialogs = (): void => {};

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
        clearSetupDialogs();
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

  const sessionLoader = useSessionCandidateLoader({
    active,
    currentRoomId,
    currentChannelId,
  });

  const channelMutations = useChannelMutations({
    mobile,
    currentRoomId,
    currentChannelId,
    snapshot,
    currentChannel,
    sending,
    saving,
    setupError,
    activeMainTab,
    roomPanel,
    messageQueue,
    queueCursor,
    dataSync,
    withoutMainTabPersist: options.withoutMainTabPersist,
    resetSearch: options.resetSearch,
    cancelReply: options.cancelReply,
    saveSetup,
    defaultNewChannelName: options.defaultNewChannelName,
    onChannelCreated: options.onChannelCreated,
  });

  const groupMutations = useMemberGroupMutations({
    currentRoomId,
    currentChannelId,
    requestScope,
    snapshot,
    sending,
    clearing: channelMutations.clearing,
    saving,
    setupError,
    dataSync,
    saveSetup,
    refreshMemberTreeMetadata,
    selectGroup: options.selectGroup,
  });

  let clearDeleteTarget = (): void => {};

  const memberMutations = useMemberMutations({
    currentRoomId,
    currentChannelId,
    requestScope,
    snapshot,
    orderedActiveChannels,
    activeAgents,
    sending,
    clearing: channelMutations.clearing,
    saving,
    setupError,
    selectedMemberId: roomPanel.selectedMemberId,
    dataSync,
    sessionLoader,
    saveSetup,
    refreshMemberTreeMetadata,
    selectMember: options.selectMember,
    closeActivityForMember: options.closeActivityForMember,
    clearDeleteTarget: () => clearDeleteTarget(),
  });

  const resourceDelete = useResourceDelete({
    currentRoomId,
    currentChannelId,
    activeAgents,
    orderedGroups,
    sending,
    clearing: channelMutations.clearing,
    saving,
    setupError,
    roomPanel,
    dataSync,
    onBeforeOpenDelete: () => {
      memberMutations.setupMode.value = undefined;
      memberMutations.editingMember.value = undefined;
      channelMutations.cancelInlineRename();
    },
    onCloseGroupDialog: () => {
      groupMutations.groupDialogOpen.value = false;
    },
  });

  clearDeleteTarget = () => {
    resourceDelete.deleteTarget.value = undefined;
  };

  clearSetupDialogs = () => {
    memberMutations.setupMode.value = undefined;
    memberMutations.editingMember.value = undefined;
    channelMutations.editingChannel.value = undefined;
  };

  function resetChannelScopedState(): void {
    memberMutations.setupMode.value = undefined;
    memberMutations.editingMember.value = undefined;
    channelMutations.editingChannel.value = undefined;
    if (channelMutations.inlineRenamingChannelId.value !== currentChannelId.value) {
      channelMutations.cancelInlineRename();
    }
    if (!resourceDelete.channelDeletionPartial.value) {
      resourceDelete.deleteTarget.value = undefined;
    }
    channelMutations.clearTarget.value = undefined;
    channelMutations.clearError.value = null;
    sessionLoader.resetSessions();
  }

  function clearRoomDeleteState(): void {
    resourceDelete.closeDelete();
  }

  function closeArchivedDialogs(): void {
    memberMutations.editingMember.value = undefined;
    memberMutations.setupMode.value = undefined;
    groupMutations.groupDialogOpen.value = false;
    if (channelMutations.inlineRenamingChannelId.value === currentChannelId.value) {
      channelMutations.cancelInlineRename();
    }
    if (channelMutations.clearTarget.value?.id === currentChannelId.value) {
      channelMutations.clearTarget.value = undefined;
    }
    if (resourceDelete.deleteTarget.value?.kind !== "channel") {
      resourceDelete.deleteTarget.value = undefined;
    }
  }

  return {
    channelCreateOpen: channelMutations.channelCreateOpen,
    channelCreatePrefill: channelMutations.channelCreatePrefill,
    creatingChannel: channelMutations.creatingChannel,
    inlineRenamingChannelId: channelMutations.inlineRenamingChannelId,
    inlineRenameSaving: channelMutations.inlineRenameSaving,
    restoreTarget: channelMutations.restoreTarget,
    setupMode: memberMutations.setupMode,
    editingMember: memberMutations.editingMember,
    editingLinkedSession: memberMutations.editingLinkedSession,
    editingGroup: groupMutations.editingGroup,
    groupDialogOpen: groupMutations.groupDialogOpen,
    newGroupParentId: groupMutations.newGroupParentId,
    editingChannel: channelMutations.editingChannel,
    deleteTarget: resourceDelete.deleteTarget,
    channelDeletionPartial: resourceDelete.channelDeletionPartial,
    groupRemovalPartial: resourceDelete.groupRemovalPartial,
    saving,
    clearTarget: channelMutations.clearTarget,
    clearing: channelMutations.clearing,
    archiveTarget: channelMutations.archiveTarget,
    archiving: channelMutations.archiving,
    archiveError: channelMutations.archiveError,
    archivePartial: channelMutations.archivePartial,
    openArchive: channelMutations.openArchive,
    closeArchive: channelMutations.closeArchive,
    clearError: channelMutations.clearError,
    setupError,
    newMemberSessionId: memberMutations.newMemberSessionId,
    newMemberGroupId: memberMutations.newMemberGroupId,
    deleteGroupHasContents: resourceDelete.deleteGroupHasContents,
    deleteLocked: resourceDelete.deleteLocked,
    memberDeleted: resourceDelete.memberDeleted,
    deleteSessionBindings: resourceDelete.deleteSessionBindings,
    deleteRecoverySessionId: resourceDelete.deleteRecoverySessionId,
    sessions: sessionLoader.sessions,
    sessionsLoading: sessionLoader.sessionsLoading,
    sessionsError: sessionLoader.sessionsError,
    invalidateSessions: sessionLoader.invalidateSessions,
    abortSessionReads: sessionLoader.abortSessionReads,
    resetChannelScopedState,
    clearRoomDeleteState,
    closeArchivedDialogs,
    openChannelCreate: channelMutations.openChannelCreate,
    quickCreateChannel: channelMutations.quickCreateChannel,
    commitInlineRename: channelMutations.commitInlineRename,
    cancelInlineRename: channelMutations.cancelInlineRename,
    closeChannelCreate: channelMutations.closeChannelCreate,
    closeChannelEdit: channelMutations.closeChannelEdit,
    openRestore: channelMutations.openRestore,
    closeRestore: channelMutations.closeRestore,
    closeSetup: memberMutations.closeSetup,
    closeMemberEdit: memberMutations.closeMemberEdit,
    closeMemberGroup: groupMutations.closeMemberGroup,
    closeDelete: resourceDelete.closeDelete,
    closeClear: channelMutations.closeClear,
    openCreatedChannel: channelMutations.openCreatedChannel,
    onRestored: channelMutations.onRestored,
    openMemberSetup: memberMutations.openMemberSetup,
    loadSessions: sessionLoader.loadSessions,
    editChannel: channelMutations.editChannel,
    archiveChannel: channelMutations.archiveChannel,
    saveChannel: channelMutations.saveChannel,
    editMember: memberMutations.editMember,
    openMemberGroup: groupMutations.openMemberGroup,
    saveMemberGroup: groupMutations.saveMemberGroup,
    moveMemberToGroup: memberMutations.moveMemberToGroup,
    toggleMemberHostingMode: memberMutations.toggleMemberHostingMode,
    moveGroupToParent: groupMutations.moveGroupToParent,
    openDelete: resourceDelete.openDelete,
    openClear: channelMutations.openClear,
    clearSelectedChannel: channelMutations.clearSelectedChannel,
    saveNewMember: memberMutations.saveNewMember,
    saveMember: memberMutations.saveMember,
    deleteNode: resourceDelete.deleteNode,
  };
}
