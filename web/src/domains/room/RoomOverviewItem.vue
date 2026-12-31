<template>
  <li
    class="project-overview-item"
    :class="{
      'is-current': active,
      'is-collapsed': collapsed,
      'is-highlighted': highlighted,
      'is-keyboard-highlighted': keyboardHighlighted,
    }"
    :data-highlighted="highlighted ? 'true' : undefined"
    :data-keyboard-highlighted="keyboardHighlighted ? 'true' : undefined"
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
      :aria-description="hasActivity ? t('navigation.newMessages') : undefined"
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
      <span v-if="collapsed" class="project-overview-collapsed-badge">
        {{ t("navigation.collapsed") }}
      </span>
      <span
        v-if="hasDraft"
        class="project-overview-draft-badge"
        :title="t('navigation.hasDraft')"
        aria-hidden="true"
      >
        <AppIcon name="edit" />
      </span>
      <span class="project-overview-status" aria-hidden="true">
        <AppIcon v-if="active" name="check" />
        <span v-else-if="hasActivity" class="navigation-message-dot" />
      </span>
    </button>
    <div class="project-overview-row-actions">
      <DropdownMenuRoot :open="menuOpen" @update:open="emit('update:menuOpen', $event)">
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
            <DropdownMenuItem
              v-if="showMarkRead"
              class="room-menu-action"
              @select="emit('markRead')"
            >
              <AppIcon name="check-check" />{{ t("navigation.markRoomRead") }}
            </DropdownMenuItem>
            <DropdownMenuItem class="room-menu-action" @select="emit('edit')">
              <AppIcon name="edit" />{{ t("navigation.edit") }}
            </DropdownMenuItem>
            <DropdownMenuItem
              v-if="showCollapseAction && collapsed"
              class="room-menu-action"
              @select="emit('uncollapse')"
            >
              <AppIcon name="chevrons-up-down" />{{ t("navigation.uncollapse") }}
            </DropdownMenuItem>
            <DropdownMenuItem
              v-else-if="showCollapseAction"
              class="room-menu-action"
              :disabled="!canCollapse"
              @select="emit('collapse')"
            >
              <AppIcon name="chevrons-down-up" />{{ t("navigation.collapse") }}
            </DropdownMenuItem>
            <template v-if="showOpenActions">
              <DropdownMenuItem class="room-menu-action" @select="emit('openExplorer')">
                <AppIcon name="folder-open" />{{ t("desktopShell.openInExplorer") }}
              </DropdownMenuItem>
              <DropdownMenuItem class="room-menu-action" @select="emit('openTerminal')">
                <AppIcon name="terminal" />{{ t("desktopShell.openInTerminal") }}
              </DropdownMenuItem>
            </template>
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
  import { canOpenLocalDesktopWorkspace } from "@/services/desktopShellUx";
  import { isMobileViewport } from "@/services/keyboardShortcuts";
  import type { Room } from "@/services/roomApi";
  import { hasRoomDraft } from "@/stores/messageDrafts";

  const props = defineProps<{
    room: Room;
    active: boolean;
    hasActivity: boolean;
    hasUnread?: boolean;
    draggable?: boolean;
    highlighted?: boolean;
    keyboardHighlighted?: boolean;
    choiceId?: string;
    canOpenWorkspace?: boolean;
    collapsed?: boolean;
    canCollapse?: boolean;
    showCollapseAction?: boolean;
    menuOpen?: boolean;
  }>();

  const emit = defineEmits<{
    "update:menuOpen": [open: boolean];
    select: [];
    markRead: [];
    edit: [];
    collapse: [];
    uncollapse: [];
    delete: [];
    openExplorer: [];
    openTerminal: [];
    move: [delta: -1 | 1];
  }>();

  const { t } = useI18n();
  const showMarkRead = computed(() => props.hasUnread ?? props.hasActivity);
  const displayPath = computed(() => projectDisplayPath(props.room));
  const hasDraft = computed(() => !props.active && hasRoomDraft(props.room.id));
  const showOpenActions = computed(
    () =>
      (props.canOpenWorkspace ?? (canOpenLocalDesktopWorkspace.value && !isMobileViewport())) &&
      Boolean(props.room.workspacePath),
  );

  function handleAltMove(delta: -1 | 1, event: KeyboardEvent): void {
    if (!props.draggable) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    emit("move", delta);
  }
</script>

<style scoped>
  .project-overview-item.is-collapsed .project-overview-item-name {
    color: hsl(var(--muted-foreground));
  }
  .project-overview-collapsed-badge {
    display: inline-flex;
    align-items: center;
    flex: none;
    padding: 1px 6px;
    border-radius: 999px;
    background: hsl(var(--muted));
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
  }
  .project-overview-draft-badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    color: hsl(var(--muted-foreground) / 0.72);
  }
  .project-overview-draft-badge :deep(svg) {
    width: 12px;
    height: 12px;
  }
</style>
