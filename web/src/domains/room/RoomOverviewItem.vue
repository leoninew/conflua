<template>
  <li class="project-overview-item" :class="{ 'is-current': active }">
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
      type="button"
      class="project-overview-choice"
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
      <button
        type="button"
        class="icon-button project-overview-row-btn"
        :aria-label="`${t('navigation.edit')} ${room.name}`"
        :title="t('navigation.edit')"
        @click.stop="emit('edit')"
      >
        <AppIcon name="edit" />
      </button>
      <button
        type="button"
        class="icon-button project-overview-row-btn is-danger"
        :aria-label="`${t('common.delete')} ${room.name}`"
        :title="t('common.delete')"
        @click.stop="emit('delete')"
      >
        <AppIcon name="trash" />
      </button>
    </div>
  </li>
</template>

<script setup lang="ts">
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
