import { computed, nextTick, ref, watch, type ComputedRef } from "vue";
import { useRouter } from "vue-router";

import { useOrderedItems } from "@/composables/useStoredOrder";
import { useRoomDeletion } from "@/domains/room/roomDeleteDialog";
import type { MessageDescriptor } from "@/i18n";
import { describeApiError } from "@/services/api";
import type { CreateRoom, Room, UpdateRoom } from "@/services/roomApi";
import { useChannelsStore } from "@/stores/channels";
import { useRoomsStore } from "@/stores/rooms";
import { useToastsStore } from "@/stores/toasts";
import { useUiOrderStore } from "@/stores/uiOrder";

export type UseRoomCrudOptions = {
  activeRoomId: ComputedRef<string | undefined>;
};

export function useRoomCrud(options: UseRoomCrudOptions) {
  const { activeRoomId } = options;
  const router = useRouter();
  const roomsStore = useRoomsStore();
  const channelsStore = useChannelsStore();
  const uiOrderStore = useUiOrderStore();
  const toasts = useToastsStore();

  const { orderedItems: rooms, moveItem: moveRoom } = useOrderedItems(
    () => uiOrderStore.rooms,
    (ids) => uiOrderStore.setRoomOrder(ids),
    () => roomsStore.rooms,
  );

  const loading = ref(false);
  const saving = ref(false);
  const loadFailed = computed(() => roomsStore.loadFailed && roomsStore.rooms.length === 0);

  const createError = ref<MessageDescriptor | null>(null);
  const editingRoom = ref<Room>();
  const renameError = ref<MessageDescriptor | null>(null);

  const {
    target: roomToDelete,
    deleting,
    error: deleteError,
    partial: roomDeletionPartial,
    open: openDeleteDialog,
    close: closeDeleteDialog,
    confirm: deleteRoom,
  } = useRoomDeletion({
    removeRoom: (roomId, deleteOptions) => roomsStore.remove(roomId, deleteOptions),
    isActiveRoom: (roomId) => activeRoomId.value === roomId,
    onAfterActiveRoomDeleted: async () => {
      const nextRoom = rooms.value[0];
      await router.replace(
        nextRoom
          ? {
              name: "room-entry",
              params: { roomId: nextRoom.id },
            }
          : { name: "room" },
      );
    },
    onRoomDeleted: () => {
      toasts.success({ key: "notice.roomDeleted" });
    },
  });

  const roomDialogMode = computed(() =>
    roomsStore.createOpen || editingRoom.value ? "room" : undefined,
  );
  const roomDialogError = computed(() =>
    editingRoom.value ? renameError.value : createError.value,
  );

  watch(
    () => roomsStore.createOpen,
    (open) => {
      if (open) {
        createError.value = null;
      }
    },
  );

  async function load(): Promise<void> {
    loading.value = true;
    try {
      await roomsStore.load();
    } catch {
      // RoomPage surfaces the central reload prompt when initial room loading fails.
    } finally {
      loading.value = false;
    }
  }

  function selectRoom(room: Room): void {
    void router.push({
      name: "room-entry",
      params: { roomId: room.id },
    });
  }

  async function startCreate(): Promise<void> {
    editingRoom.value = undefined;
    renameError.value = null;
    await nextTick();
    roomsStore.createOpen = true;
  }

  async function saveRoom(request: CreateRoom): Promise<void> {
    if (saving.value) {
      return;
    }
    saving.value = true;
    createError.value = null;
    try {
      const room = await roomsStore.create(request);
      roomsStore.createOpen = false;
      toasts.success({ key: "notice.roomCreated" });
      await router.push({
        name: "room-entry",
        params: { roomId: room.id },
      });
    } catch (caught) {
      createError.value = describeApiError(caught, "errors.create");
      toasts.error(createError.value);
    } finally {
      saving.value = false;
    }
  }

  function startEdit(room: Room): void {
    renameError.value = null;
    editingRoom.value = room;
  }

  async function renameRoom(request: UpdateRoom): Promise<void> {
    const room = editingRoom.value;
    if (!room || saving.value) {
      return;
    }
    saving.value = true;
    renameError.value = null;
    try {
      const updated = await roomsStore.update(room.id, request);
      if (updated.workspacePath !== room.workspacePath) {
        await channelsStore.load(room.id, true);
      }
      editingRoom.value = undefined;
      toasts.success({ key: "notice.roomRenamed" });
    } catch (caught) {
      renameError.value = describeApiError(caught, "errors.save");
      toasts.error(renameError.value);
    } finally {
      saving.value = false;
    }
  }

  function closeRoomDialog(): void {
    roomsStore.createOpen = false;
    editingRoom.value = undefined;
    renameError.value = null;
  }

  async function startDelete(room: Room): Promise<void> {
    await nextTick();
    openDeleteDialog(room);
  }

  return {
    rooms,
    moveRoom,
    loading,
    saving,
    loadFailed,
    editingRoom,
    roomDialogMode,
    roomDialogError,
    roomToDelete,
    deleting,
    deleteError,
    roomDeletionPartial,
    closeDeleteDialog,
    deleteRoom,
    load,
    selectRoom,
    startCreate,
    saveRoom,
    startEdit,
    renameRoom,
    closeRoomDialog,
    startDelete,
  };
}
