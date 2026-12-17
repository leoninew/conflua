<template>
  <RoomSidebarSection
    :title="t('channel.label')"
    :action-label="t('channel.create')"
    :busy="disabled"
    @create="$emit('create')"
  >
    <nav class="sidebar-list sidebar-channel-list" :aria-label="t('channel.navigation')">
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
          :aria-label="t('channel.navigation')"
          @update:expanded="handleExpandedChange"
          @dragleave="handleTreeDragLeave"
        >
          <TreeItem
            v-for="item in flattenItems"
            :key="item._id"
            v-bind="item.bind"
            :draggable="!disabled && canDragChannelNode(item.value, channels.length)"
            class="sidebar-tree-item channel-tree-item"
            :class="{
              'is-active': item._id === selectedKey,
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
              :class="{ 'has-channel-menu': hasChannelMenu(item.value) }"
            >
              <TooltipRoot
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
                v-if="hasChannelMenu(item.value)"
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
                  >
                    <template v-if="item.value.kind === 'default'">
                      <DropdownMenuItem
                        class="room-menu-action"
                        @select="$emit('export', item.value.channel)"
                      >
                        <AppIcon name="download" />{{ t("channel.exportMarkdown") }}
                      </DropdownMenuItem>
                      <template v-if="canOpenChannelWorkspace(item.value.channel)">
                        <DropdownMenuItem
                          class="room-menu-action"
                          @select="handleOpenChannelExplorer(item.value.channel)"
                        >
                          <AppIcon name="folder-open" />{{ t("desktopShell.openInExplorer") }}
                        </DropdownMenuItem>
                        <DropdownMenuItem
                          class="room-menu-action"
                          @select="handleOpenChannelTerminal(item.value.channel)"
                        >
                          <AppIcon name="terminal" />{{ t("desktopShell.openInTerminal") }}
                        </DropdownMenuItem>
                      </template>
                      <DropdownMenuItem
                        class="room-menu-action room-menu-danger"
                        @select="$emit('clear', item.value.channel)"
                      >
                        <AppIcon name="eraser" />{{ t("channel.clear") }}
                      </DropdownMenuItem>
                    </template>
                    <template v-else-if="item.value.kind === 'custom'">
                      <DropdownMenuItem
                        class="room-menu-action"
                        @select="$emit('edit', item.value.channel)"
                      >
                        <AppIcon name="edit" />{{ t("common.edit") }}
                      </DropdownMenuItem>
                      <DropdownMenuItem
                        class="room-menu-action"
                        @select="$emit('export', item.value.channel)"
                      >
                        <AppIcon name="download" />{{ t("channel.exportMarkdown") }}
                      </DropdownMenuItem>
                      <template v-if="canOpenChannelWorkspace(item.value.channel)">
                        <DropdownMenuItem
                          class="room-menu-action"
                          @select="handleOpenChannelExplorer(item.value.channel)"
                        >
                          <AppIcon name="folder-open" />{{ t("desktopShell.openInExplorer") }}
                        </DropdownMenuItem>
                        <DropdownMenuItem
                          class="room-menu-action"
                          @select="handleOpenChannelTerminal(item.value.channel)"
                        >
                          <AppIcon name="terminal" />{{ t("desktopShell.openInTerminal") }}
                        </DropdownMenuItem>
                      </template>
                      <DropdownMenuItem
                        v-if="canArchiveChannel(item.value.channel, channelId)"
                        class="room-menu-action"
                        @select="$emit('archive', item.value.channel)"
                      >
                        <AppIcon name="archive" />{{ t("channel.archive") }}
                      </DropdownMenuItem>
                      <DropdownMenuItem
                        class="room-menu-action"
                        @select="$emit('clear', item.value.channel)"
                      >
                        <AppIcon name="eraser" />{{ t("channel.clear") }}
                      </DropdownMenuItem>
                      <DropdownMenuItem
                        class="room-menu-action room-menu-danger"
                        @select="$emit('delete', item.value.channel)"
                      >
                        <AppIcon name="trash" />{{ t("common.delete") }}
                      </DropdownMenuItem>
                    </template>
                    <template v-else-if="item.value.kind === 'archived'">
                      <DropdownMenuItem
                        class="room-menu-action"
                        @select="$emit('edit', item.value.channel)"
                      >
                        <AppIcon name="edit" />{{ t("common.edit") }}
                      </DropdownMenuItem>
                      <DropdownMenuItem
                        class="room-menu-action"
                        @select="$emit('export', item.value.channel)"
                      >
                        <AppIcon name="download" />{{ t("channel.exportMarkdown") }}
                      </DropdownMenuItem>
                      <template v-if="canOpenChannelWorkspace(item.value.channel)">
                        <DropdownMenuItem
                          class="room-menu-action"
                          @select="handleOpenChannelExplorer(item.value.channel)"
                        >
                          <AppIcon name="folder-open" />{{ t("desktopShell.openInExplorer") }}
                        </DropdownMenuItem>
                        <DropdownMenuItem
                          class="room-menu-action"
                          @select="handleOpenChannelTerminal(item.value.channel)"
                        >
                          <AppIcon name="terminal" />{{ t("desktopShell.openInTerminal") }}
                        </DropdownMenuItem>
                      </template>
                      <DropdownMenuItem
                        class="room-menu-action"
                        @select="$emit('unarchive', item.value.channel)"
                      >
                        <AppIcon name="refresh" />{{ t("channel.restoreAction") }}
                      </DropdownMenuItem>
                      <DropdownMenuItem
                        class="room-menu-action room-menu-danger"
                        @select="$emit('delete', item.value.channel)"
                      >
                        <AppIcon name="trash" />{{ t("common.delete") }}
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
  import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import {
    channelDescriptionTooltip,
    channelIconName,
    type ChannelIconName,
  } from "@/domains/channel/channelDisplay";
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
  import { canArchiveChannel } from "@/domains/channel/useChannelArchive";
  import RoomSidebarSection from "@/domains/room/RoomSidebarSection.vue";
  import { ApiClientError, describeApiError } from "@/services/api";
  import type { Channel } from "@/services/channelApi";
  import {
    canOpenLocalDesktopWorkspace,
    openWorkspaceInExplorer,
    openWorkspaceInTerminal,
    type DesktopWorkspaceOpenResult,
  } from "@/services/desktopShellUx";
  import { useChannelsStore } from "@/stores/channels";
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
    disabled: boolean;
  }>();
  const emit = defineEmits<{
    create: [];
    select: [channelId: string];
    move: [channelId: string, offset: number];
    edit: [channel: Channel];
    export: [channel: Channel];
    archive: [channel: Channel];
    clear: [channel: Channel];
    unarchive: [channel: Channel];
    delete: [channel: Channel];
  }>();
  const channels = defineModel<Channel[]>("channels", { required: true });

  const channelsStore = useChannelsStore();
  const activity = useNavigationActivity();
  const toasts = useToastsStore();
  const expanded = ref(false);

  const mobileQuery =
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia("(max-width: 720px)")
      : undefined;
  const mobile = ref(mobileQuery?.matches ?? false);

  function syncViewport(): void {
    mobile.value = mobileQuery?.matches ?? false;
  }

  onMounted(() => {
    syncViewport();
    mobileQuery?.addEventListener?.("change", syncViewport);
  });

  onBeforeUnmount(() => {
    mobileQuery?.removeEventListener?.("change", syncViewport);
  });

  const effectiveRoomId = computed(
    () => props.roomId ?? props.defaultChannel?.roomId ?? props.archivedChannels[0]?.roomId,
  );

  function canOpenChannelWorkspace(channel: Channel): boolean {
    return (
      canOpenLocalDesktopWorkspace.value &&
      !mobile.value &&
      Boolean(effectiveRoomId.value) &&
      Boolean(channel.workingPath?.trim())
    );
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
    toasts.error({ key: "desktopShell.openFailed" });
  }

  async function openChannelWorkspace(
    channel: Channel,
    opener: (roomId: string, channelId?: string | null) => Promise<DesktopWorkspaceOpenResult>,
  ): Promise<void> {
    const roomId = effectiveRoomId.value;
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

  function handleOpenChannelExplorer(channel: Channel): void {
    void openChannelWorkspace(channel, openWorkspaceInExplorer);
  }

  function handleOpenChannelTerminal(channel: Channel): void {
    void openChannelWorkspace(channel, openWorkspaceInTerminal);
  }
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
  ): ChannelIconName {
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
    if (props.disabled || node.kind !== "custom" || channels.value.length < 2) {
      return;
    }
    emit("move", node.channel.id, offset);
  }

  const draggingKey = ref<string>();
  const openMenuKey = ref<string | null>(null);
  const dropTarget = ref<{ key: string; placement: ChannelDropPlacement }>();
  const draggingNode = computed(() =>
    draggingKey.value ? findChannelTreeNode(channelTree.value, draggingKey.value) : undefined,
  );

  function setRowMenuOpen(key: string, open: boolean): void {
    if (open) {
      openMenuKey.value = key;
      return;
    }
    if (openMenuKey.value === key) {
      openMenuKey.value = null;
    }
  }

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

  function handleDragStart(event: DragEvent, node: ChannelTreeNode): void {
    if (props.disabled || !canDragChannelNode(node, channels.value.length)) {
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
    channel.id !== props.channelId && activity.unread.get(channel.roomId)?.has(channel.id);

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
      background 150ms,
      color 150ms;
  }
  .channel-menu-button :deep(svg) {
    width: 15px;
    height: 15px;
  }
  .channel-tree-item.is-active .channel-menu-button {
    color: hsl(var(--primary) / 0.85);
  }
  .channel-menu-button:is(:hover, :focus-visible, [data-state="open"]):not(:disabled) {
    background: hsl(var(--foreground) / 0.08);
    color: hsl(var(--foreground));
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
    .channel-menu-button {
      width: 34px;
      height: 34px;
      color: hsl(var(--muted-foreground));
    }
  }
</style>
