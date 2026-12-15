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
          autocomplete="off"
          @keydown.enter.prevent="selectFirstFilteredRoom"
        />
      </div>

      <div v-if="filteredRooms.length" class="project-overview-list-wrap">
        <VueDraggable
          v-if="canDragReorder"
          v-model="draggableRooms"
          tag="ul"
          class="project-overview-list"
          draggable=".project-overview-item"
          handle=".project-overview-grip"
          ghost-class="project-overview-drag-ghost"
          chosen-class="project-overview-drag-chosen"
          :animation="150"
        >
          <RoomOverviewItem
            v-for="room in rooms"
            :key="room.id"
            :room="room"
            :active="activeRoomId === room.id"
            :has-activity="hasActivity(room.id)"
            draggable
            @select="selectFromOverview(room)"
            @edit="openEditFromOverview(room)"
            @delete="openDeleteFromOverview(room)"
            @move="(delta) => emit('move', room.id, delta)"
          />
        </VueDraggable>
        <ul v-else class="project-overview-list">
          <RoomOverviewItem
            v-for="room in filteredRooms"
            :key="room.id"
            :room="room"
            :active="activeRoomId === room.id"
            :has-activity="hasActivity(room.id)"
            @select="selectFromOverview(room)"
            @edit="openEditFromOverview(room)"
            @delete="openDeleteFromOverview(room)"
          />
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
</template>

<script setup lang="ts">
  import { computed, ref, watch } from "vue";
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
  }>();

  const emit = defineEmits<{
    "update:open": [open: boolean];
    "update:rooms": [rooms: Room[]];
    select: [room: Room];
    create: [];
    edit: [room: Room];
    delete: [room: Room];
    move: [roomId: string, delta: -1 | 1];
  }>();

  const { t } = useI18n();
  const searchQuery = ref("");

  const filteredRooms = computed(() => filterProjects(props.rooms, searchQuery.value));
  const canDragReorder = computed(
    () => searchQuery.value.trim().length === 0 && props.rooms.length > 1,
  );
  const draggableRooms = computed({
    get: () => props.rooms,
    set: (next: Room[]) => emit("update:rooms", next),
  });

  watch(
    () => props.open,
    (open) => {
      if (open) {
        searchQuery.value = "";
      }
    },
  );

  function selectFromOverview(room: Room): void {
    emit("update:open", false);
    emit("select", room);
  }

  function selectFirstFilteredRoom(): void {
    const first = filteredRooms.value[0];
    if (first) {
      selectFromOverview(first);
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
