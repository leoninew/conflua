<template>
  <AppDialog
    :open="open"
    :title="t('navigation.projects')"
    :busy="false"
    content-class="project-overview-dialog"
    initial-focus="#project-overview-search-input"
    @update:open="emit('update:open', $event)"
    @close="emit('update:open', false)"
  >
    <div v-if="open" class="project-overview-body">
      <div v-if="rooms.length > 0" class="project-overview-toolbar">
        <div class="project-overview-search">
          <AppInput
            id="project-overview-search-input"
            v-model="searchQuery"
            :placeholder="t('navigation.searchProjectsPlaceholder')"
            :aria-label="t('navigation.searchProjects')"
            :clear-label="t('navigation.clearProjectSearch')"
            :aria-controls="displayedRooms.length ? listboxId : undefined"
            :aria-activedescendant="activeDescendantId"
            autocomplete="off"
            @keydown="handleSearchKeydown"
          />
        </div>
        <ProjectSortMenu
          v-if="showSortTrigger"
          variant="desktop"
          :open="sortMenuOpen"
          :sort-preference="sortPreference"
          :is-custom-sort="isCustomSort"
          :show-collapsed="showCollapsed"
          :collapsed-count="collapsedCount"
          :has-hidden-collapsed-activity="hasHiddenCollapsedActivity"
          @update:open="setSortMenuOpen"
          @select-mode="handleSelectSortMode"
          @toggle-unread-first="handleToggleUnreadFirst"
          @toggle-show-collapsed="handleToggleShowCollapsed"
        />
      </div>

      <p class="sr-only" role="status" aria-live="polite">{{ sortAnnouncement }}</p>

      <div
        v-if="displayedRooms.length"
        ref="listWrapRef"
        class="project-overview-list-wrap"
        :class="{ 'is-keyboard-nav': keyboardNavActive }"
        @keydown="handleListKeydown"
        @pointermove="handleListPointerMove"
      >
        <VueDraggable
          v-if="canDragReorder"
          :id="listboxId"
          v-model="draggableRooms"
          tag="ul"
          role="listbox"
          class="project-overview-list"
          draggable=".project-overview-item:not(.is-direct)"
          handle=".project-overview-grip"
          ghost-class="project-overview-drag-ghost"
          chosen-class="project-overview-drag-chosen"
          :animation="150"
        >
          <RoomOverviewItem
            v-for="(room, index) in displayedRooms"
            :key="room.id"
            :choice-id="optionId(room.id)"
            :data-overview-index="index"
            :room="room"
            :active="activeRoomId === room.id"
            :highlighted="highlightedIndex === index"
            :keyboard-highlighted="keyboardNavActive && highlightedIndex === index"
            :has-activity="hasActivity(room.id)"
            :has-unread="roomHasUnread(room.id)"
            :can-open-workspace="canOpenWorkspace"
            :collapsed="effectiveCollapsedSet.has(room.id)"
            :can-collapse="canCollapseRoom ? canCollapseRoom(room.id) : false"
            :show-collapse-action="Boolean(collapsedRoomIds)"
            :menu-open="openMenuRoomId === room.id"
            :draggable="!isDirectRoom(room)"
            @update:menu-open="(isOpen) => setMenuOpen(room.id, isOpen)"
            @mouseenter="highlightedIndex = index"
            @select="selectFromOverview(room)"
            @mark-read="triggerMarkRead(room)"
            @edit="openEditFromOverview(room)"
            @collapse="triggerCollapse(room)"
            @uncollapse="triggerUncollapse(room)"
            @delete="openDeleteFromOverview(room)"
            @open-explorer="openExplorerFromOverview(room)"
            @open-terminal="openTerminalFromOverview(room)"
            @open-editor="openEditorFromOverview(room)"
            @move="(delta) => handleMoveRoom(room.id, delta)"
          />
        </VueDraggable>
        <ul v-else :id="listboxId" role="listbox" class="project-overview-list">
          <RoomOverviewItem
            v-for="(room, index) in displayedRooms"
            :key="room.id"
            :choice-id="optionId(room.id)"
            :data-overview-index="index"
            :room="room"
            :active="activeRoomId === room.id"
            :highlighted="highlightedIndex === index"
            :keyboard-highlighted="keyboardNavActive && highlightedIndex === index"
            :has-activity="hasActivity(room.id)"
            :has-unread="roomHasUnread(room.id)"
            :can-open-workspace="canOpenWorkspace"
            :collapsed="effectiveCollapsedSet.has(room.id)"
            :can-collapse="canCollapseRoom ? canCollapseRoom(room.id) : false"
            :show-collapse-action="Boolean(collapsedRoomIds)"
            :menu-open="openMenuRoomId === room.id"
            @update:menu-open="(isOpen) => setMenuOpen(room.id, isOpen)"
            @mouseenter="highlightedIndex = index"
            @select="selectFromOverview(room)"
            @mark-read="triggerMarkRead(room)"
            @edit="openEditFromOverview(room)"
            @collapse="triggerCollapse(room)"
            @uncollapse="triggerUncollapse(room)"
            @delete="openDeleteFromOverview(room)"
            @open-explorer="openExplorerFromOverview(room)"
            @open-terminal="openTerminalFromOverview(room)"
            @open-editor="openEditorFromOverview(room)"
          />
        </ul>
      </div>
      <p v-else-if="rooms.length > 0" class="project-overview-empty" role="status">
        {{ t("navigation.noMatchingProjects") }}
      </p>
      <p v-else class="project-overview-empty" role="status">
        {{ t("navigation.noProjects") }}
      </p>

      <footer class="project-overview-footer">
        <button
          v-if="showMarkAllRead"
          type="button"
          class="project-overview-mark-all-btn"
          :aria-label="t('navigation.markAllRead')"
          :title="t('navigation.markAllRead')"
          @click="emit('markAllRead')"
        >
          <AppIcon name="check-check" />
          <span>{{ t("navigation.markAllRead") }}</span>
        </button>
        <button type="button" class="project-overview-create-btn" @click="openCreateFromOverview">
          <AppIcon name="plus" />
          <span>{{ t("navigation.createProject") }}</span>
        </button>
      </footer>
    </div>
  </AppDialog>
