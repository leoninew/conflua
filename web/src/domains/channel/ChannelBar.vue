<template>
  <RoomSidebarSection
    :title="t(directMode ? 'direct.chatsLabel' : 'channel.label')"
    :action-label="t(directMode ? 'direct.newChat' : 'channel.create')"
    :busy="disabled"
    :creating="creating"
    @create="$emit('create')"
  >
    <template #actions>
      <button
        v-if="hasOtherUnreadInRoom"
        type="button"
        class="icon-button"
        :aria-label="t('channel.markRoomRead')"
        :title="t('channel.markRoomRead')"
        :disabled="disabled"
        @click="handleMarkRoomRead"
      >
        <AppIcon name="check-check" />
      </button>
    </template>
    <nav
      class="sidebar-list sidebar-channel-list"
      :aria-label="t(directMode ? 'direct.chatsNavigation' : 'channel.navigation')"
    >
      <TooltipProvider :delay-duration="200" :skip-delay-duration="0">
        <TreeRoot
          v-slot="{ flattenItems }"
          :expanded="expandedKeys"
          :model-value="selectedTreeNode"
          :items="channelTree"
          :get-key="(node) => node.key"
          :get-children="getNodeChildren"
          selection-behavior="replace"
          class="sidebar-tree-root"
          :aria-label="t(directMode ? 'direct.chatsNavigation' : 'channel.navigation')"
          @update:expanded="handleExpandedChange"
          @dragleave="handleTreeDragLeave"
        >
          <TreeItem
            v-for="item in flattenItems"
            :key="item._id"
            v-bind="item.bind"
            :draggable="
              !disabled &&
              !isInlineRenamingNode(item.value) &&
              canDragChannelNode(item.value, channels.length)
            "
            class="sidebar-tree-item channel-tree-item"
            :class="{
              'is-active': item._id === selectedKey,
              'is-inline-renaming': isInlineRenamingNode(item.value),
              'is-folder': item.value.kind === 'archived-root',
              'is-channel-static': item.value.kind === 'archived-status',
              'is-channel-load-more': item.value.kind === 'archived-load-more',
              'is-dragging': item._id === draggingKey,
              'is-drop-before': dropTarget?.key === item._id && dropTarget.placement === 'before',
              'is-drop-after': dropTarget?.key === item._id && dropTarget.placement === 'after',
            }"
            :aria-label="treeItemAriaLabel(item.value)"
            :aria-current="
              (item.value.kind === 'default' ||
                item.value.kind === 'custom' ||
                item.value.kind === 'archived') &&
              item.value.channel.id === channelId
                ? 'page'
                : undefined
            "
            :aria-expanded="item.value.kind === 'archived-root' ? expanded : undefined"
            @select.prevent="selectTreeNode(item.value, $event)"
            @toggle.prevent="handleNodeToggle(item.value)"
            @contextmenu="handleTreeItemContextMenu($event, item.value)"
            @keydown.right.self="handleNodeKeyRight(item.value, $event)"
            @keydown.alt.up.prevent.stop="handleKeyboardMove(item.value, -1)"
            @keydown.alt.down.prevent.stop="handleKeyboardMove(item.value, 1)"
            @dragstart="handleDragStart($event, item.value)"
            @dragover="handleDragOver($event, item.value)"
            @dragleave="handleDragLeave($event, item.value)"
            @drop="handleDrop($event, item.value)"
            @dragend="clearDragState"
          >
            <span
              v-for="(segment, colIndex) in treeGuidesByKey.get(item._id) ?? []"
              :key="colIndex"
              class="sidebar-tree-guide"
              :class="`is-${segment}`"
              aria-hidden="true"
            />

            <span
              v-if="item.value.kind === 'archived-root'"
              class="sidebar-tree-row"
              :class="{ 'has-stem': expanded && item.value.children.length > 0 }"
            >
              <span class="member-identity">
                <button
                  type="button"
                  class="sidebar-tree-toggle"
                  tabindex="-1"
                  :aria-label="t('channel.archived')"
                  :aria-expanded="expanded"
                  @click.stop="toggleArchivedExpanded"
                >
                  <AppIcon :name="expanded ? 'folder-open' : 'folder'" class="member-marker" />
                </button>
                <span class="member-name">{{ t("channel.archived") }}</span>
              </span>
            </span>

            <span
              v-else-if="item.value.kind === 'archived-status'"
              class="sidebar-tree-row channel-archived-status-row"
              :role="item.value.status === 'loading' ? 'status' : undefined"
            >
              {{ archivedStatusText(item.value.status) }}
            </span>

            <span
              v-else-if="item.value.kind === 'archived-load-more'"
              class="sidebar-tree-row channel-archived-load-more-row"
              :aria-busy="item.value.loading || undefined"
            >
              <AppSpinner v-if="item.value.loading" class="channel-load-more-spinner" />
              <span>{{
                item.value.loading ? t("common.loading") : t("channel.loadMoreArchived")
              }}</span>
            </span>

            <span
              v-else
              class="sidebar-tree-row channel-tree-row"
              :class="{
                'has-channel-menu': hasChannelMenu(item.value) && !isInlineRenamingNode(item.value),
                'is-inline-renaming': isInlineRenamingNode(item.value),
              }"
            >
              <span
                v-if="isInlineRenamingNode(item.value)"
                class="member-identity channel-tree-identity channel-inline-rename-wrap"
                @click.stop
                @mousedown.stop
                @pointerdown.stop
              >
                <AppIcon :name="channelNodeIcon(item.value)" class="member-marker" />
                <input
                  :ref="setInlineRenameInputRef"
                  v-model="inlineRenameDraft"
                  type="text"
                  class="channel-inline-rename-input"
                  :class="{ 'is-invalid': inlineRenameError }"
                  :maxlength="CHANNEL_NAME_MAX_LENGTH"
                  :disabled="disabled || inlineRenameSaving"
                  :aria-label="t('channel.name')"
                  :aria-invalid="inlineRenameError || undefined"
                  autocomplete="off"
                  spellcheck="false"
                  enterkeyhint="done"
                  data-testid="channel-inline-rename-input"
                  @input="inlineRenameError = false"
                  @click.stop
                  @mousedown.stop
                  @pointerdown.stop
                  @keydown.stop="handleInlineRenameKeydown($event, item.value.channel)"
                  @blur="handleInlineRenameBlur(item.value.channel)"
                />
              </span>
              <TooltipRoot
                v-else
                :disabled="isChannelTooltipDisabled(item.value.channel)"
                disable-hoverable-content
                ignore-non-keyboard-focus
              >
                <TooltipTrigger as-child>
                  <span
                    class="member-identity channel-tree-identity"
                    :aria-description="
                      item.value.kind !== 'archived' && hasActivity(item.value.channel)
                        ? t('navigation.newMessages')
                        : undefined
                    "
                  >
                    <AppIcon :name="channelNodeIcon(item.value)" class="member-marker" />
                    <span class="member-name">{{ channelNodeLabel(item.value) }}</span>
                    <span
                      v-if="hasDraft(item.value)"
                      class="channel-draft-badge"
                      :title="t('channel.hasDraft')"
                      aria-hidden="true"
                    >
                      <AppIcon name="edit" />
                    </span>
                    <span
                      v-if="item.value.kind !== 'archived' && hasActivity(item.value.channel)"
                      class="navigation-message-dot"
                      aria-hidden="true"
                    />
                  </span>
                </TooltipTrigger>
                <TooltipPortal v-if="!isChannelTooltipDisabled(item.value.channel)">
                  <div class="channel-tree-tooltip-layer">
                    <TooltipContent
                      class="channel-tree-tooltip"
                      :aria-label="channelDescriptionTooltip(item.value.channel)"
                      :side-offset="6"
                      :collision-padding="12"
                      hide-when-detached
                    >
                      {{ channelDescriptionTooltip(item.value.channel) }}
                      <TooltipArrow class="channel-tree-tooltip-arrow" />
                    </TooltipContent>
                  </div>
                </TooltipPortal>
              </TooltipRoot>

              <DropdownMenuRoot
                v-if="hasChannelMenu(item.value) && !isInlineRenamingNode(item.value)"
                :modal="false"
                :open="openMenuKey === item._id"
                @update:open="setRowMenuOpen(item._id, $event)"
              >
                <DropdownMenuTrigger as-child>
                  <button
                    type="button"
                    class="channel-menu-button"
                    :aria-label="t('channel.manage', { name: channelNodeLabel(item.value) })"
                    :title="t('channel.manage', { name: channelNodeLabel(item.value) })"
                    :disabled="disabled"
                    @click.stop
                  >
                    <AppIcon name="more" />
                  </button>
                </DropdownMenuTrigger>
                <DropdownMenuPortal>
                  <DropdownMenuContent
                    class="room-switcher-menu"
                    :aria-label="t('channel.manage', { name: channelNodeLabel(item.value) })"
                    side="bottom"
                    align="end"
                    :side-offset="4"
                    :collision-padding="12"
                    @close-auto-focus="handleMenuCloseAutoFocus"
                  >
                    <template
                      v-for="(entry, entryIndex) in channelMenuEntries(item.value)"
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
                        @select="runChannelAction(entry.key, item.value.channel)"
                      >
                        <AppIcon :name="entry.icon" />{{ t(entry.labelKey) }}
                      </DropdownMenuItem>
                    </template>
                  </DropdownMenuContent>
                </DropdownMenuPortal>
              </DropdownMenuRoot>
            </span>
          </TreeItem>
        </TreeRoot>
      </TooltipProvider>
    </nav>
  </RoomSidebarSection>
