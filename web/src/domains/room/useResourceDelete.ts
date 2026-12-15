import { computed, ref, type ComputedRef, type Ref } from "vue";
import { useRouter } from "vue-router";

import type { DeleteOptions, DeleteTarget } from "@/domains/room/RoomDeleteDialog.vue";
import type { useRoomDataSync } from "@/domains/room/useRoomDataSync";
import type { useRoomPanel } from "@/domains/room/useRoomPanel";
import type { MessageDescriptor } from "@/i18n";
import {
  ApiClientError,
  describeApiError,
  isUnknownWrite,
  type ChannelDeletionPartial,
  type GroupRemovalPartial,
  type SessionBinding,
} from "@/services/api";
import {
  deleteRoomMemberGroup,
  removeRoomMember,
  type Member,
  type MemberGroup,
} from "@/services/roomApi";
import { useChannelsStore } from "@/stores/channels";
import { useRoomsStore } from "@/stores/rooms";
import { useToastsStore } from "@/stores/toasts";

export type ResourceDeleteTarget = Exclude<DeleteTarget, { kind: "room" }>;

export type ResourceDeleteOptions = {
  currentRoomId: Ref<string | undefined>;
  currentChannelId: Ref<string | undefined>;
  activeAgents: ComputedRef<Member[]>;
  orderedGroups: ComputedRef<MemberGroup[]>;
  sending: Ref<boolean>;
  clearing: Ref<boolean>;
  saving: Ref<boolean>;
  setupError: Ref<MessageDescriptor | null>;
  roomPanel: ReturnType<typeof useRoomPanel>;
  dataSync: ReturnType<typeof useRoomDataSync>;
  onBeforeOpenDelete: () => void;
  onCloseGroupDialog: () => void;
};

export function useResourceDelete(options: ResourceDeleteOptions) {
  const router = useRouter();
  const roomsStore = useRoomsStore();
  const channelsStore = useChannelsStore();
  const toasts = useToastsStore();

  const {
    currentRoomId,
    currentChannelId,
    activeAgents,
    orderedGroups,
    sending,
    clearing,
    saving,
    setupError,
    roomPanel,
    dataSync,
  } = options;
  const { target: detailTarget } = roomPanel;

  const deleteTarget = ref<ResourceDeleteTarget>();
  const channelDeletionPartial = ref<ChannelDeletionPartial>();
  const groupRemovalPartial = ref<GroupRemovalPartial>();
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

  function openDelete(target: ResourceDeleteTarget): void {
    if (target.kind === "channel" && target.node.isDefault) {
      return;
    }
    options.onBeforeOpenDelete();
    setupError.value = null;
    deleteLocked.value = false;
    channelDeletionPartial.value = undefined;
    groupRemovalPartial.value = undefined;
    memberDeleted.value = false;
    deleteSessionBindings.value = [];
    deleteRecoverySessionId.value = undefined;
    deleteTarget.value = target;
  }

  function closeDelete(): void {
    deleteTarget.value = undefined;
    channelDeletionPartial.value = undefined;
  }

  async function deleteNode({
    closeSession,
    removeWorktree,
    deleteBranch,
    forceDeleteBranch,
  }: DeleteOptions): Promise<void> {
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
        await channelsStore.remove(roomId, target.node.id, {
          closeSession,
          ...(removeWorktree !== undefined ? { removeWorktree } : {}),
          ...(deleteBranch !== undefined ? { deleteBranch } : {}),
          ...(forceDeleteBranch !== undefined ? { forceDeleteBranch } : {}),
        });
        delete roomsStore.snapshots[roomsStore.snapshotKey(roomId, target.node.id)];
        if (currentRoomId.value === roomId) {
          deleteTarget.value = undefined;
          channelDeletionPartial.value = undefined;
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
          options.onCloseGroupDialog();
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
        target.kind === "channel" &&
        caught instanceof ApiClientError &&
        caught.channelDeletionPartial?.channelId === target.node.id
      ) {
        delete roomsStore.snapshots[roomsStore.snapshotKey(roomId, target.node.id)];
        const message = describeApiError(caught, "errors.channel_delete_partial");
        if (current()) {
          channelDeletionPartial.value = caught.channelDeletionPartial;
          deleteLocked.value = true;
          setupError.value = message;
          if (currentChannelId.value === target.node.id) {
            await router.replace({ name: "room-entry", params: { roomId } });
          } else if (
            detailTarget.value?.kind === "channel" &&
            detailTarget.value.id === target.node.id
          ) {
            roomPanel.closeDetails();
          }
        } else {
          toasts.error(message);
        }
        return;
      }
      if (
        target.kind === "group" &&
        caught instanceof ApiClientError &&
        caught.groupRemovalPartial?.groupId === target.node.id
      ) {
        const message = describeApiError(caught, "errors.member_group_removal_partial");
        if (current()) {
          groupRemovalPartial.value = caught.groupRemovalPartial;
          deleteLocked.value = true;
          options.onCloseGroupDialog();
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
    deleteTarget,
    channelDeletionPartial,
    groupRemovalPartial,
    deleteGroupHasContents,
    deleteLocked,
    memberDeleted,
    deleteSessionBindings,
    deleteRecoverySessionId,
    openDelete,
    closeDelete,
    deleteNode,
  };
}