</template>

<script setup lang="ts">
  import { computed, nextTick, onBeforeUnmount, onMounted, ref, useId, watch } from "vue";
  import { VueDraggable } from "vue-draggable-plus";
  import { useI18n } from "vue-i18n";

  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import {
    projectSortModeLabelKey,
    sortProjects,
    useMobileProjectSort,
    type MobileProjectSortMode,
  } from "@/domains/room/mobileProjectSort";
  import { isDirectRoom, pinDirectRoomsFirst } from "@/domains/room/projectDisplay";
  import ProjectSortMenu from "@/domains/room/ProjectSortMenu.vue";
  import RoomOverviewItem from "@/domains/room/RoomOverviewItem.vue";
  import {
    mergeVisibleRoomOrder,
    moveVisibleRoomOrder,
    normalizeEffectiveCollapsedRoomIds,
    resolveMobilePickerRooms,
  } from "@/domains/room/roomTabCollapse";
  import { onContextMenuOpen } from "@/services/contextMenu";
  import type { Room } from "@/services/roomApi";

  const props = defineProps<{
    open: boolean;
    rooms: Room[];
    activeRoomId?: string;
    hasActivity: (roomId: string) => boolean;
    hasUnread?: (roomId: string) => boolean;
    hasAnyUnread?: boolean;
    canOpenWorkspace?: boolean;
    collapsedRoomIds?: ReadonlySet<string>;
    canCollapseRoom?: (roomId: string) => boolean;
  }>();

  const emit = defineEmits<{
    "update:open": [open: boolean];
    "update:rooms": [rooms: Room[]];
    select: [room: Room];
    create: [];
    edit: [room: Room];
    collapse: [room: Room];
    uncollapse: [room: Room];
    delete: [room: Room];
    markRead: [room: Room];
    markAllRead: [];
    openExplorer: [room: Room];
    openTerminal: [room: Room];
    openEditor: [room: Room];
    move: [roomId: string, delta: -1 | 1];
  }>();

  const { t, locale } = useI18n();
  const listboxId = useId();
  const searchQuery = ref("");
  const showCollapsed = ref(false);
  const openMenuRoomId = ref<string>();
  const sortMenuOpen = ref(false);
  const sortAnnouncement = ref("");
  const highlightedIndex = ref(-1);
  const keyboardNavActive = ref(false);
  const listWrapRef = ref<HTMLElement>();

  const { sortPreference, isCustomSort, setSortMode, setUnreadFirst } = useMobileProjectSort();

  const effectiveCollapsedSet = computed(() =>
    normalizeEffectiveCollapsedRoomIds(props.rooms, props.collapsedRoomIds, props.activeRoomId),
  );
  const collapsedCount = computed(() => effectiveCollapsedSet.value.size);
  const hasCollapsedActivity = computed(() =>
    props.rooms.some(
      (room) => effectiveCollapsedSet.value.has(room.id) && props.hasActivity(room.id),
    ),
  );
  const hasHiddenCollapsedActivity = computed(
    () => !showCollapsed.value && hasCollapsedActivity.value,
  );
  const showSortTrigger = computed(() => props.rooms.length > 1 || collapsedCount.value > 0);
  const filteredRooms = computed(() =>
    resolveMobilePickerRooms(props.rooms, {
      collapsedRoomIds: effectiveCollapsedSet.value,
      activeRoomId: props.activeRoomId,
      showCollapsed: showCollapsed.value,
      searchQuery: searchQuery.value,
      t,
    }),
  );
  const displayedRooms = computed(() =>
    pinDirectRoomsFirst(
      sortProjects(filteredRooms.value, sortPreference.value, {
        locale: locale.value,
        hasActivity: props.hasActivity,
      }),
    ),
  );
  const roomHasUnread = (roomId: string) =>
    props.hasUnread ? props.hasUnread(roomId) : props.hasActivity(roomId);
  const showMarkAllRead = computed(
    () => props.hasAnyUnread ?? props.rooms.some((room) => roomHasUnread(room.id)),
  );
  const canDragReorder = computed(
    () =>
      searchQuery.value.trim().length === 0 &&
      !isCustomSort.value &&
      displayedRooms.value.filter((room) => !isDirectRoom(room)).length > 1,
  );
  const draggableRooms = computed({
    get: () => displayedRooms.value,
    set: (nextVisible: Room[]) => {
      if (!canDragReorder.value) {
        return;
      }
      emit("update:rooms", mergeVisibleRoomOrder(props.rooms, nextVisible));
    },
  });

  function handleMoveRoom(roomId: string, delta: -1 | 1): void {
    if (!canDragReorder.value) {
      return;
    }
    const targetRoom = displayedRooms.value.find((room) => room.id === roomId);
    if (!targetRoom || isDirectRoom(targetRoom)) {
      return;
    }
    const next = moveVisibleRoomOrder(props.rooms, displayedRooms.value, roomId, delta);
    if (!next) {
      return;
    }
    if (displayedRooms.value.length < props.rooms.length) {
      emit("update:rooms", next);
      return;
    }
    emit("move", roomId, delta);
  }

  function optionId(roomId: string): string {
    return `${listboxId}-option-${roomId}`;
  }

  function resolveInitialHighlightedIndex(
    list: Room[],
    activeRoomId: string | undefined,
    query: string,
  ): number {
    if (list.length === 0) {
      return -1;
    }
    if (query.trim().length === 0 && activeRoomId) {
      const activeIdx = list.findIndex((room) => room.id === activeRoomId);
      if (activeIdx !== -1) {
        return activeIdx;
      }
    }
    return 0;
  }

  const highlightedRoom = computed(() =>
    highlightedIndex.value >= 0 && highlightedIndex.value < displayedRooms.value.length
      ? displayedRooms.value[highlightedIndex.value]
      : undefined,
  );
  const activeDescendantId = computed(() =>
    props.open && highlightedRoom.value ? optionId(highlightedRoom.value.id) : undefined,
  );

  function announceSortChange(): void {
    const { mode, unreadFirst } = sortPreference.value;
    const count = displayedRooms.value.length;
    if (unreadFirst && mode === "default") {
      sortAnnouncement.value = t("navigation.sortAnnounced", {
        order: t("navigation.sortUnreadFirst"),
        count,
      });
      return;
    }
    const order = t(projectSortModeLabelKey(mode));
    sortAnnouncement.value = unreadFirst
      ? t("navigation.sortAnnouncedWithUnread", { order, count })
      : t("navigation.sortAnnounced", { order, count });
  }

  function scrollHighlightedIntoView(): void {
    const container = listWrapRef.value;
    if (!container || highlightedIndex.value < 0) {
      return;
    }
    const target = container.querySelector<HTMLElement>(
      `[data-overview-index="${highlightedIndex.value}"]`,
    );
    target?.scrollIntoView?.({ block: "nearest" });
  }

  watch(
    () => props.open,
    (open) => {
      openMenuRoomId.value = undefined;
      sortMenuOpen.value = false;
      sortAnnouncement.value = "";
      keyboardNavActive.value = false;
      if (open) {
        searchQuery.value = "";
        showCollapsed.value = false;
        highlightedIndex.value = resolveInitialHighlightedIndex(
          displayedRooms.value,
          props.activeRoomId,
          "",
        );
        void nextTick(scrollHighlightedIntoView);
      } else {
        highlightedIndex.value = -1;
      }
    },
    { immediate: true },
  );

  watch(showSortTrigger, (visible) => {
    if (!visible) {
      sortMenuOpen.value = false;
    }
  });

  watch(searchQuery, (query) => {
    if (!props.open) {
      return;
    }
    highlightedIndex.value = resolveInitialHighlightedIndex(
      displayedRooms.value,
      props.activeRoomId,
      query,
    );
  });

  watch(
    () => displayedRooms.value.map((room) => room.id),
    (nextIds, prevIds) => {
      if (!props.open) {
        return;
      }
      if (nextIds.length === 0) {
        highlightedIndex.value = -1;
        return;
      }
      const prevId = prevIds?.[highlightedIndex.value];
      const preservedIdx = prevId ? nextIds.indexOf(prevId) : -1;
      highlightedIndex.value =
        preservedIdx >= 0
          ? preservedIdx
          : resolveInitialHighlightedIndex(
              displayedRooms.value,
              props.activeRoomId,
              searchQuery.value,
            );
    },
  );

  function setSortMenuOpen(isOpen: boolean): void {
    if (isOpen) {
      openMenuRoomId.value = undefined;
    }
    sortMenuOpen.value = isOpen;
  }

  function setMenuOpen(roomId: string, isOpen: boolean): void {
    if (isOpen) {
      sortMenuOpen.value = false;
      openMenuRoomId.value = roomId;
    } else if (openMenuRoomId.value === roomId) {
      openMenuRoomId.value = undefined;
    }
  }

  function handleSelectSortMode(mode: MobileProjectSortMode): void {
    if (mode === sortPreference.value.mode) {
      return;
    }
    setSortMode(mode);
    announceSortChange();
  }

  function handleToggleUnreadFirst(checked: boolean): void {
    if (checked === sortPreference.value.unreadFirst) {
      return;
    }
    setUnreadFirst(checked);
    announceSortChange();
  }

  function handleToggleShowCollapsed(checked: boolean): void {
    if (checked === showCollapsed.value) {
      return;
    }
    showCollapsed.value = checked;
    sortAnnouncement.value = t(
      checked ? "navigation.showCollapsedAnnounced" : "navigation.hideCollapsedAnnounced",
      { count: displayedRooms.value.length },
    );
  }

  function triggerMarkRead(room: Room): void {
    openMenuRoomId.value = undefined;
    sortMenuOpen.value = false;
    emit("markRead", room);
  }

  function triggerCollapse(room: Room): void {
    openMenuRoomId.value = undefined;
    sortMenuOpen.value = false;
    if (isDirectRoom(room)) {
      return;
    }
    emit("collapse", room);
  }

  function triggerUncollapse(room: Room): void {
    openMenuRoomId.value = undefined;
    sortMenuOpen.value = false;
    emit("uncollapse", room);
  }

  function selectFromOverview(room: Room): void {
    openMenuRoomId.value = undefined;
    sortMenuOpen.value = false;
    emit("update:open", false);
    emit("select", room);
  }

  function moveHighlight(delta: -1 | 1): void {
    const count = displayedRooms.value.length;
    if (count === 0) {
      highlightedIndex.value = -1;
      return;
    }
    keyboardNavActive.value = true;
    const current = highlightedIndex.value;
    highlightedIndex.value =
      current < 0 ? (delta > 0 ? 0 : count - 1) : (current + delta + count) % count;
    void nextTick(scrollHighlightedIntoView);
  }

  function handleListPointerMove(): void {
    if (keyboardNavActive.value) {
      keyboardNavActive.value = false;
    }
  }

  function focusHighlightedChoice(): void {
    const container = listWrapRef.value;
    if (!container || highlightedIndex.value < 0) {
      return;
    }
    const choiceEl = container.querySelector<HTMLElement>(
      `[data-overview-index="${highlightedIndex.value}"] .project-overview-choice`,
    );
    choiceEl?.focus();
  }

  function handleListKeydown(event: KeyboardEvent): void {
    if (event.altKey || event.ctrlKey || event.metaKey || event.isComposing) {
      return;
    }
    if (event.key === "ArrowDown") {
      event.preventDefault();
      moveHighlight(1);
      void nextTick(focusHighlightedChoice);
      return;
    }
    if (event.key === "ArrowUp") {
      event.preventDefault();
      moveHighlight(-1);
      void nextTick(focusHighlightedChoice);
    }
  }

  function selectHighlightedRoom(): void {
    const target = highlightedRoom.value ?? displayedRooms.value[0];
    if (target) {
      selectFromOverview(target);
    }
  }

  function handleSearchKeydown(event: KeyboardEvent): void {
    if (event.altKey || event.ctrlKey || event.metaKey || event.isComposing) {
      return;
    }
    if (event.key === "ArrowDown") {
      event.preventDefault();
      moveHighlight(1);
      return;
    }
    if (event.key === "ArrowUp") {
      event.preventDefault();
      moveHighlight(-1);
      return;
    }
    if (event.key === "Enter") {
      event.preventDefault();
      selectHighlightedRoom();
    }
  }

  function openCreateFromOverview(): void {
    openMenuRoomId.value = undefined;
    sortMenuOpen.value = false;
    emit("update:open", false);
    emit("create");
  }

  function openEditFromOverview(room: Room): void {
    openMenuRoomId.value = undefined;
    sortMenuOpen.value = false;
    if (isDirectRoom(room)) {
      return;
    }
    emit("update:open", false);
    emit("edit", room);
  }

  function openDeleteFromOverview(room: Room): void {
    openMenuRoomId.value = undefined;
    sortMenuOpen.value = false;
    if (isDirectRoom(room)) {
      return;
    }
    emit("update:open", false);
    emit("delete", room);
  }

  function openExplorerFromOverview(room: Room): void {
    openMenuRoomId.value = undefined;
    sortMenuOpen.value = false;
    emit("update:open", false);
    emit("openExplorer", room);
  }

  function openTerminalFromOverview(room: Room): void {
    openMenuRoomId.value = undefined;
    sortMenuOpen.value = false;
    emit("update:open", false);
    emit("openTerminal", room);
  }

  function openEditorFromOverview(room: Room): void {
    openMenuRoomId.value = undefined;
    sortMenuOpen.value = false;
    emit("update:open", false);
    emit("openEditor", room);
  }

  let stopContextMenuOpen: (() => void) | undefined;

  onMounted(() => {
    stopContextMenuOpen = onContextMenuOpen(() => {
      openMenuRoomId.value = undefined;
      sortMenuOpen.value = false;
    });
  });

  onBeforeUnmount(() => {
    stopContextMenuOpen?.();
    stopContextMenuOpen = undefined;
  });

  defineExpose({
    highlightedIndex,
    keyboardNavActive,
    showCollapsed,
    searchQuery,
    displayedRooms,
    draggableRooms,
    canDragReorder,
    hasHiddenCollapsedActivity,
    sortAnnouncement,
    handleMoveRoom,
    handleSelectSortMode,
    handleToggleUnreadFirst,
    handleToggleShowCollapsed,
    handleSearchKeydown,
    handleListKeydown,
    handleListPointerMove,
    triggerCollapse,
    triggerUncollapse,
    triggerMarkRead,
  });
