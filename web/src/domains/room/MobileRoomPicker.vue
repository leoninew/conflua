<template>
  <DropdownMenuRoot v-model:open="open" :modal="false">
    <DropdownMenuTrigger as-child>
      <button
        ref="trigger"
        type="button"
        class="mobile-room-trigger"
        :aria-label="[t('navigation.projects'), currentRoom?.name].filter(Boolean).join(' · ')"
      >
        <span>{{ currentRoom?.name ?? t("navigation.projects") }}</span>
        <AppIcon name="chevron-down" />
      </button>
    </DropdownMenuTrigger>
    <DropdownMenuPortal>
      <DropdownMenuContent
        class="room-switcher-menu mobile-room-menu"
        side="bottom"
        align="start"
        :side-offset="8"
        :collision-padding="8"
        :aria-label="t('navigation.projects')"
        @close-auto-focus="runPendingAction"
      >
        <DropdownMenuGroup v-if="rooms.length" class="mobile-room-list">
          <div v-for="room in rooms" :key="room.id">
            <div class="mobile-room-row">
              <DropdownMenuItem
                class="room-menu-action mobile-room-choice"
                :aria-current="room.id === activeRoomId ? 'true' : undefined"
                :aria-description="hasActivity(room.id) ? t('navigation.newMessages') : undefined"
                @select="selectRoom(room)"
              >
                <span class="mobile-room-name">{{ room.name }}</span>
                <AppIcon v-if="room.id === activeRoomId" name="check" />
                <span v-else-if="hasActivity(room.id)" class="navigation-message-dot" />
              </DropdownMenuItem>
              <DropdownMenuItem
                class="room-menu-action mobile-room-more"
                :aria-label="t('navigation.manageRoom', { name: room.name })"
                :aria-expanded="expandedId === room.id"
                @select.prevent="expandedId = expandedId === room.id ? undefined : room.id"
              >
                <AppIcon name="more" />
              </DropdownMenuItem>
            </div>
            <div v-if="expandedId === room.id" class="mobile-room-actions">
              <DropdownMenuItem
                class="room-menu-action"
                @select="closeFor(() => emit('edit', room))"
              >
                <AppIcon name="edit" />{{ t("navigation.edit") }}
              </DropdownMenuItem>
              <DropdownMenuItem
                class="room-menu-action room-menu-danger"
                @select="closeFor(() => emit('remove', room))"
              >
                <AppIcon name="trash" />{{ t("common.delete") }}
              </DropdownMenuItem>
            </div>
          </div>
        </DropdownMenuGroup>
        <p v-else class="session-state mobile-room-empty" role="status">
          {{ t("navigation.noProjects") }}
        </p>
        <DropdownMenuSeparator class="mobile-room-separator" />
        <DropdownMenuItem class="room-menu-action" @select="closeFor(() => emit('create'))">
          <AppIcon name="plus" />{{ t("navigation.createProject") }}
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenuPortal>
  </DropdownMenuRoot>
</template>

<script setup lang="ts">
  import {
    DropdownMenuContent,
    DropdownMenuGroup,
    DropdownMenuItem,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRouter } from "vue-router";

  import AppIcon from "@/components/AppIcon.vue";
  import type { Room } from "@/services/roomApi";

  const props = defineProps<{
    rooms: readonly Room[];
    activeRoomId?: string;
    hasActivity: (roomId: string) => boolean;
  }>();
  const emit = defineEmits<{ create: []; edit: [room: Room]; remove: [room: Room] }>();
  const { t } = useI18n();
  const router = useRouter();
  const trigger = ref<HTMLButtonElement>();
  const open = ref(false);
  const expandedId = ref<string>();
  let pendingAction: (() => void) | undefined;
  const currentRoom = computed(() => props.rooms.find((room) => room.id === props.activeRoomId));
  watch(open, (show) => {
    if (show) {
      expandedId.value = undefined;
    }
  });

  function selectRoom(room: Room): void {
    void router.push({ name: "room-entry", params: { roomId: room.id } });
  }

  function closeFor(action: () => void): void {
    pendingAction = action;
  }

  function runPendingAction(event: Event): void {
    const action = pendingAction;
    pendingAction = undefined;
    if (action) {
      event.preventDefault();
      trigger.value?.focus();
      action();
    }
  }
</script>

<style>
  .mobile-room-trigger {
    display: flex;
    align-items: center;
    align-self: center;
    gap: 4px;
    min-width: 0;
    max-width: 100%;
    min-height: 44px;
    padding: 0 8px;
    border-radius: 6px;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 500;
  }
  .mobile-room-trigger span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mobile-room-trigger svg {
    width: 16px;
    height: 16px;
    flex: none;
  }
  .mobile-room-trigger:hover,
  .mobile-room-trigger[data-state="open"] {
    background: hsl(var(--muted));
  }
  .mobile-room-trigger:focus-visible {
    outline: 1px solid hsl(var(--muted-foreground) / 0.7);
    outline-offset: -1px;
  }
  .room-switcher-menu.mobile-room-menu {
    display: flex;
    flex-direction: column;
    width: max-content;
    max-width: min(300px, var(--reka-dropdown-menu-content-available-width));
  }
  .mobile-room-list {
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
  }
  .mobile-room-row {
    display: flex;
    gap: 4px;
  }
  .mobile-room-menu .room-menu-action {
    min-height: 44px;
  }
  .mobile-room-menu svg {
    flex-shrink: 0;
  }
  .mobile-room-choice {
    flex: 1 1 auto;
    min-width: 0;
    justify-content: space-between;
    white-space: normal;
  }
  .mobile-room-choice[aria-current] svg {
    color: hsl(var(--primary));
  }
  .mobile-room-name {
    overflow-wrap: anywhere;
  }
  .mobile-room-more {
    flex: 0 0 44px;
    justify-content: center;
  }
  .mobile-room-actions {
    display: flex;
    justify-content: flex-end;
  }
  .mobile-room-empty {
    padding: 8px 10px;
  }
  .mobile-room-separator {
    flex-shrink: 0;
    height: 1px;
    margin: 4px 0;
    background: hsl(var(--border));
  }
</style>
