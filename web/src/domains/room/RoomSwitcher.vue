<template>
  <div ref="roomNavigation" class="room-navigation">
    <div class="room-navigation-rooms">
      <MobileRoomPicker
        v-if="mobile && !loading && !loadFailed"
        ref="mobilePicker"
        :rooms="rooms"
        :active-room-id="activeRoomId"
        :has-activity="roomHasActivity"
        @create="startCreate"
        @edit="startEdit"
        @remove="startDelete"
      />
      <div v-else-if="!loading && !loadFailed && rooms.length" class="project-tabs-bar">
        <div
          ref="tabsScroller"
          class="project-tabs-scroll"
          role="region"
          :aria-label="t('navigation.rooms')"
          @wheel="handleTabsWheel"
        >
          <VueDraggable
            v-model="rooms"
            tag="div"
            class="project-tabs-list"
            draggable=".project-tab-item"
            filter=".project-tab-more"
            :prevent-on-filter="false"
            direction="horizontal"
            :disabled="rooms.length <= 1 || Boolean(openMenuRoomId)"
            ghost-class="project-tab-drag-ghost"
            chosen-class="project-tab-drag-chosen"
            :animation="150"
          >
            <div
              v-for="room in rooms"
              :key="room.id"
              :data-room-id="room.id"
              class="project-tab-item"
              :class="{
                'is-current': activeRoomId === room.id,
                'is-menu-open': openMenuRoomId === room.id,
              }"
            >
              <button
                type="button"
                class="project-tab-select"
                :aria-current="activeRoomId === room.id ? 'page' : undefined"
                :aria-label="tabAriaLabel(room)"
                :title="projectDisplayPath(room) || room.name"
                aria-keyshortcuts="Alt+ArrowLeft Alt+ArrowRight"
                @click="selectRoom(room)"
                @keydown.alt.left.prevent.stop="moveRoom(room.id, -1)"
                @keydown.alt.right.prevent.stop="moveRoom(room.id, 1)"
              >
                <span
                  v-if="roomHasActivity(room.id)"
                  class="navigation-message-dot"
                  aria-hidden="true"
                />
                <span class="project-tab-name">{{ room.name }}</span>
              </button>
              <DropdownMenuRoot :modal="false" @update:open="setMenuOpen(room.id, $event)">
                <DropdownMenuTrigger as-child>
                  <button
                    type="button"
                    class="icon-button project-tab-more"
                    :aria-label="t('navigation.manageRoom', { name: room.name })"
                    :title="t('navigation.manageRoom', { name: room.name })"
                    @click.stop
                  >
                    <AppIcon name="more" />
                  </button>
                </DropdownMenuTrigger>
                <DropdownMenuPortal>
                  <DropdownMenuContent
                    class="room-switcher-menu"
                    :aria-label="t('navigation.manageRoom', { name: room.name })"
                    side="bottom"
                    align="end"
                    :side-offset="6"
                    :collision-padding="12"
                  >
                    <DropdownMenuItem class="room-menu-action" @select="startEdit(room)">
                      <AppIcon name="edit" />{{ t("navigation.edit") }}
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      class="room-menu-action room-menu-danger"
                      @select="startDelete(room)"
                    >
                      <AppIcon name="trash" />{{ t("common.delete") }}
                    </DropdownMenuItem>
                  </DropdownMenuContent>
                </DropdownMenuPortal>
              </DropdownMenuRoot>
            </div>
          </VueDraggable>
        </div>

        <button
          type="button"
          class="room-navigation-action project-switcher-add"
          :aria-label="t('navigation.createProject')"
          :title="t('navigation.createProject')"
          @click="startCreate"
        >
          <AppIcon name="plus" />
        </button>
      </div>
      <p v-else-if="loading" class="room-navigation-state" role="status">
        {{ t("common.loading") }}
      </p>
      <div v-else-if="!loadFailed" class="room-navigation-state">
        <span>{{ t("navigation.noProjects") }}</span>
        <button
          type="button"
          class="room-navigation-action"
          :aria-label="t('navigation.createProject')"
          :title="t('navigation.createProject')"
          @click="startCreate"
        >
          <AppIcon name="plus" />
        </button>
      </div>
    </div>
  </div>

  <AppDialog
    :open="overviewOpen"
    :title="t('navigation.projects')"
    :busy="false"
    content-class="project-overview-dialog"
    initial-focus="#project-overview-search-input"
    @update:open="overviewOpen = $event"
    @close="overviewOpen = false"
  >
    <div v-if="overviewOpen" class="project-overview-body">
      <div class="project-overview-search">
        <AppInput
          id="project-overview-search-input"
          v-model="searchQuery"
          :placeholder="t('navigation.searchProjectsPlaceholder')"
          :aria-label="t('navigation.searchProjects')"
          :clear-label="t('navigation.clearProjectSearch')"
          autocomplete="off"
          @keydown.enter.prevent="selectFirstFilteredRoom"
        />
      </div>

      <div v-if="filteredRooms.length" class="project-overview-list-wrap">
        <VueDraggable
          v-if="canDragReorder"
          v-model="rooms"
          tag="ul"
          class="project-overview-list"
          draggable=".project-overview-item"
          handle=".project-overview-grip"
          ghost-class="project-overview-drag-ghost"
          chosen-class="project-overview-drag-chosen"
          :animation="150"
        >
          <li
            v-for="room in rooms"
            :key="room.id"
            class="project-overview-item"
            :class="{ 'is-current': activeRoomId === room.id }"
          >
            <button
              type="button"
              class="project-overview-grip"
              :aria-label="t('navigation.reorderRoom', { name: room.name })"
              :title="t('navigation.reorderRoom', { name: room.name })"
              aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
              @keydown.alt.up.prevent.stop="moveRoom(room.id, -1)"
              @keydown.alt.down.prevent.stop="moveRoom(room.id, 1)"
            >
              <AppIcon name="grip" />
            </button>
            <button
              type="button"
              class="project-overview-choice"
              :aria-current="activeRoomId === room.id ? 'page' : undefined"
              :title="projectDisplayPath(room)"
              aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
              @click="selectRoom(room)"
              @keydown.alt.up.prevent.stop="moveRoom(room.id, -1)"
              @keydown.alt.down.prevent.stop="moveRoom(room.id, 1)"
            >
              <span class="project-overview-item-main">
                <span class="project-overview-item-name">{{ room.name }}</span>
                <span v-if="projectDisplayPath(room)" class="project-overview-item-path">{{
                  formatProjectPathSummary(projectDisplayPath(room))
                }}</span>
              </span>
              <span class="project-overview-status" aria-hidden="true">
                <AppIcon v-if="activeRoomId === room.id" name="check" />
                <span v-else-if="roomHasActivity(room.id)" class="navigation-message-dot" />
              </span>
            </button>
            <div class="project-overview-row-actions">
              <button
                type="button"
                class="icon-button project-overview-row-btn"
                :aria-label="`${t('navigation.edit')} ${room.name}`"
                :title="t('navigation.edit')"
                @click.stop="openEditFromOverview(room)"
              >
                <AppIcon name="edit" />
              </button>
              <button
                type="button"
                class="icon-button project-overview-row-btn is-danger"
                :aria-label="`${t('common.delete')} ${room.name}`"
                :title="t('common.delete')"
                @click.stop="openDeleteFromOverview(room)"
              >
                <AppIcon name="trash" />
              </button>
            </div>
          </li>
        </VueDraggable>
        <ul v-else class="project-overview-list">
          <li
            v-for="room in filteredRooms"
            :key="room.id"
            class="project-overview-item"
            :class="{ 'is-current': activeRoomId === room.id }"
          >
            <button
              type="button"
              class="project-overview-choice"
              :aria-current="activeRoomId === room.id ? 'page' : undefined"
              :title="projectDisplayPath(room)"
              @click="selectRoom(room)"
            >
              <span class="project-overview-item-main">
                <span class="project-overview-item-name">{{ room.name }}</span>
                <span v-if="projectDisplayPath(room)" class="project-overview-item-path">{{
                  formatProjectPathSummary(projectDisplayPath(room))
                }}</span>
              </span>
              <span class="project-overview-status" aria-hidden="true">
                <AppIcon v-if="activeRoomId === room.id" name="check" />
                <span v-else-if="roomHasActivity(room.id)" class="navigation-message-dot" />
              </span>
            </button>
            <div class="project-overview-row-actions">
              <button
                type="button"
                class="icon-button project-overview-row-btn"
                :aria-label="`${t('navigation.edit')} ${room.name}`"
                :title="t('navigation.edit')"
                @click.stop="openEditFromOverview(room)"
              >
                <AppIcon name="edit" />
              </button>
              <button
                type="button"
                class="icon-button project-overview-row-btn is-danger"
                :aria-label="`${t('common.delete')} ${room.name}`"
                :title="t('common.delete')"
                @click.stop="openDeleteFromOverview(room)"
              >
                <AppIcon name="trash" />
              </button>
            </div>
          </li>
        </ul>
      </div>
      <p v-else class="project-overview-empty" role="status">
        {{ t("navigation.noMatchingProjects") }}
      </p>

      <footer class="project-overview-footer">
        <button type="button" class="project-overview-create-btn" @click="openCreateFromOverview">
          <AppIcon name="plus" />
          <span>{{ t("navigation.createProject") }}</span>
        </button>
      </footer>
    </div>
  </AppDialog>

  <RoomSetupDialog
    :mode="roomDialogMode"
    :room="editingRoom"
    :saving="saving"
    :error="roomDialogError"
    @close="closeRoomDialog"
    @create-room="saveRoom"
    @update-room="renameRoom"
  />
  <RoomDeleteDialog
    :target="roomToDelete ? { kind: 'room', node: roomToDelete } : undefined"
    :saving="deleting"
    :error="deleteError"
    :locked="Boolean(roomDeletionPartial)"
    :room-deletion-partial="roomDeletionPartial"
    @close="closeDeleteDialog"
    @confirm="deleteRoom"
  />
