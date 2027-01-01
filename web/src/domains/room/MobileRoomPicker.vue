<template>
  <button
    type="button"
    class="mobile-room-trigger"
    :aria-label="triggerAriaLabel"
    :aria-expanded="open"
    @click="open = true"
  >
    <span class="mobile-room-trigger-text">
      <AppIcon
        v-if="currentRoom && isDirectRoom(currentRoom)"
        name="chat"
        class="mobile-room-trigger-direct-icon"
      />
      <span class="mobile-room-trigger-project">{{
        currentRoom ? roomLabel(currentRoom) : t("navigation.projects")
      }}</span>
    </span>
    <span v-if="hasOtherUnread" class="navigation-message-dot" aria-hidden="true" />
    <AppIcon name="chevron-down" class="mobile-room-trigger-chevron" />
  </button>

  <AppSheet
    :open="open"
    :title="t('navigation.projects')"
    content-class="mobile-project-sheet"
    @update:open="open = $event"
    @close="open = false"
  >
    <div v-if="rooms.length > 0" class="mobile-project-toolbar">
      <div class="mobile-project-search">
        <AppInput
          v-model="searchQuery"
          :placeholder="t('navigation.searchProjectsPlaceholder')"
          :aria-label="t('navigation.searchProjects')"
          :clear-label="t('navigation.clearProjectSearch')"
          autocomplete="off"
        />
      </div>

      <ProjectSortMenu
        v-if="showSortTrigger"
        variant="mobile"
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

    <div v-if="displayedRooms.length" class="mobile-project-list" role="list">
      <div
        v-for="room in displayedRooms"
        :key="room.id"
        class="mobile-project-row"
        :class="{
          'is-direct': isDirectRoom(room),
          'is-current': room.id === activeRoomId,
          'is-collapsed': !isDirectRoom(room) && isRoomCollapsed(room.id),
        }"
        role="listitem"
      >
        <button
          type="button"
          class="mobile-project-choice"
          :aria-current="room.id === activeRoomId ? 'true' : undefined"
          :aria-description="hasActivity(room.id) ? t('navigation.newMessages') : undefined"
          @click="selectRoom(room)"
        >
          <AppIcon v-if="isDirectRoom(room)" name="chat" class="mobile-project-direct-icon" />
          <span class="mobile-project-info">
            <span class="mobile-project-name">{{ roomLabel(room) }}</span>
            <span
              v-if="projectDisplayPath(room)"
              class="mobile-project-path"
              :title="projectDisplayPath(room)"
              >{{ formatProjectPathSummary(projectDisplayPath(room)) }}</span
            >
          </span>
          <span
            v-if="!isDirectRoom(room) && isRoomCollapsed(room.id)"
            class="status-badge status-badge-pill mobile-project-collapsed-badge"
          >
            {{ t("navigation.collapsed") }}
          </span>
          <span class="mobile-project-status" aria-hidden="true">
            <AppIcon v-if="room.id === activeRoomId" name="check" />
            <span v-else-if="hasActivity(room.id)" class="navigation-message-dot" />
          </span>
        </button>
        <DropdownMenuRoot
          :open="openMenuRoomId === room.id"
          @update:open="setMenuOpen(room.id, $event)"
        >
          <DropdownMenuTrigger as-child>
            <button
              type="button"
              class="icon-button mobile-project-more"
              :aria-label="t('navigation.manageRoom', { name: roomLabel(room) })"
              :title="t('navigation.manageRoom', { name: roomLabel(room) })"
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
              :side-offset="4"
              :collision-padding="12"
            >
              <DropdownMenuItem
                v-if="roomHasUnread(room.id)"
                class="room-menu-action"
                @select="triggerMarkRead(room)"
              >
                <AppIcon name="check-check" />{{ t("navigation.markRoomRead") }}
              </DropdownMenuItem>
              <DropdownMenuItem class="room-menu-action" @select="triggerEdit(room)">
                <AppIcon name="edit" />{{ t("navigation.edit") }}
              </DropdownMenuItem>
              <template v-if="!isDirectRoom(room)">
                <DropdownMenuItem
                  v-if="isRoomCollapsed(room.id)"
                  class="room-menu-action"
                  @select="triggerUncollapse(room)"
                >
                  <AppIcon name="chevrons-up-down" />{{ t("navigation.uncollapse") }}
                </DropdownMenuItem>
                <DropdownMenuItem
                  v-else
                  class="room-menu-action"
                  :disabled="!roomCanCollapse(room.id)"
                  @select="triggerCollapse(room)"
                >
                  <AppIcon name="chevrons-down-up" />{{ t("navigation.collapse") }}
                </DropdownMenuItem>
                <DropdownMenuItem
                  class="room-menu-action room-menu-danger"
                  @select="triggerDelete(room)"
                >
                  <AppIcon name="trash" />{{ t("common.delete") }}
                </DropdownMenuItem>
              </template>
            </DropdownMenuContent>
          </DropdownMenuPortal>
        </DropdownMenuRoot>
      </div>
    </div>
    <p v-else-if="rooms.length > 0" class="mobile-project-empty" role="status">
      {{ t("navigation.noMatchingProjects") }}
    </p>
    <p v-else class="mobile-project-empty" role="status">
      {{ t("navigation.noProjects") }}
    </p>

    <template #footer>
      <div class="mobile-project-footer">
        <AppButton
          v-if="showMarkAllRead"
          class="mobile-project-mark-all-btn"
          variant="secondary"
          :aria-label="t('navigation.markAllRead')"
          :title="t('navigation.markAllRead')"
          @click="triggerMarkAllRead"
        >
          <template #icon><AppIcon name="check-check" /></template>
          {{ t("navigation.markAllRead") }}
        </AppButton>
        <AppButton class="mobile-project-create-btn" variant="primary" @click="triggerCreate">
          <template #icon><AppIcon name="plus" /></template>
          {{ t("navigation.createProject") }}
        </AppButton>
      </div>
    </template>
  </AppSheet>
