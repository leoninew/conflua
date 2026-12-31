import { ref, watch, type ComputedRef, type Ref } from "vue";

import type { ChannelArchiveConfirm } from "@/domains/channel/ChannelArchiveDialog.vue";
import { useChannelArchive } from "@/domains/channel/useChannelArchive";
import type { useMessageQueue } from "@/domains/room/useMessageQueue";
import type { useRoomDataSync } from "@/domains/room/useRoomDataSync";
import {
  createdChannelMainTab,
  type RoomMainTab,
  type useRoomPanel,
} from "@/domains/room/useRoomPanel";
import type { MessageDescriptor } from "@/i18n";
import { describeApiError } from "@/services/api";
import type { Channel, UpdateChannel } from "@/services/channelApi";
import type { RoomSnapshot } from "@/services/roomApi";
import { useChannelsStore } from "@/stores/channels";
import { useRoomsStore } from "@/stores/rooms";
import { useToastsStore } from "@/stores/toasts";

export type ChannelMutationsOptions = {
  mobile: Ref<boolean>;
  currentRoomId: Ref<string | undefined>;
  currentChannelId: Ref<string | undefined>;
  snapshot: ComputedRef<RoomSnapshot | undefined>;
  currentChannel: ComputedRef<Channel | undefined>;
  sending: Ref<boolean>;
  saving: Ref<boolean>;
  setupError: Ref<MessageDescriptor | null>;
  activeMainTab: Ref<RoomMainTab>;
  roomPanel: ReturnType<typeof useRoomPanel>;
  messageQueue: ReturnType<typeof useMessageQueue>;
  queueCursor: ReturnType<ReturnType<typeof useMessageQueue>["followEvents"]>;
  dataSync: ReturnType<typeof useRoomDataSync>;
  withoutMainTabPersist: (fn: () => void) => void;
  resetSearch: () => void;
  cancelReply: () => void;
  saveSetup: (action: () => Promise<void>, successMessage: string) => Promise<void>;
};

export function useChannelMutations(options: ChannelMutationsOptions) {
  const roomsStore = useRoomsStore();
  const channelsStore = useChannelsStore();
  const toasts = useToastsStore();

  const {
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
    saveSetup,
  } = options;

  const channelCreateOpen = ref(false);
  const restoreTarget = ref<Channel>();
  const editingChannel = ref<Channel>();
  const clearTarget = ref<Channel>();
  const clearing = ref(false);
  const clearError = ref<MessageDescriptor | null>(null);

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

  watch(currentChannelId, () => {
    restoreTarget.value = undefined;
  });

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
      dataSync.loadedQueryKey.value = dataSync.currentQueryKey.value;
      dataSync.loadError.value = null;
      dataSync.startEvents(roomsStore.snapshotKey(roomId, targetChannelId), roomId, version);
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

  return {
    channelCreateOpen,
    restoreTarget,
    editingChannel,
    clearTarget,
    clearing,
    clearError,
    archiveTarget,
    archiving,
    archiveError,
    archivePartial,
    openArchive,
    closeArchive,
    openChannelCreate,
    closeChannelCreate,
    closeChannelEdit,
    openRestore,
    closeRestore,
    closeClear,
    openCreatedChannel,
    onRestored,
    editChannel,
    archiveChannel,
    saveChannel,
    openClear,
    clearSelectedChannel,
  };
}
