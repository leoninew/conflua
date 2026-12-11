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
    <div v-if="rooms.length > 0" class="mobile-project-search">
      <AppInput
        v-model="searchQuery"
        :placeholder="t('navigation.searchProjectsPlaceholder')"
        :aria-label="t('navigation.searchProjects')"
        :clear-label="t('navigation.clearProjectSearch')"
        autocomplete="off"
      />
    </div>

    <div v-if="filteredRooms.length" class="mobile-project-list" role="list">
      <div
        v-for="room in filteredRooms"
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
      <AppButton class="mobile-project-create-btn" variant="primary" @click="triggerCreate">
        <template #icon><AppIcon name="plus" /></template>
        {{ t("navigation.createProject") }}
      </AppButton>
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
  import { useRouter } from "vue-router";

  import AppButton from "@/components/AppButton.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppSheet from "@/components/AppSheet.vue";
  import {
    countUnreadProjects,
    filterProjects,
    formatProjectPathSummary,
    projectDisplayPath,
  } from "@/domains/room/projectDisplay";
  import { useBackHandler } from "@/services/mobileBack";
  import type { Room } from "@/services/roomApi";

  const props = defineProps<{
    rooms: readonly Room[];
    activeRoomId?: string;
    hasActivity: (roomId: string) => boolean;
  }>();
  const emit = defineEmits<{ create: []; edit: [room: Room]; remove: [room: Room] }>();
  const { t } = useI18n();
  const router = useRouter();
  const open = ref(false);
  const searchQuery = ref("");
  const openMenuRoomId = ref<string>();

  const currentRoom = computed(() => props.rooms.find((room) => room.id === props.activeRoomId));
  const filteredRooms = computed(() => filterProjects(props.rooms, searchQuery.value));
  const hasOtherUnread = computed(
    () => countUnreadProjects(props.rooms, props.activeRoomId, props.hasActivity) > 0,
  );
  const triggerAriaLabel = computed(() =>
    [t("navigation.projects"), currentRoom.value?.name].filter(Boolean).join(" · "),
  );

  watch(open, (show) => {
    openMenuRoomId.value = undefined;
    if (show) {
      searchQuery.value = "";
    }
  });

  useBackHandler(
    () => Boolean(openMenuRoomId.value),
    () => {
      openMenuRoomId.value = undefined;
    },
  );

  function setMenuOpen(roomId: string, isOpen: boolean): void {
    if (isOpen) {
      openMenuRoomId.value = roomId;
    } else if (openMenuRoomId.value === roomId) {
      openMenuRoomId.value = undefined;
    }
  }

  function selectRoom(room: Room): void {
    openMenuRoomId.value = undefined;
    open.value = false;
    void router.push({ name: "room-entry", params: { roomId: room.id } });
  }

  function triggerEdit(room: Room): void {
    openMenuRoomId.value = undefined;
    open.value = false;
    emit("edit", room);
  }

  function triggerDelete(room: Room): void {
    openMenuRoomId.value = undefined;
    open.value = false;
    emit("remove", room);
  }

  function triggerCreate(): void {
    openMenuRoomId.value = undefined;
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
  .mobile-project-search {
    margin-bottom: 10px;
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
  .mobile-project-create-btn {
    width: 100%;
    min-height: 44px;
  }
</style>
