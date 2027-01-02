<template>
  <div ref="roomNavigation" class="room-navigation">
    <div class="room-navigation-rooms">
      <MobileRoomPicker
        v-if="mobile && !loading && !loadFailed"
        ref="mobilePicker"
        :rooms="rooms"
        :active-room-id="activeRoomId"
        :has-activity="roomHasActivity"
        :has-unread="roomHasUnread"
        :has-any-unread="hasAnyUnread"
        :collapsed-room-ids="effectiveCollapsedRoomIds"
        :can-collapse-room="canCollapseTab"
        @select="handleSelectRoom"
        @create="startCreate"
        @edit="startEdit"
        @collapse="handleCollapseRoom"
        @uncollapse="handleUncollapseRoom"
        @remove="startDelete"
        @mark-read="handleMarkRoomRead"
        @mark-all-read="handleMarkAllRead"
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
            v-model="visibleRooms"
            tag="div"
            class="project-tabs-list"
            draggable=".project-tab-item:not(.is-direct)"
            filter=".project-tab-more"
            :prevent-on-filter="false"
            direction="horizontal"
            :disabled="!canDragTabs"
            ghost-class="project-tab-drag-ghost"
            chosen-class="project-tab-drag-chosen"
            :animation="150"
          >
            <div
              v-for="room in visibleRooms"
              :key="room.id"
              :data-room-id="room.id"
              class="project-tab-item"
              :class="{
                'is-direct': isDirectRoom(room),
                'is-current': activeRoomId === room.id,
                'is-menu-open': openMenuRoomId === room.id,
              }"
              @contextmenu="handleTabContextMenu($event, room)"
            >
              <button
                type="button"
                class="project-tab-select"
                :aria-current="activeRoomId === room.id ? 'page' : undefined"
                :aria-label="tabAriaLabel(room)"
                :title="projectDisplayPath(room) || roomLabel(room)"
                :aria-keyshortcuts="isDirectRoom(room) ? undefined : 'Alt+ArrowLeft Alt+ArrowRight'"
                @click="handleSelectRoom(room)"
                @keydown.alt.left.prevent.stop="moveVisibleTab(room.id, -1)"
                @keydown.alt.right.prevent.stop="moveVisibleTab(room.id, 1)"
              >
                <span
                  v-if="roomHasActivity(room.id)"
                  class="navigation-message-dot"
                  aria-hidden="true"
                />
                <span class="project-tab-name">{{ roomLabel(room) }}</span>
                <span
                  v-if="roomHasDraft(room.id)"
                  class="project-tab-draft-badge"
                  :title="t('navigation.hasDraft')"
                  aria-hidden="true"
                >
                  <AppIcon name="edit" />
                </span>
              </button>
              <DropdownMenuRoot
                v-if="tabMenuEntries(room).length > 0"
                :modal="false"
                @update:open="setMenuOpen(room.id, $event)"
              >
                <DropdownMenuTrigger as-child>
                  <button
                    type="button"
                    class="icon-button project-tab-more"
                    :aria-label="t('navigation.manageRoom', { name: roomLabel(room) })"
                    :title="t('navigation.manageRoom', { name: roomLabel(room) })"
                    @pointerdown="skipMenuCloseAutoFocus = true"
                    @keydown="skipMenuCloseAutoFocus = false"
                    @click.stop
                  >
                    <AppIcon name="more" />
                  </button>
                </DropdownMenuTrigger>
                <DropdownMenuPortal>
                  <DropdownMenuContent
                    class="room-switcher-menu"
                    :aria-label="t('navigation.manageRoom', { name: roomLabel(room) })"
                    side="bottom"
                    align="end"
                    :side-offset="6"
                    :collision-padding="12"
                    @close-auto-focus="handleMenuCloseAutoFocus"
                  >
                    <template
                      v-for="(entry, entryIndex) in tabMenuEntries(room)"
                      :key="entry.kind === 'separator' ? `sep-${entryIndex}` : entry.key"
                    >
                      <DropdownMenuSeparator
                        v-if="entry.kind === 'separator'"
                        class="context-menu-separator"
                      />
                      <DropdownMenuItem
                        v-else
                        class="room-menu-action"
                        :class="{ 'room-menu-danger': entry.tone === 'destructive' }"
                        :disabled="entry.disabled"
                        @select="runRoomAction(entry.key, room)"
                      >
                        <AppIcon :name="entry.icon" />{{ t(entry.labelKey) }}
                      </DropdownMenuItem>
                    </template>
                  </DropdownMenuContent>
                </DropdownMenuPortal>
              </DropdownMenuRoot>
            </div>
          </VueDraggable>
        </div>

        <AppTooltip
          :text="t('navigation.openProjectSwitcher')"
          :shortcut="switchProjectShortcutKeys"
        >
          <button
            type="button"
            class="room-navigation-action project-switcher-overview"
            :aria-label="t('navigation.openProjectSwitcher')"
            :aria-keyshortcuts="switchProjectAriaKeyshortcuts"
            :aria-expanded="overviewOpen"
            @click="overviewOpen = true"
          >
            <AppIcon name="layout-grid" />
            <span
              v-if="hasCollapsedActivity"
              class="navigation-message-dot project-switcher-overview-dot"
              aria-hidden="true"
            />
          </button>
        </AppTooltip>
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

  <RoomOverviewDialog
    v-model:open="overviewOpen"
    v-model:rooms="rooms"
    :active-room-id="activeRoomId"
    :has-activity="roomHasActivity"
    :has-unread="roomHasUnread"
    :has-any-unread="hasAnyUnread"
    :can-open-workspace="canOpenLocalWorkspace"
    :collapsed-room-ids="effectiveCollapsedRoomIds"
    :can-collapse-room="canCollapseTab"
    @select="handleSelectRoom"
    @create="startCreate"
    @edit="startEdit"
    @collapse="handleCollapseRoom"
    @uncollapse="handleUncollapseRoom"
    @delete="startDelete"
    @mark-read="handleMarkRoomRead"
    @mark-all-read="handleMarkAllRead"
    @open-explorer="handleOpenRoomExplorer"
    @open-terminal="handleOpenRoomTerminal"
    @open-editor="handleOpenRoomEditor"
    @move="handleMoveRoomFromOverview"
  />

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
    DropdownMenuSeparator,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
  import { useRoute } from "vue-router";
  import { VueDraggable } from "vue-draggable-plus";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import MobileRoomPicker from "@/domains/room/MobileRoomPicker.vue";
  import {
    displayRoomName,
    isDirectRoom,
    omitRoomMenuEntries,
    pinDirectRoomsFirst,
    projectDisplayPath,
  } from "@/domains/room/projectDisplay";
  import RoomDeleteDialog from "@/domains/room/RoomDeleteDialog.vue";
  import RoomOverviewDialog from "@/domains/room/RoomOverviewDialog.vue";
  import {
    buildRoomActions,
    buildRoomContextMenuItems,
    type RoomActionKey,
    type RoomMenuEntry,
  } from "@/domains/room/roomActions";
  import RoomSetupDialog from "@/domains/room/RoomSetupDialog.vue";
  import {
    canCollapseRoom,
    mergeVisibleRoomOrder,
    moveVisibleRoomOrder,
    nextRoomAfterCollapse,
    resolveVisibleRooms,
  } from "@/domains/room/roomTabCollapse";
  import {
    applyHorizontalTabWheel,
    scrollActiveRoomTabIntoView,
  } from "@/domains/room/roomTabNavigation";
  import { useRoomCrud } from "@/domains/room/useRoomCrud";
  import { onContextMenuOpen, openContextMenuFromEvent } from "@/services/contextMenu";
  import {
    canOpenLocalDesktopWorkspace,
    openWorkspaceInEditor,
    openWorkspaceInExplorer,
    openWorkspaceInTerminal,
    type DesktopWorkspaceOpenResult,
  } from "@/services/desktopShellUx";
  import {
    formatAriaKeyshortcuts,
    formatShortcutKeys,
    useKeyboardShortcut,
  } from "@/services/keyboardShortcuts";
  import type { Room } from "@/services/roomApi";
  import { hasRoomDraft } from "@/stores/messageDrafts";
  import { useNavigationActivity } from "@/stores/navigationActivity";
  import { useRoomsStore } from "@/stores/rooms";
  import { useToastsStore } from "@/stores/toasts";
  import { useUiOrderStore } from "@/stores/uiOrder";

  const { t } = useI18n();
  const route = useRoute();
  const roomsStore = useRoomsStore();
  const uiOrderStore = useUiOrderStore();
  const activity = useNavigationActivity();
  const toasts = useToastsStore();

  const roomNavigation = ref<HTMLElement>();
  const tabsScroller = ref<HTMLElement>();
  const mobilePicker = ref<InstanceType<typeof MobileRoomPicker>>();
  const overviewOpen = ref(false);
  const openMenuRoomId = ref<string>();
  const collapsingRoomId = ref<string>();

  const mobileQuery =
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia("(max-width: 720px)")
      : undefined;
  const mobile = ref(mobileQuery?.matches ?? false);
  const canOpenLocalWorkspace = computed(() => canOpenLocalDesktopWorkspace.value && !mobile.value);

  function syncViewport(): void {
    mobile.value = mobileQuery?.matches ?? false;
    if (mobile.value) {
      overviewOpen.value = false;
      openMenuRoomId.value = undefined;
    }
  }

  const activeRoomId = computed(() =>
    route.params.roomId
      ? String(route.params.roomId)
      : route.name === "channel"
        ? roomsStore.recentRoomId
        : undefined,
  );
  const roomHasActivity = (roomId: string) =>
    roomId !== activeRoomId.value && activity.unread.has(roomId);
  const roomHasUnread = (roomId: string) => activity.unread.has(roomId);
  const hasAnyUnread = computed(() => activity.unread.size > 0);
  const roomHasDraft = (roomId: string) => roomId !== activeRoomId.value && hasRoomDraft(roomId);

  const {
    rooms,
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
    startEdit: startEditRoom,
    renameRoom,
    closeRoomDialog,
    startDelete,
  } = useRoomCrud({ activeRoomId });

  function startEdit(room: Room): void {
    if (isDirectRoom(room)) {
      return;
    }
    startEditRoom(room);
  }

  const roomLabel = (room: Room) => displayRoomName(room, t);
  const canDragTabs = computed(
    () =>
      visibleRooms.value.filter((room) => !isDirectRoom(room)).length > 1 && !openMenuRoomId.value,
  );
  const collapsedRoomSet = computed(() => new Set(uiOrderStore.collapsedRooms));
  const visibleRooms = computed<Room[]>({
    get: () =>
      resolveVisibleRooms(
        rooms.value,
        collapsedRoomSet.value,
        activeRoomId.value,
        collapsingRoomId.value,
      ),
    set: (nextVisible) => {
      rooms.value = mergeVisibleRoomOrder(rooms.value, nextVisible);
    },
  });
  const effectiveCollapsedRoomIds = computed(() => {
    const visibleIds = new Set(visibleRooms.value.map((room) => room.id));
    return new Set(rooms.value.filter((room) => !visibleIds.has(room.id)).map((room) => room.id));
  });
  const hasCollapsedActivity = computed(() =>
    rooms.value.some(
      (room) => effectiveCollapsedRoomIds.value.has(room.id) && roomHasActivity(room.id),
    ),
  );

  function canCollapseTab(roomId: string): boolean {
    return canCollapseRoom(
      rooms.value,
      collapsedRoomSet.value,
      activeRoomId.value,
      roomId,
      collapsingRoomId.value,
    );
  }

  function moveVisibleTab(roomId: string, delta: -1 | 1): void {
    const next = moveVisibleRoomOrder(rooms.value, visibleRooms.value, roomId, delta);
    if (next) {
      rooms.value = next;
    }
  }

  function handleMoveRoomFromOverview(roomId: string, delta: -1 | 1): void {
    const ordered = pinDirectRoomsFirst(rooms.value);
    const next = moveVisibleRoomOrder(ordered, ordered, roomId, delta);
    if (next) {
      rooms.value = next;
    }
  }

  function handleCollapseRoom(room: Room): void {
    skipMenuCloseAutoFocus = true;
    if (isDirectRoom(room) || !canCollapseTab(room.id)) {
      return;
    }
    if (activeRoomId.value === room.id) {
      const next = nextRoomAfterCollapse(visibleRooms.value, room.id);
      if (!next) {
        return;
      }
      collapsingRoomId.value = room.id;
      uiOrderStore.collapseRoom(room.id);
      selectRoom(next);
      return;
    }
    uiOrderStore.collapseRoom(room.id);
  }

  function handleUncollapseRoom(room: Room): void {
    if (collapsingRoomId.value === room.id) {
      collapsingRoomId.value = undefined;
    }
    uiOrderStore.uncollapseRoom(room.id);
  }

  function tabAriaLabel(room: Room): string {
    const label = roomLabel(room);
    const notes: string[] = [];
    if (roomHasActivity(room.id)) {
      notes.push(t("navigation.newMessages"));
    }
    if (roomHasDraft(room.id)) {
      notes.push(t("navigation.hasDraft"));
    }
    return notes.length ? `${label} · ${notes.join(" · ")}` : label;
  }

  let skipMenuCloseAutoFocus = false;

  function setMenuOpen(roomId: string, open: boolean): void {
    if (open) {
      openMenuRoomId.value = roomId;
    } else if (openMenuRoomId.value === roomId) {
      openMenuRoomId.value = undefined;
    }
  }

  function handleMenuCloseAutoFocus(event: Event): void {
    if (!skipMenuCloseAutoFocus) {
      return;
    }
    skipMenuCloseAutoFocus = false;
    event.preventDefault();
  }

  function handleEditRoom(room: Room): void {
    skipMenuCloseAutoFocus = true;
    startEdit(room);
  }

  function handleMarkRoomRead(room: Room): void {
    skipMenuCloseAutoFocus = true;
    activity.markRoomRead(room.id);
  }

  function handleMarkAllRead(): void {
    activity.markAllRead();
  }

  function handleDeleteRoom(room: Room): void {
    skipMenuCloseAutoFocus = true;
    if (isDirectRoom(room)) {
      return;
    }
    void startDelete(room);
  }

  function reportWorkspaceOpenFailure(result: DesktopWorkspaceOpenResult): void {
    if (result.status === "ok") {
      return;
    }
    if (result.status === "missing_path" || result.status === "not_found") {
      toasts.error({ key: "desktopShell.openPathMissing" });
      return;
    }
    if (result.status === "unsupported" && result.code === "terminal_unavailable") {
      toasts.error({ key: "desktopShell.openTerminalUnavailable" });
      return;
    }
    if (result.status === "unsupported" && result.code === "editor_unavailable") {
      toasts.error({ key: "externalEditor.unavailable" });
      return;
    }
    toasts.error({ key: "desktopShell.openFailed" });
  }

  async function openRoomWorkspace(
    room: Room,
    opener: (roomId: string) => Promise<DesktopWorkspaceOpenResult>,
  ): Promise<void> {
    try {
      const result = await opener(room.id);
      reportWorkspaceOpenFailure(result);
    } catch {
      toasts.error({ key: "desktopShell.openFailed" });
    }
  }

  function handleOpenRoomExplorer(room: Room): void {
    void openRoomWorkspace(room, openWorkspaceInExplorer);
  }

  function handleOpenRoomTerminal(room: Room): void {
    void openRoomWorkspace(room, openWorkspaceInTerminal);
  }

  function handleOpenRoomEditor(room: Room): void {
    void openRoomWorkspace(room, (roomId) => openWorkspaceInEditor({ roomId, channelId: null }));
  }

  function tabActionParams(room: Room) {
    return {
      room,
      hasUnread: roomHasUnread(room.id),
      canOpenWorkspace: canOpenLocalWorkspace.value,
      collapsed: false,
      canCollapse: canCollapseTab(room.id),
      showCollapseAction: !isDirectRoom(room),
    };
  }

  function tabMenuEntries(room: Room): RoomMenuEntry[] {
    return omitRoomMenuEntries(buildRoomActions(tabActionParams(room)), room);
  }

  function runRoomAction(actionKey: RoomActionKey, room: Room): void {
    switch (actionKey) {
      case "markRead":
        handleMarkRoomRead(room);
        return;
      case "edit":
        handleEditRoom(room);
        return;
      case "collapse":
        handleCollapseRoom(room);
        return;
      case "uncollapse":
        handleUncollapseRoom(room);
        return;
      case "openExplorer":
        handleOpenRoomExplorer(room);
        return;
      case "openTerminal":
        handleOpenRoomTerminal(room);
        return;
      case "openEditor":
        handleOpenRoomEditor(room);
        return;
      case "delete":
        handleDeleteRoom(room);
        return;
    }
  }

  function handleTabContextMenu(event: MouseEvent, room: Room): void {
    const items = omitRoomMenuEntries(
      buildRoomContextMenuItems({
        ...tabActionParams(room),
        t,
        onAction: (key) => runRoomAction(key, room),
      }),
      room,
    );
    if (!items.some((item) => item.kind !== "separator")) {
      return;
    }
    openContextMenuFromEvent(event, {
      ariaLabel: t("navigation.manageRoom", { name: roomLabel(room) }),
      items,
    });
  }

  function handleTabsWheel(event: WheelEvent): void {
    applyHorizontalTabWheel(tabsScroller.value, event);
  }

  function handleSelectRoom(room: Room): void {
    overviewOpen.value = false;
    if (collapsingRoomId.value === room.id) {
      collapsingRoomId.value = undefined;
    }
    uiOrderStore.uncollapseRoom(room.id);
    selectRoom(room);
  }

  watch(
    [activeRoomId, () => uiOrderStore.collapsedRooms],
    ([currentRoomId]) => {
      if (collapsingRoomId.value && currentRoomId !== collapsingRoomId.value) {
        collapsingRoomId.value = undefined;
      }
      if (
        currentRoomId &&
        currentRoomId !== collapsingRoomId.value &&
        collapsedRoomSet.value.has(currentRoomId)
      ) {
        uiOrderStore.uncollapseRoom(currentRoomId);
      }
    },
    { immediate: true },
  );

  watch(
    [activeRoomId, mobile, loading, loadFailed, () => visibleRooms.value.length],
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

  const switchProjectShortcutKeys = computed(() => formatShortcutKeys("switch-project"));
  const switchProjectAriaKeyshortcuts = computed(() => formatAriaKeyshortcuts("switch-project"));

  useKeyboardShortcut(
    "switch-project",
    () => {
      if (rooms.value.length > 0) {
        overviewOpen.value = !overviewOpen.value;
      } else {
        void startCreate();
      }
    },
    {
      enabled: () => !mobile.value && !loading.value && !loadFailed.value,
      allowWhenModalOpen: () => overviewOpen.value,
    },
  );

  let stopContextMenuOpen: (() => void) | undefined;

  onMounted(() => {
    mobileQuery?.addEventListener("change", syncViewport);
    stopContextMenuOpen = onContextMenuOpen(() => {
      openMenuRoomId.value = undefined;
    });
    void load();
  });
  onBeforeUnmount(() => {
    mobileQuery?.removeEventListener("change", syncViewport);
    stopContextMenuOpen?.();
    stopContextMenuOpen = undefined;
  });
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
    outline: none;
  }
  .project-tab-select:focus-visible {
    outline: none;
  }
  .project-tab-item:has(> .project-tab-select:focus-visible)::before {
    box-shadow: inset 0 0 0 1px hsl(var(--muted-foreground) / 0.7);
  }
  .project-tab-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .project-tab-draft-badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    color: hsl(var(--muted-foreground) / 0.72);
  }
  .project-tab-draft-badge :deep(svg) {
    width: 12px;
    height: 12px;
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
      color 120ms ease;
  }
  .project-tab-more:is(:hover, :focus-visible, [data-state="open"]):not(:disabled) {
    background: transparent;
    color: hsl(var(--foreground));
  }
  .project-tab-item.is-current .project-tab-more {
    color: hsl(var(--primary) / 0.72);
  }
  .project-tab-item.is-current
    .project-tab-more:is(:hover, :focus-visible, [data-state="open"]):not(:disabled) {
    background: transparent;
    color: hsl(var(--primary));
  }
  .project-tab-more :deep(svg) {
    width: 13px;
    height: 13px;
  }
  .project-tab-item:hover .project-tab-more,
  .project-tab-item:has(:focus-visible) .project-tab-more,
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
  .project-switcher-overview {
    position: relative;
    width: 30px;
    height: 30px;
    border: 0;
    border-radius: var(--radius-sm);
  }
  .project-switcher-overview-dot {
    position: absolute;
    top: 4px;
    right: 4px;
  }
  .project-switcher-overview:hover {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }
</style>
