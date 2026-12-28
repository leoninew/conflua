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
      <div class="project-overview-search">
        <AppInput
          id="project-overview-search-input"
          v-model="searchQuery"
          :placeholder="t('navigation.searchProjectsPlaceholder')"
          :aria-label="t('navigation.searchProjects')"
          :clear-label="t('navigation.clearProjectSearch')"
          :aria-controls="filteredRooms.length ? listboxId : undefined"
          :aria-activedescendant="activeDescendantId"
          autocomplete="off"
          @keydown="handleSearchKeydown"
        />
      </div>

      <div
        v-if="filteredRooms.length"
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
          draggable=".project-overview-item"
          handle=".project-overview-grip"
          ghost-class="project-overview-drag-ghost"
          chosen-class="project-overview-drag-chosen"
          :animation="150"
        >
          <RoomOverviewItem
            v-for="(room, index) in rooms"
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
            :collapsed="Boolean(collapsedRoomIds?.has(room.id))"
            :can-collapse="canCollapseRoom ? canCollapseRoom(room.id) : false"
            :show-collapse-action="Boolean(collapsedRoomIds)"
            draggable
            @mouseenter="highlightedIndex = index"
            @select="selectFromOverview(room)"
            @mark-read="emit('markRead', room)"
            @edit="openEditFromOverview(room)"
            @collapse="emit('collapse', room)"
            @uncollapse="emit('uncollapse', room)"
            @delete="openDeleteFromOverview(room)"
            @open-explorer="openExplorerFromOverview(room)"
            @open-terminal="openTerminalFromOverview(room)"
            @move="(delta) => emit('move', room.id, delta)"
          />
        </VueDraggable>
        <ul v-else :id="listboxId" role="listbox" class="project-overview-list">
          <RoomOverviewItem
            v-for="(room, index) in filteredRooms"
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
            :collapsed="Boolean(collapsedRoomIds?.has(room.id))"
            :can-collapse="canCollapseRoom ? canCollapseRoom(room.id) : false"
            :show-collapse-action="Boolean(collapsedRoomIds)"
            @mouseenter="highlightedIndex = index"
            @select="selectFromOverview(room)"
            @mark-read="emit('markRead', room)"
            @edit="openEditFromOverview(room)"
            @collapse="emit('collapse', room)"
            @uncollapse="emit('uncollapse', room)"
            @delete="openDeleteFromOverview(room)"
            @open-explorer="openExplorerFromOverview(room)"
            @open-terminal="openTerminalFromOverview(room)"
          />
        </ul>
      </div>
      <p v-else class="project-overview-empty" role="status">
        {{ t("navigation.noMatchingProjects") }}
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
  import { computed, nextTick, ref, useId, watch } from "vue";
  import { VueDraggable } from "vue-draggable-plus";
  import { useI18n } from "vue-i18n";

  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import { filterProjects } from "@/domains/room/projectDisplay";
  import RoomOverviewItem from "@/domains/room/RoomOverviewItem.vue";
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
    move: [roomId: string, delta: -1 | 1];
  }>();

  const { t } = useI18n();
  const listboxId = useId();
  const searchQuery = ref("");
  const highlightedIndex = ref(-1);
  const keyboardNavActive = ref(false);
  const listWrapRef = ref<HTMLElement>();

  const filteredRooms = computed(() => filterProjects(props.rooms, searchQuery.value));
  const roomHasUnread = (roomId: string) =>
    props.hasUnread ? props.hasUnread(roomId) : props.hasActivity(roomId);
  const showMarkAllRead = computed(
    () => props.hasAnyUnread ?? props.rooms.some((room) => roomHasUnread(room.id)),
  );
  const canDragReorder = computed(
    () => searchQuery.value.trim().length === 0 && props.rooms.length > 1,
  );
  const draggableRooms = computed({
    get: () => props.rooms,
    set: (next: Room[]) => emit("update:rooms", next),
  });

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
    highlightedIndex.value >= 0 && highlightedIndex.value < filteredRooms.value.length
      ? filteredRooms.value[highlightedIndex.value]
      : undefined,
  );
  const activeDescendantId = computed(() =>
    props.open && highlightedRoom.value ? optionId(highlightedRoom.value.id) : undefined,
  );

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
      keyboardNavActive.value = false;
      if (open) {
        searchQuery.value = "";
        highlightedIndex.value = resolveInitialHighlightedIndex(
          props.rooms,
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

  watch(searchQuery, (query) => {
    if (!props.open) {
      return;
    }
    highlightedIndex.value = resolveInitialHighlightedIndex(
      filteredRooms.value,
      props.activeRoomId,
      query,
    );
  });

  watch(
    () => filteredRooms.value.length,
    (count) => {
      if (!props.open) {
        return;
      }
      if (count === 0) {
        highlightedIndex.value = -1;
      } else if (highlightedIndex.value < 0 || highlightedIndex.value >= count) {
        highlightedIndex.value = resolveInitialHighlightedIndex(
          filteredRooms.value,
          props.activeRoomId,
          searchQuery.value,
        );
      }
    },
  );

  function selectFromOverview(room: Room): void {
    emit("update:open", false);
    emit("select", room);
  }

  function moveHighlight(delta: -1 | 1): void {
    const count = filteredRooms.value.length;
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
    const target = highlightedRoom.value ?? filteredRooms.value[0];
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
    emit("update:open", false);
    emit("create");
  }

  function openEditFromOverview(room: Room): void {
    emit("update:open", false);
    emit("edit", room);
  }

  function openDeleteFromOverview(room: Room): void {
    emit("update:open", false);
    emit("delete", room);
  }

  function openExplorerFromOverview(room: Room): void {
    emit("update:open", false);
    emit("openExplorer", room);
  }

  function openTerminalFromOverview(room: Room): void {
    emit("update:open", false);
    emit("openTerminal", room);
  }

  defineExpose({
    highlightedIndex,
    keyboardNavActive,
    handleSearchKeydown,
    handleListKeydown,
    handleListPointerMove,
  });
</script>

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
  .project-overview-item:hover,
  .project-overview-item.is-highlighted {
    background: hsl(var(--muted) / 0.7);
  }
  .project-overview-item.is-current {
    background: var(--selection-background);
  }
  .project-overview-item.is-current.is-highlighted {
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
  .project-overview-item:focus-within .project-overview-item-path,
  .project-overview-item.is-highlighted .project-overview-item-path {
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
  .project-overview-item:focus-within .project-overview-row-actions,
  .project-overview-item:has([data-state="open"]) .project-overview-row-actions {
    opacity: 1;
  }
  .project-overview-row-btn {
    width: 28px;
    height: 28px;
  }
  .project-overview-row-btn svg {
    width: 15px;
    height: 15px;
  }
  @media (hover: none), (pointer: coarse) {
    .project-overview-item-path {
      display: block;
    }
    .project-overview-row-actions {
      opacity: 1;
    }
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