</template>

<script setup lang="ts">
  import {
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
    TooltipArrow,
    TooltipContent,
    TooltipPortal,
    TooltipProvider,
    TooltipRoot,
    TooltipTrigger,
    TreeItem,
    TreeRoot,
    type TreeItemSelectEvent,
  } from "reka-ui";
  import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon, { type AppIconName } from "@/components/AppIcon.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import { runtimeIconName } from "@/domains/direct/directModelSelection";
  import {
    buildChannelActions,
    buildChannelContextMenuItems,
    canOpenLocalChannelWorkspace,
    isChannelActionNode,
    type ChannelActionKey,
    type ChannelActionNode,
    type ChannelMenuEntry,
  } from "@/domains/channel/channelActions";
  import { channelDescriptionTooltip, channelIconName } from "@/domains/channel/channelDisplay";
  import { CHANNEL_NAME_MAX_LENGTH } from "@/domains/channel/channelName";
  import {
    ARCHIVED_ROOT_KEY,
    buildChannelTree,
    canDragChannelNode,
    canDropChannelNode,
    channelNodeKey,
    computeChannelTreeGuides,
    findChannelTreeNode,
    reorderCustomChannels,
    type ArchivedStatusKind,
    type ChannelDropPlacement,
    type ChannelTreeNode,
  } from "@/domains/channel/channelTree";
  import RoomSidebarSection from "@/domains/room/RoomSidebarSection.vue";
  import { ApiClientError, describeApiError } from "@/services/api";
  import type { Channel } from "@/services/channelApi";
  import { onContextMenuOpen, openContextMenuFromEvent } from "@/services/contextMenu";
  import {
    canOpenLocalDesktopWorkspace,
    openWorkspaceInEditor,
    openWorkspaceInExplorer,
    openWorkspaceInTerminal,
    type DesktopWorkspaceOpenResult,
  } from "@/services/desktopShellUx";
  import { useChannelsStore } from "@/stores/channels";
  import { useDirectChatStore } from "@/stores/directChat";
  import { hasChannelDraft } from "@/stores/messageDrafts";
  import { useNavigationActivity } from "@/stores/navigationActivity";
  import { useToastsStore } from "@/stores/toasts";

  const { t } = useI18n();
  const props = defineProps<{
    roomId?: string;
    defaultChannel?: Channel;
    archivedChannels: Channel[];
    archivedTotal?: number;
    channelId?: string;
    directMode?: boolean;
    disabled: boolean;
    creating?: boolean;
    inlineRenamingChannelId?: string;
    inlineRenameSaving?: boolean;
  }>();
  const emit = defineEmits<{
    create: [];
    select: [channelId: string];
    move: [channelId: string, offset: number];
    viewDetails: [channel: Channel];
    edit: [channel: Channel];
    export: [channel: Channel];
    archive: [channel: Channel];
    clear: [channel: Channel];
    unarchive: [channel: Channel];
    delete: [channel: Channel];
    commitInlineRename: [payload: { channel: Channel; name: string; source: "enter" | "blur" }];
    cancelInlineRename: [channelId: string];
  }>();
  const channels = defineModel<Channel[]>("channels", { required: true });

  const channelsStore = useChannelsStore();
  const directChatStore = useDirectChatStore();
  const activity = useNavigationActivity();
  const toasts = useToastsStore();
  const expanded = ref(false);

  const effectiveRoomId = computed(
    () => props.roomId ?? props.defaultChannel?.roomId ?? props.archivedChannels[0]?.roomId,
  );
  const archivedLoaded = computed(() =>
    effectiveRoomId.value ? channelsStore.archivedLoaded(effectiveRoomId.value) : false,
  );
  const archivedLoading = computed(() =>
    effectiveRoomId.value ? channelsStore.archivedLoading(effectiveRoomId.value) : false,
  );
  const archivedLoadingMore = computed(() =>
    effectiveRoomId.value ? channelsStore.archivedLoadingMore(effectiveRoomId.value) : false,
  );
  const archivedCount = computed(() =>
    Math.max(props.archivedTotal ?? 0, props.archivedChannels.length),
  );
  const hasMoreArchived = computed(
    () => archivedLoaded.value && props.archivedChannels.length < archivedCount.value,
  );
  const currentArchivedChannel = computed(() => {
    const roomId = effectiveRoomId.value;
    if (!roomId || !props.channelId) {
      return undefined;
    }
    const found = channelsStore.channel(roomId, props.channelId);
    return found?.status === "archived" ? found : undefined;
  });
  const displayedArchived = computed(() => {
    const recent = props.archivedChannels;
    const current = currentArchivedChannel.value;
    if (current && !recent.some((item) => item.id === current.id)) {
      return [...recent, current];
    }
    return recent;
  });
  const archivedStatus = computed<ArchivedStatusKind | undefined>(() => {
    if (archivedLoading.value && !displayedArchived.value.length) {
      return "loading";
    }
    if (archivedLoaded.value && !displayedArchived.value.length) {
      return "empty";
    }
    return undefined;
  });

  const expandedKeys = computed(() => (expanded.value ? [ARCHIVED_ROOT_KEY] : []));
  const channelTree = computed(() =>
    buildChannelTree({
      defaultChannel: props.defaultChannel,
      customChannels: channels.value,
      showArchivedRoot: Boolean(effectiveRoomId.value),
      archivedExpanded: expanded.value,
      archivedStatus: archivedStatus.value,
      archivedChannels: displayedArchived.value,
      hasMoreArchived: hasMoreArchived.value,
      loadingMoreArchived: archivedLoadingMore.value,
    }),
  );
  const treeGuidesByKey = computed(() =>
    computeChannelTreeGuides(channelTree.value, expandedKeys.value),
  );
  const selectedKey = computed(() =>
    props.channelId ? channelNodeKey(props.channelId) : undefined,
  );
  const selectedTreeNode = computed(() =>
    selectedKey.value ? findChannelTreeNode(channelTree.value, selectedKey.value) : undefined,
  );

  function getNodeChildren(node: ChannelTreeNode): ChannelTreeNode[] | undefined {
    if (node.kind !== "archived-root" || !node.children.length) {
      return undefined;
    }
    return node.children;
  }

  function handleExpandedChange(keys: string[]): void {
    expanded.value = keys.includes(ARCHIVED_ROOT_KEY);
  }

  function toggleArchivedExpanded(): void {
    expanded.value = !expanded.value;
  }

  function handleNodeToggle(node: ChannelTreeNode): void {
    if (node.kind === "archived-root") {
      toggleArchivedExpanded();
    }
  }

  function handleNodeKeyRight(node: ChannelTreeNode, event: KeyboardEvent): void {
    if (node.kind === "archived-root" && !expanded.value) {
      event.preventDefault();
      expanded.value = true;
    }
  }

  function selectTreeNode(
    node: ChannelTreeNode,
    event?: TreeItemSelectEvent<ChannelTreeNode>,
  ): void {
    if (isInlineRenamingNode(node)) {
      return;
    }
    if (node.kind === "archived-root") {
      if (event?.detail.originalEvent.type !== "click") {
        toggleArchivedExpanded();
      }
      return;
    }
    if (node.kind === "archived-load-more") {
      void loadMoreArchived();
      return;
    }
    if (node.kind === "default" || node.kind === "custom" || node.kind === "archived") {
      emit("select", node.channel.id);
    }
  }

  function channelNodeLabel(
    node: Extract<ChannelTreeNode, { kind: "default" | "custom" | "archived" }>,
  ): string {
    return node.kind === "default" ? t("channel.default") : node.channel.name;
  }

  function channelNodeIcon(
    node: Extract<ChannelTreeNode, { kind: "default" | "custom" | "archived" }>,
  ): AppIconName {
    if (props.directMode) {
      const runtime = directChatStore.getState(node.channel.id)?.runtime;
      return runtime ? runtimeIconName(runtime) : "chat";
    }
    if (node.kind === "default") {
      return "chat";
    }
    return channelIconName(node.channel);
  }

  function hasChannelMenu(
    node: Extract<ChannelTreeNode, { kind: "default" | "custom" | "archived" }>,
  ): boolean {
    if (node.kind === "archived") {
      return !node.channel.isDefault;
    }
    return true;
  }

  function archivedStatusText(status: ArchivedStatusKind): string {
    if (status === "loading") {
      return t("common.loading");
    }
    return t("channel.noArchived");
  }

  function treeItemAriaLabel(node: ChannelTreeNode): string {
    if (node.kind === "archived-root") {
      return t("channel.archived");
    }
    if (node.kind === "archived-status") {
      return archivedStatusText(node.status);
    }
    if (node.kind === "archived-load-more") {
      return node.loading ? t("common.loading") : t("channel.loadMoreArchived");
    }
    return t("channel.switch", { name: channelNodeLabel(node) });
  }

  function handleKeyboardMove(node: ChannelTreeNode, offset: number): void {
    if (
      props.disabled ||
      isInlineRenamingNode(node) ||
      node.kind !== "custom" ||
      channels.value.length < 2
    ) {
      return;
    }
    emit("move", node.channel.id, offset);
  }

  const inlineRenameDraft = ref("");
  const inlineRenameError = ref(false);
  const inlineRenameInputRef = ref<HTMLInputElement | null>(null);
  let inlineRenameSettled = false;

  function isInlineRenamingNode(node: ChannelTreeNode): boolean {
    return (
      node.kind === "custom" &&
      Boolean(props.inlineRenamingChannelId) &&
      node.channel.id === props.inlineRenamingChannelId
    );
  }

  function setInlineRenameInputRef(el: unknown): void {
    if (el && typeof el === "object" && "focus" in el) {
      inlineRenameInputRef.value = el as HTMLInputElement;
    } else {
      inlineRenameInputRef.value = null;
    }
  }

  function focusInlineRenameInput(): void {
    const input = inlineRenameInputRef.value;
    if (!input) {
      return;
    }
    input.scrollIntoView?.({ block: "nearest" });
    input.focus();
    input.select();
  }

  function submitInlineRename(channel: Channel, source: "enter" | "blur"): void {
    if (inlineRenameSettled || props.inlineRenameSaving) {
      return;
    }
    inlineRenameSettled = true;
    const trimmed = inlineRenameDraft.value.trim();
    if (!trimmed || trimmed === channel.name.trim()) {
      emit("cancelInlineRename", channel.id);
      return;
    }
    emit("commitInlineRename", { channel, name: trimmed, source });
  }

  function handleInlineRenameKeydown(event: KeyboardEvent, channel: Channel): void {
    if (event.isComposing || event.keyCode === 229) {
      return;
    }
    if (event.key === "Enter") {
      event.preventDefault();
      submitInlineRename(channel, "enter");
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      inlineRenameSettled = true;
      emit("cancelInlineRename", channel.id);
    }
  }

  function handleInlineRenameBlur(channel: Channel): void {
    submitInlineRename(channel, "blur");
  }

  const draggingKey = ref<string>();
  const openMenuKey = ref<string | null>(null);
  let skipMenuCloseAutoFocus = false;
  const dropTarget = ref<{ key: string; placement: ChannelDropPlacement }>();
  const draggingNode = computed(() =>
    draggingKey.value ? findChannelTreeNode(channelTree.value, draggingKey.value) : undefined,
  );

  function setRowMenuOpen(key: string, open: boolean): void {
    if (open) {
      skipMenuCloseAutoFocus = false;
      openMenuKey.value = key;
      return;
    }
    if (openMenuKey.value === key) {
      openMenuKey.value = null;
    }
  }

  function handleMenuCloseAutoFocus(event: Event): void {
    if (!skipMenuCloseAutoFocus) {
      return;
    }
    skipMenuCloseAutoFocus = false;
    event.preventDefault();
  }

  function handleViewDetails(channel: Channel): void {
    skipMenuCloseAutoFocus = true;
    emit("viewDetails", channel);
  }

  const mobileQuery =
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia("(max-width: 720px)")
      : undefined;
  const mobile = ref(mobileQuery?.matches ?? false);

  function syncViewport(): void {
    mobile.value = mobileQuery?.matches ?? false;
  }

  function canOpenChannelWorkspace(channel: Channel): boolean {
    return canOpenLocalChannelWorkspace({
      channel,
      roomId: effectiveRoomId.value,
      canOpenLocalDesktop: canOpenLocalDesktopWorkspace.value,
      mobile: mobile.value,
    });
  }

  function reportWorkspaceOpenFailure(result: DesktopWorkspaceOpenResult): void {
    if (result.status === "ok") {
      return;
    }
    if (result.status === "missing_path" || result.status === "not_found") {
      toasts.error({ key: "desktopShell.openPathMissing" });
      return;
    }
    if (result.status === "unsupported" && result.code === "terminal_unavailable") {
      toasts.error({ key: "desktopShell.openTerminalUnavailable" });
      return;
    }
    if (result.status === "unsupported" && result.code === "editor_unavailable") {
      toasts.error({ key: "externalEditor.unavailable" });
      return;
    }
    toasts.error({ key: "desktopShell.openFailed" });
  }

  async function openChannelWorkspace(
    channel: Channel,
    opener: (roomId: string, channelId?: string | null) => Promise<DesktopWorkspaceOpenResult>,
  ): Promise<void> {
    const roomId = channel.roomId || effectiveRoomId.value;
    if (!roomId) {
      return;
    }
    try {
      const result = await opener(roomId, channel.id);
      reportWorkspaceOpenFailure(result);
    } catch {
      toasts.error({ key: "desktopShell.openFailed" });
    }
  }

  function channelActionParams(node: ChannelActionNode) {
    return {
      node,
      activeChannelId: props.channelId,
      hasUnread: node.kind !== "archived" && hasActivity(node.channel),
      canOpenWorkspace: canOpenChannelWorkspace(node.channel),
      disabled: props.disabled,
    };
  }

  function channelMenuEntries(node: ChannelActionNode): ChannelMenuEntry[] {
    return buildChannelActions(channelActionParams(node));
  }

  function runChannelAction(actionKey: ChannelActionKey, channel: Channel): void {
    switch (actionKey) {
      case "viewDetails":
        handleViewDetails(channel);
        return;
      case "markRead":
        skipMenuCloseAutoFocus = true;
        activity.markChannelRead(channel.roomId, channel.id);
        return;
      case "edit":
        skipMenuCloseAutoFocus = true;
        emit("edit", channel);
        return;
      case "export":
        skipMenuCloseAutoFocus = true;
        emit("export", channel);
        return;
      case "openExplorer":
        skipMenuCloseAutoFocus = true;
        void openChannelWorkspace(channel, openWorkspaceInExplorer);
        return;
      case "openTerminal":
        skipMenuCloseAutoFocus = true;
        void openChannelWorkspace(channel, openWorkspaceInTerminal);
        return;
      case "openEditor":
        skipMenuCloseAutoFocus = true;
        void openChannelWorkspace(channel, (roomId, targetChannelId) =>
          openWorkspaceInEditor({ roomId, channelId: targetChannelId ?? null }),
        );
        return;
      case "archive":
        skipMenuCloseAutoFocus = true;
        emit("archive", channel);
        return;
      case "clear":
        skipMenuCloseAutoFocus = true;
        emit("clear", channel);
        return;
      case "unarchive":
        skipMenuCloseAutoFocus = true;
        emit("unarchive", channel);
        return;
      case "delete":
        skipMenuCloseAutoFocus = true;
        emit("delete", channel);
        return;
    }
  }

  function handleTreeItemContextMenu(event: MouseEvent, node: ChannelTreeNode): void {
    if (
      isInlineRenamingNode(node) ||
      !isChannelActionNode(node) ||
      (node.kind === "archived" && node.channel.isDefault)
    ) {
      return;
    }
    openContextMenuFromEvent(event, {
      ariaLabel: t("channel.manage", { name: channelNodeLabel(node) }),
      items: buildChannelContextMenuItems({
        ...channelActionParams(node),
        t,
        onAction: (key) => runChannelAction(key, node.channel),
      }),
    });
  }

  let stopContextMenuOpen: (() => void) | undefined;

  onMounted(() => {
    syncViewport();
    mobileQuery?.addEventListener?.("change", syncViewport);
    stopContextMenuOpen = onContextMenuOpen(() => {
      openMenuKey.value = null;
    });
  });

  onBeforeUnmount(() => {
    mobileQuery?.removeEventListener?.("change", syncViewport);
    stopContextMenuOpen?.();
    stopContextMenuOpen = undefined;
  });

  function isChannelTooltipDisabled(channel: Channel): boolean {
    return Boolean(draggingKey.value || openMenuKey.value || !channelDescriptionTooltip(channel));
  }

  watch(
    () => props.disabled,
    (isDisabled) => {
      if (isDisabled) {
        openMenuKey.value = null;
        clearDragState();
      }
    },
  );

  function clearDragState(): void {
    draggingKey.value = undefined;
    dropTarget.value = undefined;
  }

  watch(
    () =>
      props.inlineRenamingChannelId
        ? channels.value.find((channel) => channel.id === props.inlineRenamingChannelId)?.id
        : undefined,
    async (resolvedId) => {
      inlineRenameSettled = false;
      inlineRenameError.value = false;
      if (!resolvedId) {
        inlineRenameDraft.value = "";
        return;
      }
      const target = channels.value.find((channel) => channel.id === resolvedId);
      if (!target) {
        return;
      }
      openMenuKey.value = null;
      clearDragState();
      inlineRenameDraft.value = target.name;
      await nextTick();
      if (props.inlineRenamingChannelId === resolvedId) {
        focusInlineRenameInput();
      }
    },
    { immediate: true },
  );

  watch(
    () => [props.inlineRenameSaving, props.inlineRenamingChannelId] as const,
    async ([savingNow, currentId], [wasSaving, prevId]) => {
      if (wasSaving && !savingNow && currentId && currentId === prevId) {
        inlineRenameSettled = false;
        inlineRenameError.value = true;
        await nextTick();
        if (props.inlineRenamingChannelId === currentId && !props.inlineRenameSaving) {
          focusInlineRenameInput();
        }
      }
    },
  );

  function handleDragStart(event: DragEvent, node: ChannelTreeNode): void {
    if (
      props.disabled ||
      isInlineRenamingNode(node) ||
      !canDragChannelNode(node, channels.value.length)
    ) {
      event.preventDefault();
      return;
    }
    draggingKey.value = node.key;
    openMenuKey.value = null;
    dropTarget.value = undefined;
    if (event.dataTransfer) {
      event.dataTransfer.effectAllowed = "move";
      event.dataTransfer.setData("text/plain", node.key);
    }
  }

  function resolveDraggingNode(event: DragEvent): ChannelTreeNode | undefined {
    if (draggingNode.value) {
      return draggingNode.value;
    }
    const transferredKey = event.dataTransfer?.getData("text/plain");
    return transferredKey ? findChannelTreeNode(channelTree.value, transferredKey) : undefined;
  }

  function resolveDropPlacement(event: DragEvent): ChannelDropPlacement {
    const element = event.currentTarget as HTMLElement | null;
    if (!element) {
      return "after";
    }
    const rect = element.getBoundingClientRect();
    if (rect.height <= 0) {
      return "after";
    }
    return (event.clientY - rect.top) / rect.height < 0.5 ? "before" : "after";
  }

  function handleDragOver(event: DragEvent, targetNode: ChannelTreeNode): void {
    if (props.disabled) {
      return;
    }
    const sourceNode = resolveDraggingNode(event);
    const placement = resolveDropPlacement(event);
    if (!canDropChannelNode(channels.value, sourceNode, targetNode, placement)) {
      if (dropTarget.value?.key === targetNode.key) {
        dropTarget.value = undefined;
      }
      return;
    }
    event.preventDefault();
    if (event.dataTransfer) {
      event.dataTransfer.dropEffect = "move";
    }
    dropTarget.value = { key: targetNode.key, placement };
  }

  function handleDragLeave(event: DragEvent, targetNode: ChannelTreeNode): void {
    if (dropTarget.value?.key !== targetNode.key) {
      return;
    }
    const current = event.currentTarget as HTMLElement | null;
    const related = event.relatedTarget as Node | null;
    if (current && related && current.contains(related)) {
      return;
    }
    dropTarget.value = undefined;
  }

  function handleTreeDragLeave(event: DragEvent): void {
    const current = event.currentTarget as HTMLElement | null;
    const related = event.relatedTarget as Node | null;
    if (current && related && current.contains(related)) {
      return;
    }
    dropTarget.value = undefined;
  }

  function handleDrop(event: DragEvent, targetNode: ChannelTreeNode): void {
    const sourceNode = resolveDraggingNode(event);
    const placement =
      dropTarget.value?.key === targetNode.key
        ? dropTarget.value.placement
        : resolveDropPlacement(event);
    clearDragState();
    if (
      props.disabled ||
      !sourceNode ||
      sourceNode.kind !== "custom" ||
      targetNode.kind !== "custom" ||
      !canDropChannelNode(channels.value, sourceNode, targetNode, placement)
    ) {
      return;
    }
    event.preventDefault();
    const next = reorderCustomChannels(
      channels.value,
      sourceNode.channel.id,
      targetNode.channel.id,
      placement,
    );
    if (next) {
      channels.value = next;
    }
  }

  async function loadMoreArchived(): Promise<void> {
    const roomId = effectiveRoomId.value;
    if (!roomId || archivedLoadingMore.value || !hasMoreArchived.value) {
      return;
    }
    try {
      await channelsStore.loadMoreArchived(roomId);
    } catch (caught) {
      if (caught instanceof ApiClientError && caught.kind === "canceled") {
        return;
      }
      if (effectiveRoomId.value === roomId && expanded.value) {
        toasts.error(describeApiError(caught, "errors.channelLoad"));
      }
    }
  }

  watch(
    () => [expanded.value, effectiveRoomId.value] as const,
    async ([isExpanded, roomId]) => {
      if (!isExpanded || !roomId) {
        return;
      }
      try {
        await channelsStore.loadArchived(roomId);
      } catch (caught) {
        if (caught instanceof ApiClientError && caught.kind === "canceled") {
          return;
        }
        if (effectiveRoomId.value === roomId && expanded.value) {
          toasts.error(describeApiError(caught, "errors.channelLoad"));
          if (!displayedArchived.value.length) {
            expanded.value = false;
          }
        }
      }
    },
    { immediate: true },
  );

  watch(effectiveRoomId, () => {
    openMenuKey.value = null;
    expanded.value = Boolean(currentArchivedChannel.value);
  });

  watch(
    () => currentArchivedChannel.value?.id,
    (id) => {
      if (id) {
        expanded.value = true;
      }
    },
    { immediate: true },
  );

  const hasActivity = (channel: Channel) =>
    channel.id !== props.channelId && Boolean(activity.unread.get(channel.roomId)?.has(channel.id));

  const hasOtherUnreadInRoom = computed(() => {
    const roomId = effectiveRoomId.value;
    if (!roomId) {
      return false;
    }
    const unreadChannels = activity.unread.get(roomId);
    if (!unreadChannels || unreadChannels.size === 0) {
      return false;
    }
    if (!props.channelId) {
      return true;
    }
    for (const id of unreadChannels) {
      if (id !== props.channelId) {
        return true;
      }
    }
    return false;
  });

  function handleMarkRoomRead(): void {
    const roomId = effectiveRoomId.value;
    if (roomId) {
      activity.markRoomRead(roomId);
    }
  }

  const hasDraft = (node: Extract<ChannelTreeNode, { kind: "default" | "custom" | "archived" }>) =>
    node.kind !== "archived" &&
    node.channel.id !== props.channelId &&
    hasChannelDraft(node.channel.roomId, node.channel.id);
