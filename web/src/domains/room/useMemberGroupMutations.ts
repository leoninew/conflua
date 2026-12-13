import { nextTick, ref, watch, type ComputedRef, type Ref } from "vue";

import type { MetadataMutationToken } from "@/domains/room/roomMetadataLoader";
import type { useRoomDataSync } from "@/domains/room/useRoomDataSync";
import type { MessageDescriptor } from "@/i18n";
import { describeApiError } from "@/services/api";
import {
  saveRoomMemberGroup,
  updateRoomMemberGroup,
  type MemberGroup,
  type RoomSnapshot,
  type SaveMemberGroup,
} from "@/services/roomApi";
import { useToastsStore } from "@/stores/toasts";

export type MemberGroupMutationsOptions = {
  currentRoomId: Ref<string | undefined>;
  currentChannelId: Ref<string | undefined>;
  requestScope: ComputedRef<string | undefined>;
  snapshot: ComputedRef<RoomSnapshot | undefined>;
  sending: Ref<boolean>;
  clearing: Ref<boolean>;
  saving: Ref<boolean>;
  setupError: Ref<MessageDescriptor | null>;
  dataSync: ReturnType<typeof useRoomDataSync>;
  saveSetup: (action: () => Promise<void>, successMessage: string) => Promise<void>;
  refreshMemberTreeMetadata: (
    roomId: string,
    channelId: string,
    mutation?: MetadataMutationToken,
  ) => Promise<boolean>;
  selectGroup: (group: MemberGroup | null) => Promise<void>;
};

export function useMemberGroupMutations(options: MemberGroupMutationsOptions) {
  const toasts = useToastsStore();

  const {
    currentRoomId,
    currentChannelId,
    requestScope,
    snapshot,
    sending,
    clearing,
    saving,
    setupError,
    dataSync,
    saveSetup,
    refreshMemberTreeMetadata,
  } = options;

  const editingGroup = ref<MemberGroup>();
  const groupDialogOpen = ref(false);
  const newGroupParentId = ref<string | null>(null);

  watch(requestScope, () => {
    groupDialogOpen.value = false;
  });

  function openMemberGroup(group?: MemberGroup, parentGroupId: string | null = null): void {
    if (saving.value) {
      return;
    }
    setupError.value = null;
    editingGroup.value = group;
    newGroupParentId.value = group ? null : parentGroupId;
    groupDialogOpen.value = true;
  }

  function closeMemberGroup(): void {
    groupDialogOpen.value = false;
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

  return {
    editingGroup,
    groupDialogOpen,
    newGroupParentId,
    openMemberGroup,
    closeMemberGroup,
    saveMemberGroup,
    moveGroupToParent,
  };
}
