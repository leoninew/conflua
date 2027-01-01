<template>
  <li
    class="project-overview-item"
    :class="{
      'is-direct': directRoom,
      'is-current': active,
      'is-collapsed': collapsed && !directRoom,
      'is-highlighted': highlighted,
      'is-keyboard-highlighted': keyboardHighlighted,
    }"
    :data-highlighted="highlighted ? 'true' : undefined"
    :data-keyboard-highlighted="keyboardHighlighted ? 'true' : undefined"
    @contextmenu="handleRowContextMenu"
  >
    <button
      v-if="draggable && !directRoom"
      type="button"
      class="project-overview-grip"
      :aria-label="t('navigation.reorderRoom', { name: displayName })"
      :title="t('navigation.reorderRoom', { name: displayName })"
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
      :aria-keyshortcuts="draggable && !directRoom ? 'Alt+ArrowUp Alt+ArrowDown' : undefined"
      @click="emit('select')"
      @keydown.alt.up="handleAltMove(-1, $event)"
      @keydown.alt.down="handleAltMove(1, $event)"
    >
      <AppIcon v-if="directRoom" name="chat" class="project-overview-direct-icon" />
      <span class="project-overview-item-main">
        <span class="project-overview-item-name">{{ displayName }}</span>
        <span v-if="displayPath" class="project-overview-item-path">{{
          formatProjectPathSummary(displayPath)
        }}</span>
      </span>
      <span
        v-if="collapsed && !directRoom"
        class="status-badge status-badge-pill project-overview-collapsed-badge"
      >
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
            :aria-label="t('navigation.manageRoom', { name: displayName })"
            :title="t('navigation.manageRoom', { name: displayName })"
            @click.stop
          >
            <AppIcon name="more" />
          </button>
        </DropdownMenuTrigger>
        <DropdownMenuPortal>
          <DropdownMenuContent
            class="room-switcher-menu"
            :aria-label="t('navigation.manageRoom', { name: displayName })"
            side="bottom"
            align="end"
            :side-offset="4"
            :collision-padding="12"
          >
            <template
              v-for="(entry, entryIndex) in menuEntries"
              :key="entry.kind === 'separator' ? `sep-${entryIndex}` : entry.key"
            >
              <DropdownMenuSeparator
                v-if="entry.kind === 'separator'"
                class="context-menu-separator"
              />
              <DropdownMenuItem
                v-else
                class="room-menu-action"
                :class="{ 'room-menu-danger': entry.tone === 'destructive' }"
                :disabled="entry.disabled"
                @select="runAction(entry.key)"
              >
                <AppIcon :name="entry.icon" />{{ t(entry.labelKey) }}
              </DropdownMenuItem>
            </template>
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
    DropdownMenuSeparator,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import {
    displayRoomName,
    formatProjectPathSummary,
    isDirectRoom,
    omitRoomMenuEntries,
    projectDisplayPath,
  } from "@/domains/room/projectDisplay";
  import {
    buildRoomActions,
    buildRoomContextMenuItems,
    type RoomActionKey,
  } from "@/domains/room/roomActions";
  import { openContextMenuFromEvent } from "@/services/contextMenu";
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
    openEditor: [];
    move: [delta: -1 | 1];
  }>();

  const { t } = useI18n();
  const directRoom = computed(() => isDirectRoom(props.room));
  const displayName = computed(() => displayRoomName(props.room, t));
  const showMarkRead = computed(() => props.hasUnread ?? props.hasActivity);
  const displayPath = computed(() => projectDisplayPath(props.room));
  const hasDraft = computed(() => !props.active && hasRoomDraft(props.room.id));
  const showOpenActions = computed(
    () => props.canOpenWorkspace ?? (canOpenLocalDesktopWorkspace.value && !isMobileViewport()),
  );
  const actionParams = computed(() => ({
    room: props.room,
    hasUnread: showMarkRead.value,
    canOpenWorkspace: showOpenActions.value,
    collapsed: props.collapsed,
    canCollapse: props.canCollapse,
    showCollapseAction: !directRoom.value && props.showCollapseAction,
  }));
  const menuEntries = computed(() =>
    omitRoomMenuEntries(buildRoomActions(actionParams.value), props.room),
  );

  function runAction(actionKey: RoomActionKey): void {
    switch (actionKey) {
      case "markRead":
        emit("markRead");
        return;
      case "edit":
        emit("edit");
        return;
      case "collapse":
        emit("collapse");
        return;
      case "uncollapse":
        emit("uncollapse");
        return;
      case "openExplorer":
        emit("openExplorer");
        return;
      case "openTerminal":
        emit("openTerminal");
        return;
      case "openEditor":
        emit("openEditor");
        return;
      case "delete":
        emit("delete");
        return;
    }
  }

  function handleRowContextMenu(event: MouseEvent): void {
    openContextMenuFromEvent(event, {
      ariaLabel: t("navigation.manageRoom", { name: displayName.value }),
      items: omitRoomMenuEntries(
        buildRoomContextMenuItems({
          ...actionParams.value,
          t,
          onAction: runAction,
        }),
        props.room,
      ),
    });
  }

  function handleAltMove(delta: -1 | 1, event: KeyboardEvent): void {
    if (!props.draggable || directRoom.value) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    emit("move", delta);
  }
</script>

<style scoped>
  .project-overview-direct-icon {
    flex: none;
    width: 16px;
    height: 16px;
    color: hsl(var(--primary));
  }
  .project-overview-item.is-collapsed .project-overview-item-name {
    color: hsl(var(--muted-foreground));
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