</script>

<style scoped>
  .sidebar-channel-list {
    --sidebar-tree-indent: 16px;
  }
  .channel-tree-item.is-channel-static {
    cursor: default;
  }
  .channel-tree-item.is-channel-static:hover,
  .channel-tree-item.is-channel-static:focus-within {
    background: transparent;
  }
  .channel-tree-row {
    position: relative;
  }
  .channel-tree-row.has-channel-menu {
    padding-right: 26px;
  }
  .channel-tree-row .channel-tree-identity {
    flex: 1 1 auto;
    min-height: 32px;
  }
  .channel-inline-rename-wrap {
    width: 100%;
  }
  .channel-inline-rename-input {
    flex: 1 1 auto;
    min-width: 0;
    width: 100%;
    height: 24px;
    padding: 0 6px;
    border: 1px solid hsl(var(--primary));
    border-radius: var(--radius-xs);
    background: hsl(var(--background));
    color: hsl(var(--foreground));
    font-family: inherit;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
    user-select: text;
    outline: none;
    box-shadow: 0 0 0 2px hsl(var(--primary) / 0.18);
  }
  .channel-inline-rename-input.is-invalid {
    border-color: hsl(var(--destructive));
    box-shadow: 0 0 0 2px hsl(var(--destructive) / 0.18);
  }
  .channel-inline-rename-input:disabled {
    opacity: 0.65;
  }
  .channel-draft-badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    color: hsl(var(--muted-foreground) / 0.72);
  }
  .channel-draft-badge :deep(svg) {
    width: 12px;
    height: 12px;
  }
  .channel-tree-tooltip-layer {
    position: relative;
    z-index: 60;
  }
  :global(.channel-tree-tooltip) {
    pointer-events: none;
    max-width: min(320px, calc(100vw - 24px));
    padding: 10px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-md);
    background: hsl(var(--popover));
    color: hsl(var(--popover-foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
    overflow-wrap: anywhere;
    box-shadow: var(--shadow-md);
  }
  :global(.channel-tree-tooltip-arrow) {
    fill: hsl(var(--popover));
  }
  .channel-archived-status-row {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .channel-archived-load-more-row {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 30px;
    color: hsl(var(--primary));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .channel-load-more-spinner {
    width: 13px;
    height: 13px;
  }
  .channel-menu-button {
    position: absolute;
    top: 50%;
    right: -4px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground) / 0.72);
    transform: translateY(-50%);
    transition:
      opacity 120ms ease,
      color 150ms;
  }
  .channel-menu-button :deep(svg) {
    width: 15px;
    height: 15px;
  }
  .channel-tree-item.is-active .channel-menu-button {
    color: hsl(var(--primary) / 0.72);
  }
  .channel-menu-button:is(:hover, :focus-visible, [data-state="open"]):not(:disabled) {
    background: transparent;
    color: hsl(var(--foreground));
  }
  .channel-tree-item.is-active
    .channel-menu-button:is(:hover, :focus-visible, [data-state="open"]):not(:disabled) {
    color: hsl(var(--primary));
  }
  .channel-menu-button:focus-visible {
    outline: 1px solid hsl(var(--muted-foreground) / 0.7);
    outline-offset: -2px;
  }
  .channel-menu-button:disabled {
    opacity: 0.4;
    cursor: default;
  }
  @media (hover: hover) and (pointer: fine) and (min-width: 721px) {
    .channel-tree-item:not(:hover, :focus-within) .channel-menu-button:not([data-state="open"]) {
      opacity: 0;
      pointer-events: none;
    }
  }
  @media (hover: none), (pointer: coarse), (max-width: 720px) {
    .channel-tree-row.has-channel-menu {
      padding-right: 34px;
    }
    .channel-inline-rename-input {
      height: 30px;
    }
    .channel-menu-button {
      width: 34px;
      height: 34px;
      color: hsl(var(--muted-foreground));
    }
  }
</style>