</template>

<script setup lang="ts">
  import {
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppSheet from "@/components/AppSheet.vue";
  import {
    projectSortModeLabelKey,
    sortProjects,
    useMobileProjectSort,
    type MobileProjectSortMode,
  } from "@/domains/room/mobileProjectSort";
  import {
    countUnreadProjects,
    displayRoomName,
    formatProjectPathSummary,
    isDirectRoom,
    pinDirectRoomsFirst,
    projectDisplayPath,
  } from "@/domains/room/projectDisplay";
  import ProjectSortMenu from "@/domains/room/ProjectSortMenu.vue";
  import {
    normalizeEffectiveCollapsedRoomIds,
    resolveMobilePickerRooms,
  } from "@/domains/room/roomTabCollapse";
  import { useBackHandler } from "@/services/mobileBack";
  import type { Room } from "@/services/roomApi";

  const props = defineProps<{
    rooms: readonly Room[];
    activeRoomId?: string;
    hasActivity: (roomId: string) => boolean;
    hasUnread?: (roomId: string) => boolean;
    hasAnyUnread?: boolean;
    collapsedRoomIds?: ReadonlySet<string>;
    canCollapseRoom?: (roomId: string) => boolean;
  }>();
  const emit = defineEmits<{
    select: [room: Room];
    create: [];
    edit: [room: Room];
    collapse: [room: Room];
    uncollapse: [room: Room];
    remove: [room: Room];
    markRead: [room: Room];
    markAllRead: [];
  }>();
  const { t, locale } = useI18n();
  const open = ref(false);
  const searchQuery = ref("");
  const showCollapsed = ref(false);
  const openMenuRoomId = ref<string>();
  const sortMenuOpen = ref(false);
  const sortAnnouncement = ref("");

  const { sortPreference, isCustomSort, setSortMode, setUnreadFirst } = useMobileProjectSort();

  const roomLabel = (room: Room) => displayRoomName(room, t);
  const currentRoom = computed(() => props.rooms.find((room) => room.id === props.activeRoomId));
  const effectiveCollapsedSet = computed(() =>
    normalizeEffectiveCollapsedRoomIds(props.rooms, props.collapsedRoomIds, props.activeRoomId),
  );
  const collapsedCount = computed(() => effectiveCollapsedSet.value.size);
  const isRoomCollapsed = (roomId: string) => effectiveCollapsedSet.value.has(roomId);
  const roomCanCollapse = (roomId: string) => {
    const target = props.rooms.find((room) => room.id === roomId);
    if (!target || isDirectRoom(target)) {
      return false;
    }
    return props.canCollapseRoom
      ? props.canCollapseRoom(roomId)
      : !effectiveCollapsedSet.value.has(roomId) &&
          props.rooms.length - effectiveCollapsedSet.value.size > 1;
  };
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
  const hasOtherUnread = computed(
    () => countUnreadProjects(props.rooms, props.activeRoomId, props.hasActivity) > 0,
  );
  const roomHasUnread = (roomId: string) =>
    props.hasUnread ? props.hasUnread(roomId) : props.hasActivity(roomId);
  const showMarkAllRead = computed(
    () => props.hasAnyUnread ?? props.rooms.some((room) => roomHasUnread(room.id)),
  );
  const triggerAriaLabel = computed(() =>
    [t("navigation.projects"), currentRoom.value ? roomLabel(currentRoom.value) : undefined]
      .filter(Boolean)
      .join(" · "),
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

  watch(open, (show) => {
    openMenuRoomId.value = undefined;
    sortMenuOpen.value = false;
    sortAnnouncement.value = "";
    if (show) {
      searchQuery.value = "";
      showCollapsed.value = false;
    }
  });

  watch(showSortTrigger, (visible) => {
    if (!visible) {
      sortMenuOpen.value = false;
    }
  });

  useBackHandler(
    () => sortMenuOpen.value,
    () => {
      sortMenuOpen.value = false;
    },
  );

  useBackHandler(
    () => Boolean(openMenuRoomId.value),
    () => {
      openMenuRoomId.value = undefined;
    },
  );

  function setSortMenuOpen(isOpen: boolean): void {
    if (isOpen) {
      openMenuRoomId.value = undefined;
    }
    sortMenuOpen.value = isOpen;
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

  function setMenuOpen(roomId: string, isOpen: boolean): void {
    if (isOpen) {
      sortMenuOpen.value = false;
      openMenuRoomId.value = roomId;
    } else if (openMenuRoomId.value === roomId) {
      openMenuRoomId.value = undefined;
    }
  }

  function selectRoom(room: Room): void {
    openMenuRoomId.value = undefined;
    sortMenuOpen.value = false;
    open.value = false;
    emit("select", room);
  }

  function triggerEdit(room: Room): void {
    openMenuRoomId.value = undefined;
    sortMenuOpen.value = false;
    open.value = false;
    emit("edit", room);
  }

  function triggerCollapse(room: Room): void {
    openMenuRoomId.value = undefined;
    sortMenuOpen.value = false;
    if (isDirectRoom(room) || !roomCanCollapse(room.id)) {
      return;
    }
    emit("collapse", room);
  }

  function triggerUncollapse(room: Room): void {
    openMenuRoomId.value = undefined;
    sortMenuOpen.value = false;
    emit("uncollapse", room);
  }

  function triggerDelete(room: Room): void {
    openMenuRoomId.value = undefined;
    sortMenuOpen.value = false;
    if (isDirectRoom(room)) {
      return;
    }
    open.value = false;
    emit("remove", room);
  }

  function triggerMarkRead(room: Room): void {
    openMenuRoomId.value = undefined;
    sortMenuOpen.value = false;
    emit("markRead", room);
  }

  function triggerMarkAllRead(): void {
    openMenuRoomId.value = undefined;
    sortMenuOpen.value = false;
    emit("markAllRead");
  }

  function triggerCreate(): void {
    openMenuRoomId.value = undefined;
    sortMenuOpen.value = false;
    open.value = false;
    emit("create");
  }

  defineExpose({
    openSheet: () => {
      open.value = true;
    },
  });
</script>

<style scoped>
  .mobile-room-trigger {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    max-width: 100%;
    min-height: 36px;
    padding: 4px 8px;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 500;
    text-align: left;
  }
  .mobile-room-trigger:hover,
  .mobile-room-trigger[aria-expanded="true"] {
    background: hsl(var(--muted));
  }
  .mobile-room-trigger:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -2px;
  }
  .mobile-room-trigger-text {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    min-width: 0;
    overflow: hidden;
  }
  .mobile-room-trigger-direct-icon {
    flex: none;
    width: 15px;
    height: 15px;
    color: hsl(var(--primary));
  }
  .mobile-room-trigger-project {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mobile-room-trigger-sep {
    flex: none;
    color: hsl(var(--muted-foreground));
    font-weight: 400;
  }
  .mobile-room-trigger-channel {
    flex: 0 1 auto;
    min-width: 0;
    max-width: 44%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--muted-foreground));
    font-weight: 400;
  }
  .mobile-room-trigger-chevron {
    flex: none;
    width: 16px;
    height: 16px;
    color: hsl(var(--muted-foreground));
  }
  .mobile-project-toolbar {
    display: flex;
    align-items: stretch;
    gap: 8px;
    margin-bottom: 10px;
  }
  .mobile-project-search {
    flex: 1 1 auto;
    min-width: 0;
  }
  .mobile-project-search :deep(.app-input-control) {
    min-height: 42px;
  }
  .mobile-project-search :deep(.app-clear-button) {
    top: 50%;
    transform: translateY(-50%);
  }
  .mobile-project-list {
    display: grid;
    gap: 6px;
  }
  .mobile-project-row {
    display: flex;
    align-items: center;
    gap: 4px;
    border: 1px solid hsl(var(--border));
    border-radius: 6px;
    background: hsl(var(--background) / 0.45);
  }
  .mobile-project-row.is-current {
    border-color: hsl(var(--primary) / 0.45);
    background: var(--selection-background);
  }
  .mobile-project-choice {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: 1 1 auto;
    min-width: 0;
    min-height: 48px;
    padding: 8px 10px;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: hsl(var(--foreground));
    text-align: left;
  }
  .mobile-project-direct-icon {
    flex: none;
    width: 16px;
    height: 16px;
    color: hsl(var(--primary));
  }
  .mobile-project-info {
    display: grid;
    gap: 1px;
    flex: 1 1 auto;
    min-width: 0;
  }
  .mobile-project-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 500;
  }
  .mobile-project-row.is-current .mobile-project-name {
    color: hsl(var(--primary));
  }
  .mobile-project-row.is-collapsed .mobile-project-name {
    color: hsl(var(--muted-foreground));
  }
  .mobile-project-path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .mobile-project-status {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 18px;
    height: 18px;
    color: hsl(var(--primary));
  }
  .mobile-project-status :deep(svg) {
    width: 16px;
    height: 16px;
  }
  .mobile-project-more {
    flex: none;
    width: 40px;
    height: 40px;
    margin-inline-end: 4px;
  }
  .mobile-project-more[aria-expanded="true"] {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }
  .mobile-project-empty {
    margin: 12px 0;
    text-align: center;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .mobile-project-footer {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .mobile-project-mark-all-btn {
    flex: 0 1 auto;
    min-height: 44px;
    white-space: nowrap;
  }
  .mobile-project-create-btn {
    flex: 1 1 auto;
    min-width: 0;
    min-height: 44px;
  }
</style>