</script>

<style>
  .app-dialog.project-overview-dialog {
    width: min(480px, calc(100vw - 24px));
  }
  .project-overview-body {
    display: flex;
    flex-direction: column;
    max-height: min(480px, calc(100dvh - 140px));
  }
  .project-overview-toolbar {
    display: flex;
    align-items: stretch;
    gap: 8px;
    flex-shrink: 0;
    margin-bottom: 10px;
  }
  .project-overview-search {
    flex: 1 1 auto;
    min-width: 0;
  }
  .project-overview-list-wrap {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
  }
  .project-overview-list {
    display: grid;
    gap: 6px;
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
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-sm);
    background: hsl(var(--background) / 0.45);
    transition:
      border-color 120ms ease,
      background-color 120ms ease;
  }
  .project-overview-item:hover,
  .project-overview-item.is-highlighted {
    border-color: hsl(var(--muted-foreground) / 0.3);
    background: hsl(var(--muted) / 0.62);
  }
  .project-overview-item.is-current {
    border-color: hsl(var(--primary) / 0.45);
    background: var(--selection-background);
  }
  .project-overview-item.is-current.is-highlighted {
    border-color: hsl(var(--primary) / 0.6);
    background: color-mix(in srgb, hsl(var(--primary)) 16%, hsl(var(--card)));
  }
  .project-overview-item.is-keyboard-highlighted,
  .project-overview-list-wrap.is-keyboard-nav .project-overview-item.is-highlighted {
    outline: 1.5px dashed hsl(var(--primary));
    outline-offset: -2px;
  }
  .project-overview-grip {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 20px;
    height: 36px;
    border: 0;
    border-radius: var(--radius-xs);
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
    min-height: 44px;
    padding: 6px 8px;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--foreground));
    text-align: left;
  }
  .project-overview-item:has(> .project-overview-grip) .project-overview-choice {
    padding-left: 2px;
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
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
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
  }
  .project-overview-row-btn {
    width: 30px;
    height: 30px;
    transition: color 120ms ease;
  }
  .project-overview-item
    .project-overview-row-btn:is(
      :hover,
      :focus-visible,
      [aria-expanded="true"],
      [data-state="open"]
    ):not(:disabled) {
    background: transparent;
    color: hsl(var(--foreground));
  }
  .project-overview-item.is-current .project-overview-row-btn {
    color: hsl(var(--primary) / 0.72);
  }
  .project-overview-item.is-current
    .project-overview-row-btn:is(
      :hover,
      :focus-visible,
      [aria-expanded="true"],
      [data-state="open"]
    ):not(:disabled) {
    background: transparent;
    color: hsl(var(--primary));
  }
  .project-overview-row-btn svg {
    width: 15px;
    height: 15px;
  }
  @media (hover: none), (pointer: coarse) {
    .project-overview-row-btn {
      width: 34px;
      height: 34px;
    }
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
    display: flex;
    align-items: center;
    gap: 8px;
    flex-shrink: 0;
    margin-top: 14px;
  }
  .project-overview-mark-all-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    flex: none;
    min-height: 36px;
    padding: 6px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: 6px;
    background: transparent;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
  }
  .project-overview-mark-all-btn:hover {
    border-color: hsl(var(--primary) / 0.5);
    background: hsl(var(--primary) / 0.06);
    color: hsl(var(--primary));
  }
  .project-overview-mark-all-btn svg {
    width: 15px;
    height: 15px;
  }
  .project-overview-create-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    flex: 1 1 auto;
    min-width: 0;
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