</template>

<script setup lang="ts">
  import {
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
  import { useRoute, useRouter } from "vue-router";
  import { VueDraggable } from "vue-draggable-plus";
  import { useI18n } from "vue-i18n";
  import type { MessageDescriptor } from "@/i18n";

  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import { useStoredOrder } from "@/composables/useStoredOrder";
  import MobileRoomPicker from "@/domains/room/MobileRoomPicker.vue";
  import {
    filterProjects,
    formatProjectPathSummary,
    projectDisplayPath,
  } from "@/domains/room/projectDisplay";
  import RoomDeleteDialog from "@/domains/room/RoomDeleteDialog.vue";
  import { useRoomDeletion } from "@/domains/room/roomDeleteDialog";
  import RoomSetupDialog from "@/domains/room/RoomSetupDialog.vue";
  import {
    applyHorizontalTabWheel,
    scrollActiveRoomTabIntoView,
  } from "@/domains/room/roomTabNavigation";
  import { describeApiError } from "@/services/api";
  import { appCacheKey } from "@/services/cacheKeys";
  import type { CreateRoom, Room, UpdateRoom } from "@/services/roomApi";
  import { useChannelsStore } from "@/stores/channels";
  import { useNavigationActivity } from "@/stores/navigationActivity";
  import { useRoomsStore } from "@/stores/rooms";
  import { useToastsStore } from "@/stores/toasts";

  const { t } = useI18n();
  const route = useRoute();
  const router = useRouter();
  const roomNavigation = ref<HTMLElement>();
  const tabsScroller = ref<HTMLElement>();
  const mobilePicker = ref<InstanceType<typeof MobileRoomPicker>>();
  const mobileQuery =
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia("(max-width: 720px)")
      : undefined;
  const mobile = ref(mobileQuery?.matches ?? false);
  function syncViewport(): void {
    mobile.value = mobileQuery?.matches ?? false;
    if (mobile.value) {
      overviewOpen.value = false;
      openMenuRoomId.value = undefined;
    }
  }
  const roomsStore = useRoomsStore();
  const activity = useNavigationActivity();
  const activeRoomId = computed(() =>
    route.params.roomId
      ? String(route.params.roomId)
      : route.name === "channel"
        ? roomsStore.recentRoomId
        : undefined,
  );
  const roomHasActivity = (roomId: string) =>
    roomId !== activeRoomId.value && activity.unread.has(roomId);
  const channelsStore = useChannelsStore();
  const { orderedItems: rooms, moveItem: moveRoom } = useStoredOrder(
    () => appCacheKey("rooms-order"),
    () => roomsStore.rooms,
  );
  const toasts = useToastsStore();
  const loading = ref(false);
  const saving = ref(false);
  const overviewOpen = ref(false);
  const openMenuRoomId = ref<string>();
  const searchQuery = ref("");
  const loadFailed = computed(() => roomsStore.loadFailed && roomsStore.rooms.length === 0);
  const filteredRooms = computed(() => filterProjects(rooms.value, searchQuery.value));
  const canDragReorder = computed(
    () => searchQuery.value.trim().length === 0 && rooms.value.length > 1,
  );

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
    removeRoom: (roomId, options) => roomsStore.remove(roomId, options),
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

  function tabAriaLabel(room: Room): string {
    return roomHasActivity(room.id) ? `${room.name} · ${t("navigation.newMessages")}` : room.name;
  }

  function setMenuOpen(roomId: string, open: boolean): void {
    if (open) {
      openMenuRoomId.value = roomId;
    } else if (openMenuRoomId.value === roomId) {
      openMenuRoomId.value = undefined;
    }
  }

  function handleTabsWheel(event: WheelEvent): void {
    applyHorizontalTabWheel(tabsScroller.value, event);
  }

  watch(overviewOpen, (open) => {
    if (open) {
      searchQuery.value = "";
    }
  });

  watch(
    [activeRoomId, mobile, loading, loadFailed, () => rooms.value.length],
    ([, isMobile, isLoading, isFailed, count]) => {
      if (isMobile || isLoading || isFailed || count === 0) {
        return;
      }
      void nextTick(() => {
        scrollActiveRoomTabIntoView(tabsScroller.value, activeRoomId.value);
      });
    },
    { immediate: true },
  );

  function handleGlobalKeydown(event: KeyboardEvent): void {
    if (
      (event.metaKey || event.ctrlKey) &&
      !event.altKey &&
      !event.shiftKey &&
      event.key.toLowerCase() === "k"
    ) {
      if (loading.value || loadFailed.value) {
        return;
      }
      event.preventDefault();
      if (mobile.value) {
        mobilePicker.value?.openSheet();
      } else if (rooms.value.length > 0) {
        overviewOpen.value = !overviewOpen.value;
      } else {
        void startCreate();
      }
    }
  }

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
    overviewOpen.value = false;
    void router.push({
      name: "room-entry",
      params: { roomId: room.id },
    });
  }

  function selectFirstFilteredRoom(): void {
    const first = filteredRooms.value[0];
    if (first) {
      selectRoom(first);
    }
  }

  function openCreateFromOverview(): void {
    overviewOpen.value = false;
    void startCreate();
  }

  function openEditFromOverview(room: Room): void {
    overviewOpen.value = false;
    startEdit(room);
  }

  function openDeleteFromOverview(room: Room): void {
    overviewOpen.value = false;
    void startDelete(room);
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

  onMounted(() => {
    mobileQuery?.addEventListener("change", syncViewport);
    window.addEventListener("keydown", handleGlobalKeydown);
    void load();
  });
  onBeforeUnmount(() => {
    mobileQuery?.removeEventListener("change", syncViewport);
    window.removeEventListener("keydown", handleGlobalKeydown);
  });
  watch(
    () => roomsStore.createOpen,
    (open) => {
      if (open) {
        createError.value = null;
      }
    },
  );
</script>

<style scoped>
  .project-tabs-bar {
    display: flex;
    align-items: center;
    gap: 2px;
    flex: 1 1 auto;
    height: 100%;
    min-width: 0;
    overflow: hidden;
  }
  .project-tabs-scroll {
    flex: 0 1 auto;
    height: 100%;
    min-width: 0;
    overflow-x: auto;
    overflow-y: hidden;
    scrollbar-width: none;
    -ms-overflow-style: none;
  }
  .project-tabs-scroll::-webkit-scrollbar {
    display: none;
  }
  .project-tabs-list {
    display: inline-flex;
    align-items: stretch;
    gap: 0;
    height: 100%;
    min-width: max-content;
  }
  .project-tab-item {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 1px;
    flex: none;
    max-width: 196px;
    height: 100%;
    padding: 0 2px 0 8px;
    border: 0;
    border-radius: 0;
    background: transparent;
    color: hsl(var(--muted-foreground));
    cursor: pointer;
    transition: color 120ms ease;
  }
  .project-tab-item::before {
    content: "";
    position: absolute;
    inset: 10px 2px;
    border-radius: var(--radius-sm);
    background: transparent;
    pointer-events: none;
    transition: background-color 120ms ease;
  }
  .project-tab-item::after {
    content: "";
    position: absolute;
    left: 8px;
    right: 12px;
    bottom: 0;
    height: 2px;
    border-radius: 2px 2px 0 0;
    background: transparent;
    pointer-events: none;
    transition: background-color 140ms ease;
  }
  .project-tab-item:hover {
    color: hsl(var(--foreground));
  }
  .project-tab-item:hover::before {
    background: hsl(var(--muted) / 0.75);
  }
  .project-tab-item.is-current {
    color: hsl(var(--primary));
  }
  .project-tab-item.is-current::after {
    background: hsl(var(--primary));
  }
  .project-tab-item.is-current:hover::before {
    background: hsl(var(--primary) / 0.08);
  }
  .project-tab-select {
    position: relative;
    z-index: 1;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex: 1 1 auto;
    min-width: 0;
    height: 100%;
    padding: 0;
    border: 0;
    background: transparent;
    color: inherit;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 600;
    text-align: left;
    cursor: inherit;
  }
  .project-tab-select:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -8px;
    border-radius: 4px;
  }
  .project-tab-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .project-tab-more {
    position: relative;
    z-index: 1;
    flex: none;
    width: 16px;
    height: 22px;
    border-radius: 4px;
    opacity: 0;
    pointer-events: none;
    transition:
      opacity 120ms ease,
      background-color 120ms ease,
      color 120ms ease;
  }
  .project-tab-more :deep(svg) {
    width: 13px;
    height: 13px;
  }
  .project-tab-item:hover .project-tab-more,
  .project-tab-item:focus-within .project-tab-more,
  .project-tab-item.is-menu-open .project-tab-more {
    opacity: 1;
    pointer-events: auto;
  }
  @media (hover: none), (pointer: coarse) {
    .project-tab-more {
      opacity: 1;
      pointer-events: auto;
    }
  }
  .project-tab-drag-ghost {
    opacity: 0.4;
  }
  .project-tab-drag-ghost::before {
    background: hsl(var(--primary) / 0.1);
  }
  .project-tab-drag-chosen {
    cursor: pointer;
  }
  .project-switcher-add {
    width: 30px;
    height: 30px;
    border: 0;
    border-radius: var(--radius-sm);
  }
  .project-switcher-add:hover {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }
</style>

<style>
  .app-dialog.project-overview-dialog {
    width: min(460px, calc(100vw - 24px));
  }
  .project-overview-body {
    display: flex;
    flex-direction: column;
    max-height: min(440px, calc(100dvh - 140px));
  }
  .project-overview-search {
    flex-shrink: 0;
    margin-bottom: 8px;
  }
  .project-overview-list-wrap {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
  }
  .project-overview-list {
    display: grid;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .project-overview-item {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    padding: 2px 4px;
    border-radius: 6px;
  }
  .project-overview-item:hover {
    background: hsl(var(--muted) / 0.7);
  }
  .project-overview-item.is-current {
    background: var(--selection-background);
  }
  .project-overview-grip {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 20px;
    height: 32px;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: hsl(var(--muted-foreground));
    cursor: grab;
    opacity: 0.45;
  }
  .project-overview-item:hover .project-overview-grip,
  .project-overview-grip:focus-visible {
    opacity: 1;
  }
  .project-overview-grip svg {
    width: 14px;
    height: 14px;
  }
  .project-overview-choice {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: 1 1 auto;
    min-width: 0;
    min-height: 36px;
    padding: 4px 6px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--foreground));
    text-align: left;
  }
  .project-overview-item-main {
    display: grid;
    gap: 1px;
    flex: 1 1 auto;
    min-width: 0;
  }
  .project-overview-item-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 500;
  }
  .project-overview-item.is-current .project-overview-item-name {
    color: hsl(var(--primary));
  }
  .project-overview-item-path {
    display: none;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .project-overview-item:hover .project-overview-item-path,
  .project-overview-item:focus-within .project-overview-item-path {
    display: block;
  }
  .project-overview-status {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 16px;
    height: 16px;
    color: hsl(var(--primary));
  }
  .project-overview-status svg {
    width: 15px;
    height: 15px;
  }
  .project-overview-row-actions {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    flex: none;
    opacity: 0;
    transition: opacity 120ms ease;
  }
  .project-overview-item:hover .project-overview-row-actions,
  .project-overview-item:focus-within .project-overview-row-actions {
    opacity: 1;
  }
  @media (hover: none), (pointer: coarse) {
    .project-overview-item-path {
      display: block;
    }
    .project-overview-row-actions {
      opacity: 1;
    }
  }
  .project-overview-row-btn {
    width: 28px;
    height: 28px;
  }
  .project-overview-row-btn svg {
    width: 14px;
    height: 14px;
  }
  .project-overview-row-btn.is-danger:hover {
    color: hsl(var(--destructive));
    background: hsl(var(--destructive) / 0.1);
  }
  .project-overview-drag-ghost {
    opacity: 0.35;
    background: hsl(var(--primary) / 0.1);
  }
  .project-overview-drag-chosen .project-overview-grip {
    cursor: grabbing;
  }
  .project-overview-empty {
    margin: 16px 8px;
    text-align: center;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .project-overview-footer {
    flex-shrink: 0;
    margin-top: 8px;
    padding-top: 8px;
    border-top: 1px solid hsl(var(--border));
  }
  .project-overview-create-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    width: 100%;
    min-height: 36px;
    padding: 6px 10px;
    border: 1px dashed hsl(var(--border));
    border-radius: 6px;
    background: transparent;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 500;
  }
  .project-overview-create-btn:hover {
    border-color: hsl(var(--primary) / 0.5);
    background: hsl(var(--primary) / 0.06);
    color: hsl(var(--primary));
  }
  .project-overview-create-btn svg {
    width: 15px;
    height: 15px;
  }
</style>
