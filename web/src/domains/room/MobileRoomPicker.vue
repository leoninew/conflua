<template>
  <button
    type="button"
    class="mobile-room-trigger"
    :aria-label="triggerAriaLabel"
    :aria-expanded="open"
    @click="open = true"
  >
    <span class="mobile-room-trigger-text">
      <span class="mobile-room-trigger-project">{{
        currentRoom?.name ?? t("navigation.projects")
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

      <DropdownMenuRoot v-if="rooms.length > 1" :open="sortMenuOpen" @update:open="setSortMenuOpen">
        <DropdownMenuTrigger as-child>
          <button
            type="button"
            class="mobile-project-sort-trigger"
            :class="{ 'is-active': isCustomSort }"
            :aria-label="sortTriggerAriaLabel"
            :title="sortTriggerAriaLabel"
          >
            <span
              v-if="sortPreference.mode === 'default' && sortPreference.unreadFirst"
              class="navigation-message-dot mobile-project-sort-unread-dot"
              aria-hidden="true"
            />
            <AppIcon v-else :name="sortTriggerIcon" class="mobile-project-sort-icon" />
            <span class="mobile-project-sort-label">{{ sortTriggerShortLabel }}</span>
            <span
              v-if="sortPreference.unreadFirst && sortPreference.mode !== 'default'"
              class="navigation-message-dot mobile-project-sort-unread-dot"
              aria-hidden="true"
            />
          </button>
        </DropdownMenuTrigger>
        <DropdownMenuPortal>
          <DropdownMenuContent
            class="room-switcher-menu mobile-project-sort-menu"
            :aria-label="t('navigation.sortProjects')"
            side="bottom"
            align="end"
            :side-offset="6"
            :collision-padding="12"
          >
            <DropdownMenuRadioGroup
              :model-value="sortPreference.mode"
              @update:model-value="handleSelectSortMode"
            >
              <DropdownMenuRadioItem
                v-for="option in sortModeOptions"
                :key="option.value"
                :value="option.value"
                class="room-menu-action mobile-project-sort-option"
              >
                <span class="mobile-project-sort-option-main">
                  <AppIcon :name="option.icon" />
                  <span>{{ option.label }}</span>
                </span>
                <span class="mobile-project-sort-check" aria-hidden="true">
                  <DropdownMenuItemIndicator>
                    <AppIcon name="check" />
                  </DropdownMenuItemIndicator>
                </span>
              </DropdownMenuRadioItem>
            </DropdownMenuRadioGroup>
            <DropdownMenuSeparator class="mobile-project-sort-separator" />
            <DropdownMenuCheckboxItem
              :model-value="sortPreference.unreadFirst"
              class="room-menu-action mobile-project-sort-option"
              @update:model-value="handleToggleUnreadFirst"
            >
              <span class="mobile-project-sort-option-main">
                <span class="mobile-project-sort-option-dot" aria-hidden="true">
                  <span class="navigation-message-dot" />
                </span>
                <span>{{ t("navigation.sortUnreadFirst") }}</span>
              </span>
              <span class="mobile-project-sort-check" aria-hidden="true">
                <DropdownMenuItemIndicator>
                  <AppIcon name="check" />
                </DropdownMenuItemIndicator>
              </span>
            </DropdownMenuCheckboxItem>
          </DropdownMenuContent>
        </DropdownMenuPortal>
      </DropdownMenuRoot>
    </div>

    <p class="sr-only" role="status" aria-live="polite">{{ sortAnnouncement }}</p>

    <div v-if="displayedRooms.length" class="mobile-project-list" role="list">
      <div
        v-for="room in displayedRooms"
        :key="room.id"
        class="mobile-project-row"
        :class="{ 'is-current': room.id === activeRoomId }"
        role="listitem"
      >
        <button
          type="button"
          class="mobile-project-choice"
          :aria-current="room.id === activeRoomId ? 'true' : undefined"
          :aria-description="hasActivity(room.id) ? t('navigation.newMessages') : undefined"
          @click="selectRoom(room)"
        >
          <span class="mobile-project-info">
            <span class="mobile-project-name">{{ room.name }}</span>
            <span
              v-if="projectDisplayPath(room)"
              class="mobile-project-path"
              :title="projectDisplayPath(room)"
              >{{ formatProjectPathSummary(projectDisplayPath(room)) }}</span
            >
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
              <DropdownMenuItem
                class="room-menu-action room-menu-danger"
                @select="triggerDelete(room)"
              >
                <AppIcon name="trash" />{{ t("common.delete") }}
              </DropdownMenuItem>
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
    DropdownMenuCheckboxItem,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuItemIndicator,
    DropdownMenuPortal,
    DropdownMenuRadioGroup,
    DropdownMenuRadioItem,
    DropdownMenuRoot,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRouter } from "vue-router";

  import AppButton from "@/components/AppButton.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppSheet from "@/components/AppSheet.vue";
  import {
    isMobileProjectSortMode,
    sortProjects,
    useMobileProjectSort,
    type MobileProjectSortMode,
  } from "@/domains/room/mobileProjectSort";
  import {
    countUnreadProjects,
    filterProjects,
    formatProjectPathSummary,
    projectDisplayPath,
  } from "@/domains/room/projectDisplay";
  import { useBackHandler } from "@/services/mobileBack";
  import type { Room } from "@/services/roomApi";

  type SortIconName =
    "arrow-up-down" | "arrow-down-a-z" | "arrow-up-z-a" | "clock-arrow-down" | "clock-arrow-up";

  const props = defineProps<{
    rooms: readonly Room[];
    activeRoomId?: string;
    hasActivity: (roomId: string) => boolean;
    hasUnread?: (roomId: string) => boolean;
    hasAnyUnread?: boolean;
  }>();
  const emit = defineEmits<{
    create: [];
    edit: [room: Room];
    remove: [room: Room];
    markRead: [room: Room];
    markAllRead: [];
  }>();
  const { t, locale } = useI18n();
  const router = useRouter();
  const open = ref(false);
  const searchQuery = ref("");
  const openMenuRoomId = ref<string>();
  const sortMenuOpen = ref(false);
  const sortAnnouncement = ref("");

  const { sortPreference, isCustomSort, setSortMode, setUnreadFirst } = useMobileProjectSort();

  const currentRoom = computed(() => props.rooms.find((room) => room.id === props.activeRoomId));
  const filteredRooms = computed(() => filterProjects(props.rooms, searchQuery.value));
  const displayedRooms = computed(() =>
    sortProjects(filteredRooms.value, sortPreference.value, {
      locale: locale.value,
      hasActivity: props.hasActivity,
    }),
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
    [t("navigation.projects"), currentRoom.value?.name].filter(Boolean).join(" · "),
  );

  const sortModeOptions = computed<
    readonly { value: MobileProjectSortMode; label: string; icon: SortIconName }[]
  >(() => [
    { value: "default", label: t("navigation.sortDefault"), icon: "arrow-up-down" },
    { value: "name-asc", label: t("navigation.sortNameAsc"), icon: "arrow-down-a-z" },
    { value: "name-desc", label: t("navigation.sortNameDesc"), icon: "arrow-up-z-a" },
    { value: "created-asc", label: t("navigation.sortCreatedAsc"), icon: "clock-arrow-down" },
    { value: "created-desc", label: t("navigation.sortCreatedDesc"), icon: "clock-arrow-up" },
  ]);

  const sortTriggerIcon = computed<SortIconName>(() => {
    if (sortPreference.value.mode === "name-asc") {
      return "arrow-down-a-z";
    }
    if (sortPreference.value.mode === "name-desc") {
      return "arrow-up-z-a";
    }
    if (sortPreference.value.mode === "created-asc") {
      return "clock-arrow-down";
    }
    if (sortPreference.value.mode === "created-desc") {
      return "clock-arrow-up";
    }
    return "arrow-up-down";
  });

  const sortTriggerShortLabel = computed(() => {
    if (sortPreference.value.mode === "name-asc") {
      return t("navigation.sortNameAscShort");
    }
    if (sortPreference.value.mode === "name-desc") {
      return t("navigation.sortNameDescShort");
    }
    if (sortPreference.value.mode === "created-asc") {
      return t("navigation.sortCreatedAscShort");
    }
    if (sortPreference.value.mode === "created-desc") {
      return t("navigation.sortCreatedDescShort");
    }
    if (sortPreference.value.unreadFirst) {
      return t("navigation.sortUnreadShort");
    }
    return t("navigation.sortDefaultShort");
  });

  const sortTriggerAriaLabel = computed(() => {
    const { mode, unreadFirst } = sortPreference.value;
    if (mode === "default" && unreadFirst) {
      return t("navigation.sortProjectsAria", { label: t("navigation.sortUnreadFirst") });
    }
    const label = sortTriggerShortLabel.value;
    return unreadFirst
      ? t("navigation.sortProjectsWithUnreadAria", { label })
      : t("navigation.sortProjectsAria", { label });
  });

  function sortModeLabel(mode: MobileProjectSortMode): string {
    if (mode === "name-asc") {
      return t("navigation.sortNameAsc");
    }
    if (mode === "name-desc") {
      return t("navigation.sortNameDesc");
    }
    if (mode === "created-asc") {
      return t("navigation.sortCreatedAsc");
    }
    if (mode === "created-desc") {
      return t("navigation.sortCreatedDesc");
    }
    return t("navigation.sortDefault");
  }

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
    const order = sortModeLabel(mode);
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
    }
  });

  watch(
    () => props.rooms.length,
    (count) => {
      if (count <= 1) {
        sortMenuOpen.value = false;
      }
    },
  );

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

  function handleSelectSortMode(value: unknown): void {
    if (!isMobileProjectSortMode(value) || value === sortPreference.value.mode) {
      return;
    }
    setSortMode(value);
    announceSortChange();
  }

  function handleToggleUnreadFirst(checked: boolean | "indeterminate"): void {
    const next = checked === true;
    if (next === sortPreference.value.unreadFirst) {
      return;
    }
    setUnreadFirst(next);
    announceSortChange();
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
    void router.push({ name: "room-entry", params: { roomId: room.id } });
  }

  function triggerEdit(room: Room): void {
    openMenuRoomId.value = undefined;
    sortMenuOpen.value = false;
    open.value = false;
    emit("edit", room);
  }

  function triggerDelete(room: Room): void {
    openMenuRoomId.value = undefined;
    sortMenuOpen.value = false;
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
  .mobile-project-sort-trigger {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    flex: none;
    min-width: 44px;
    min-height: 44px;
    padding: 0 10px;
    border: 1px solid hsl(var(--input));
    border-radius: var(--radius-sm);
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
    transition:
      border-color 150ms,
      background-color 150ms,
      color 150ms;
  }
  .mobile-project-sort-trigger:hover,
  .mobile-project-sort-trigger[aria-expanded="true"] {
    background: hsl(var(--muted));
  }
  .mobile-project-sort-trigger.is-active {
    border-color: hsl(var(--primary) / 0.45);
    background: var(--selection-background);
    color: hsl(var(--primary));
  }
  .mobile-project-sort-trigger.is-active:hover,
  .mobile-project-sort-trigger.is-active[aria-expanded="true"] {
    border-color: hsl(var(--primary) / 0.6);
  }
  .mobile-project-sort-trigger:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -2px;
  }
  .mobile-project-sort-icon {
    flex: none;
    width: 15px;
    height: 15px;
    color: hsl(var(--muted-foreground));
  }
  .mobile-project-sort-trigger.is-active .mobile-project-sort-icon {
    color: hsl(var(--primary));
  }
  .mobile-project-sort-unread-dot {
    flex: none;
  }
  :global(.room-switcher-menu.mobile-project-sort-menu) {
    min-width: 196px;
    max-width: min(260px, calc(100vw - 24px));
  }
  :global(.mobile-project-sort-option) {
    justify-content: space-between;
  }
  :global(.mobile-project-sort-option[data-state="checked"]) {
    color: hsl(var(--primary));
    font-weight: 500;
  }
  :global(.mobile-project-sort-option[data-state="checked"] svg) {
    color: hsl(var(--primary));
  }
  :global(.mobile-project-sort-option-main) {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  :global(.mobile-project-sort-option-dot) {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    flex: none;
  }
  :global(.mobile-project-sort-check) {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    flex: none;
    color: hsl(var(--primary));
  }
  :global(.mobile-project-sort-check svg) {
    width: 15px;
    height: 15px;
  }
  :global(.mobile-project-sort-separator) {
    height: 1px;
    margin: 4px 6px;
    background: hsl(var(--border));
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
