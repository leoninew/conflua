<template>
  <RoomSidebarSection
    :title="t('channel.label')"
    :action-label="t('channel.create')"
    :busy="disabled"
    @create="$emit('create')"
  >
    <nav class="sidebar-list sidebar-channel-list" :aria-label="t('channel.navigation')">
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
            'is-channel-static':
              item.value.kind === 'archived-filter' || item.value.kind === 'archived-status',
            'is-dragging': item._id === draggingKey,
            'is-drop-before': dropTarget?.key === item._id && dropTarget.placement === 'before',
            'is-drop-after': dropTarget?.key === item._id && dropTarget.placement === 'after',
          }"
          :aria-label="treeItemAriaLabel(item.value)"
          :aria-expanded="item.value.kind === 'archived-root' ? expanded : undefined"
          @select.prevent="selectTreeNode(item.value)"
          @toggle.prevent="handleNodeToggle(item.value)"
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

          <div
            v-else-if="item.value.kind === 'archived-filter'"
            class="sidebar-tree-row channel-archived-filter-row"
            @click.stop
            @keydown.stop
          >
            <AppInput
              v-model="filter"
              type="search"
              maxlength="200"
              :clear-label="t('room.clearSearch')"
              :aria-label="t('channel.filterArchived')"
              :placeholder="t('channel.filterArchived')"
              autocomplete="off"
              @keydown.enter.prevent="runSearchNow"
              @clear="clearSearch"
            />
          </div>

          <span
            v-else-if="item.value.kind === 'archived-status'"
            class="sidebar-tree-row channel-archived-status-row"
            :role="item.value.status === 'loading' ? 'status' : undefined"
          >
            {{ archivedStatusText(item.value.status) }}
          </span>

          <span
            v-else
            class="sidebar-tree-row channel-tree-row"
            :class="{ 'has-channel-menu': hasChannelMenu(item.value) }"
          >
            <RouterLink
              v-slot="{ href }"
              :to="{ name: 'channel', params: { channelId: item.value.channel.id } }"
              custom
            >
              <AppTooltip
                v-if="item.value.kind === 'custom' && isWorktreeChannel(item.value.channel)"
                :text="channelWorktreeTooltip(item.value.channel)"
              >
                <a
                  :href="href"
                  class="channel-tree-link"
                  tabindex="-1"
                  :aria-current="item.value.channel.id === channelId ? 'page' : undefined"
                  :aria-description="
                    hasActivity(item.value.channel) ? t('navigation.newMessages') : undefined
                  "
                  @click.left.exact.prevent.stop="$emit('select', item.value.channel.id)"
                >
                  <AppIcon :name="channelNodeIcon(item.value)" class="member-marker" />
                  <span class="member-name">{{ channelNodeLabel(item.value) }}</span>
                  <span
                    v-if="hasActivity(item.value.channel)"
                    class="navigation-message-dot"
                    aria-hidden="true"
                  />
                </a>
              </AppTooltip>
              <a
                v-else
                :href="href"
                class="channel-tree-link"
                tabindex="-1"
                :aria-current="item.value.channel.id === channelId ? 'page' : undefined"
                :aria-description="
                  hasActivity(item.value.channel) ? t('navigation.newMessages') : undefined
                "
                :title="
                  item.value.kind === 'archived'
                    ? item.value.channel.name
                    : item.value.channel.description
                "
                @click.left.exact.prevent.stop="$emit('select', item.value.channel.id)"
              >
                <AppIcon :name="channelNodeIcon(item.value)" class="member-marker" />
                <span class="member-name">{{ channelNodeLabel(item.value) }}</span>
                <span
                  v-if="item.value.kind !== 'archived' && hasActivity(item.value.channel)"
                  class="navigation-message-dot"
                  aria-hidden="true"
                />
              </a>
            </RouterLink>

            <DropdownMenuRoot v-if="hasChannelMenu(item.value)" :modal="false">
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
    TreeItem,
    TreeRoot,
  } from "reka-ui";
  import { computed, onBeforeUnmount, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { RouterLink } from "vue-router";

  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import {
    channelIconName,
    channelWorktreeTooltip,
    isWorktreeChannel,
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
  import { ARCHIVED_CHANNEL_LIMIT, useChannelsStore } from "@/stores/channels";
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
  const filter = ref("");
  const searching = ref(false);
  const searchResults = ref<Channel[]>();
  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  let searchController: AbortController | undefined;

  const effectiveRoomId = computed(
    () => props.roomId ?? props.defaultChannel?.roomId ?? props.archivedChannels[0]?.roomId,
  );
  const archivedLoaded = computed(() =>
    effectiveRoomId.value ? channelsStore.archivedLoaded(effectiveRoomId.value) : false,
  );
  const archivedLoading = computed(() =>
    effectiveRoomId.value ? channelsStore.archivedLoading(effectiveRoomId.value) : false,
  );
  const archivedCount = computed(() =>
    Math.max(props.archivedTotal ?? 0, props.archivedChannels.length),
  );
  const isFiltering = computed(() => filter.value.trim().length > 0);
  const showArchivedFilter = computed(
    () =>
      (archivedLoaded.value && archivedCount.value > ARCHIVED_CHANNEL_LIMIT) || isFiltering.value,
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
    if (isFiltering.value) {
      return (searchResults.value ?? []).slice(0, ARCHIVED_CHANNEL_LIMIT);
    }
    const recent = props.archivedChannels.slice(0, ARCHIVED_CHANNEL_LIMIT);
    const current = currentArchivedChannel.value;
    if (current && !recent.some((item) => item.id === current.id)) {
      return [...recent, current];
    }
    return recent;
  });
  const archivedStatus = computed<ArchivedStatusKind | undefined>(() => {
    if ((archivedLoading.value || searching.value) && !displayedArchived.value.length) {
      return "loading";
    }
    if (isFiltering.value && !displayedArchived.value.length) {
      return "no-matches";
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
      showArchivedFilter: showArchivedFilter.value,
      archivedStatus: archivedStatus.value,
      archivedChannels: displayedArchived.value,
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

  function selectTreeNode(node: ChannelTreeNode): void {
    if (node.kind === "archived-root") {
      toggleArchivedExpanded();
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
  ): "chat" | "hash" | "git-branch" | "archive" {
    if (node.kind === "default") {
      return "chat";
    }
    if (node.kind === "archived") {
      return "archive";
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
    if (status === "no-matches") {
      return t("channel.noArchivedMatches");
    }
    return t("channel.noArchived");
  }

  function treeItemAriaLabel(node: ChannelTreeNode): string {
    if (node.kind === "archived-root") {
      return t("channel.archived");
    }
    if (node.kind === "archived-filter") {
      return t("channel.filterArchived");
    }
    if (node.kind === "archived-status") {
      return archivedStatusText(node.status);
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
  const dropTarget = ref<{ key: string; placement: ChannelDropPlacement }>();
  const draggingNode = computed(() =>
    draggingKey.value ? findChannelTreeNode(channelTree.value, draggingKey.value) : undefined,
  );

  watch(
    () => props.disabled,
    (isDisabled) => {
      if (isDisabled) {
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

  function cancelSearch(): void {
    if (searchTimer !== undefined) {
      clearTimeout(searchTimer);
      searchTimer = undefined;
    }
    searchController?.abort();
    searchController = undefined;
    searching.value = false;
  }

  async function executeSearch(keyword: string): Promise<void> {
    const roomId = effectiveRoomId.value;
    if (!roomId || !keyword) {
      searchResults.value = undefined;
      searching.value = false;
      return;
    }
    searchController?.abort();
    const controller = new AbortController();
    searchController = controller;
    searching.value = true;
    try {
      const results = await channelsStore.searchArchived(roomId, keyword, controller.signal);
      if (searchController === controller) {
        searchResults.value = results;
      }
    } catch (caught) {
      if (searchController === controller && !controller.signal.aborted) {
        searchResults.value = [];
        toasts.error(describeApiError(caught, "errors.channelLoad"));
      }
    } finally {
      if (searchController === controller) {
        searchController = undefined;
        searching.value = false;
      }
    }
  }

  function runSearchNow(): void {
    if (searchTimer !== undefined) {
      clearTimeout(searchTimer);
      searchTimer = undefined;
    }
    const trimmed = filter.value.trim();
    if (!trimmed) {
      clearSearch();
      return;
    }
    void executeSearch(trimmed);
  }

  function clearSearch(): void {
    cancelSearch();
    filter.value = "";
    searchResults.value = undefined;
  }

  watch(filter, (value) => {
    if (searchTimer !== undefined) {
      clearTimeout(searchTimer);
      searchTimer = undefined;
    }
    const trimmed = value.trim();
    if (!trimmed) {
      cancelSearch();
      searchResults.value = undefined;
      return;
    }
    searchTimer = setTimeout(() => {
      searchTimer = undefined;
      void executeSearch(trimmed);
    }, 200);
  });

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
    clearSearch();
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

  watch(
    () => [props.archivedTotal, props.archivedChannels.map((item) => item.id).join(",")],
    () => {
      const trimmed = filter.value.trim();
      if (expanded.value && trimmed) {
        void executeSearch(trimmed);
      }
    },
  );

  onBeforeUnmount(cancelSearch);

  const hasActivity = (channel: Channel) =>
    channel.id !== props.channelId && activity.unread.get(channel.roomId)?.has(channel.id);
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
  .channel-tree-link {
    display: flex;
    align-items: center;
    gap: 6px;
    flex: 1 1 auto;
    min-width: 0;
    min-height: 32px;
    color: inherit;
    text-decoration: none;
  }
  .channel-archived-filter-row {
    padding: 3px 0;
  }
  .channel-archived-filter-row :deep(.app-input) {
    width: 100%;
  }
  .channel-archived-filter-row :deep(.app-input-control) {
    min-height: 28px;
    padding: 3px 26px 3px 8px;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .channel-archived-filter-row :deep(.app-input > .app-clear-button) {
    top: 50%;
    right: 4px;
    transform: translateY(-50%);
  }
  .channel-archived-status-row {
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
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
    border-radius: 5px;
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
  @media (hover: hover) and (pointer: fine) {
    .channel-tree-item:not(:hover, :focus-within) .channel-menu-button:not([data-state="open"]) {
      opacity: 0;
      pointer-events: none;
    }
  }
  @media (hover: none), (pointer: coarse) {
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
