<template>
  <li
    class="project-overview-item"
    :class="{ 'is-current': active, 'is-highlighted': highlighted }"
    :data-highlighted="highlighted ? 'true' : undefined"
  >
    <button
      v-if="draggable"
      type="button"
      class="project-overview-grip"
      :aria-label="t('navigation.reorderRoom', { name: room.name })"
      :title="t('navigation.reorderRoom', { name: room.name })"
      aria-keyshortcuts="Alt+ArrowUp Alt+ArrowDown"
      @keydown.alt.up.prevent.stop="emit('move', -1)"
      @keydown.alt.down.prevent.stop="emit('move', 1)"
    >
      <AppIcon name="grip" />
    </button>
    <button
      :id="choiceId"
      type="button"
      role="option"
      class="project-overview-choice"
      :aria-selected="highlighted || active ? 'true' : 'false'"
      :aria-current="active ? 'page' : undefined"
      :title="displayPath"
      :aria-keyshortcuts="draggable ? 'Alt+ArrowUp Alt+ArrowDown' : undefined"
      @click="emit('select')"
      @keydown.alt.up="handleAltMove(-1, $event)"
      @keydown.alt.down="handleAltMove(1, $event)"
    >
      <span class="project-overview-item-main">
        <span class="project-overview-item-name">{{ room.name }}</span>
        <span v-if="displayPath" class="project-overview-item-path">{{
          formatProjectPathSummary(displayPath)
        }}</span>
      </span>
      <span class="project-overview-status" aria-hidden="true">
        <AppIcon v-if="active" name="check" />
        <span v-else-if="hasActivity" class="navigation-message-dot" />
      </span>
    </button>
    <div class="project-overview-row-actions">
      <DropdownMenuRoot>
        <DropdownMenuTrigger as-child>
          <button
            type="button"
            class="icon-button project-overview-row-btn"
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
            <DropdownMenuItem class="room-menu-action" @select="emit('edit')">
              <AppIcon name="edit" />{{ t("navigation.edit") }}
            </DropdownMenuItem>
            <DropdownMenuItem class="room-menu-action room-menu-danger" @select="emit('delete')">
              <AppIcon name="trash" />{{ t("common.delete") }}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenuPortal>
      </DropdownMenuRoot>
    </div>
  </li>
</template>

<script setup lang="ts">
  import {
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import { formatProjectPathSummary, projectDisplayPath } from "@/domains/room/projectDisplay";
  import type { Room } from "@/services/roomApi";

  const props = defineProps<{
    room: Room;
    active: boolean;
    hasActivity: boolean;
    draggable?: boolean;
    highlighted?: boolean;
    choiceId?: string;
  }>();

  const emit = defineEmits<{
    select: [];
    edit: [];
    delete: [];
    move: [delta: -1 | 1];
  }>();

  const { t } = useI18n();
  const displayPath = computed(() => projectDisplayPath(props.room));

  function handleAltMove(delta: -1 | 1, event: KeyboardEvent): void {
    if (!props.draggable) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    emit("move", delta);
  }
</script>
