<template>
  <RoomSidebarSection
    :title="t('channel.label')"
    :action-label="t('channel.create')"
    :busy="disabled"
    @create="$emit('create')"
  >
    <nav class="sidebar-list" :aria-label="t('channel.navigation')">
      <div v-if="defaultChannel" class="sidebar-node sidebar-node-fixed channel-node">
        <RouterLink
          v-slot="{ href }"
          :to="{ name: 'channel', params: { channelId: defaultChannel.id } }"
          custom
        >
          <a
            :href="href"
            class="sidebar-list-item channel-item has-channel-menu"
            :class="{ 'is-active': defaultChannel.id === channelId }"
            :aria-current="defaultChannel.id === channelId ? 'page' : undefined"
            :aria-label="t('channel.switch', { name: t('channel.default') })"
            :aria-description="
              hasActivity(defaultChannel) ? t('navigation.newMessages') : undefined
            "
            :title="defaultChannel.description"
            @click.left.exact.prevent="$emit('select', defaultChannel.id)"
          >
            <AppIcon name="chat" class="sidebar-item-icon" />
            <span class="sidebar-node-name">{{ t("channel.default") }}</span>
            <span
              v-if="hasActivity(defaultChannel)"
              class="navigation-message-dot"
              aria-hidden="true"
            />
          </a>
        </RouterLink>
        <DropdownMenuRoot :modal="false">
          <DropdownMenuTrigger as-child>
            <button
              type="button"
              class="channel-menu-button"
              :aria-label="t('channel.manage', { name: t('channel.default') })"
              :title="t('channel.manage', { name: t('channel.default') })"
              :disabled="disabled"
            >
              <AppIcon name="more" />
            </button>
          </DropdownMenuTrigger>
          <DropdownMenuPortal>
            <DropdownMenuContent
              class="room-switcher-menu"
              :aria-label="t('channel.manage', { name: t('channel.default') })"
              side="bottom"
              align="end"
              :side-offset="4"
              :collision-padding="12"
            >
              <DropdownMenuItem
                class="room-menu-action room-menu-danger"
                @select="$emit('clear', defaultChannel)"
              >
                <AppIcon name="eraser" />{{ t("channel.clear") }}
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenuPortal>
        </DropdownMenuRoot>
      </div>
      <VueDraggable
        v-model="channels"
        class="sidebar-sortable-list"
        draggable=".sidebar-node"
        handle=".sidebar-drag-handle"
        ghost-class="sidebar-drag-ghost"
        chosen-class="sidebar-drag-chosen"
        :animation="150"
        :disabled="disabled"
      >
        <div v-for="item in channels" :key="item.id" class="sidebar-node channel-node">
          <button
            type="button"
            class="sidebar-drag-handle"
            :aria-label="t('channel.reorder', { name: item.name })"
            :title="t('sidebar.reorder')"
            :disabled="disabled || channels.length < 2"
            @keydown.up.prevent="$emit('move', item.id, -1)"
            @keydown.down.prevent="$emit('move', item.id, 1)"
          >
            <AppIcon name="grip" />
          </button>
          <RouterLink
            v-slot="{ href }"
            :to="{ name: 'channel', params: { channelId: item.id } }"
            custom
          >
            <AppTooltip :text="channelWorktreeTooltip(item)">
              <a
                :href="href"
                class="sidebar-list-item channel-item has-channel-menu"
                :class="{ 'is-active': item.id === channelId }"
                :aria-current="item.id === channelId ? 'page' : undefined"
                :aria-label="t('channel.switch', { name: item.name })"
                :aria-description="hasActivity(item) ? t('navigation.newMessages') : undefined"
                :title="isWorktreeChannel(item) ? undefined : item.description"
                @click.left.exact.prevent="$emit('select', item.id)"
              >
                <AppIcon :name="channelIconName(item)" class="sidebar-item-icon" />
                <span class="sidebar-node-name">{{ item.name }}</span>
                <span v-if="hasActivity(item)" class="navigation-message-dot" aria-hidden="true" />
              </a>
            </AppTooltip>
          </RouterLink>
          <DropdownMenuRoot :modal="false">
            <DropdownMenuTrigger as-child>
              <button
                type="button"
                class="channel-menu-button"
                :aria-label="t('channel.manage', { name: item.name })"
                :title="t('channel.manage', { name: item.name })"
                :disabled="disabled"
              >
                <AppIcon name="more" />
              </button>
            </DropdownMenuTrigger>
            <DropdownMenuPortal>
              <DropdownMenuContent
                class="room-switcher-menu"
                :aria-label="t('channel.manage', { name: item.name })"
                side="bottom"
                align="end"
                :side-offset="4"
                :collision-padding="12"
              >
                <DropdownMenuItem class="room-menu-action" @select="$emit('edit', item)">
                  <AppIcon name="edit" />{{ t("common.edit") }}
                </DropdownMenuItem>
                <DropdownMenuItem
                  v-if="canArchiveChannel(item, channelId)"
                  class="room-menu-action"
                  @select="$emit('archive', item)"
                >
                  <AppIcon name="archive" />{{ t("channel.archive") }}
                </DropdownMenuItem>
                <DropdownMenuItem class="room-menu-action" @select="$emit('clear', item)">
                  <AppIcon name="eraser" />{{ t("channel.clear") }}
                </DropdownMenuItem>
                <DropdownMenuItem
                  class="room-menu-action room-menu-danger"
                  @select="$emit('delete', item)"
                >
                  <AppIcon name="trash" />{{ t("common.delete") }}
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenuPortal>
          </DropdownMenuRoot>
        </div>
      </VueDraggable>
      <div v-if="effectiveRoomId" class="archived-section">
        <button
          type="button"
          class="sidebar-list-item archived-toggle"
          :aria-expanded="expanded"
          @click="expanded = !expanded"
        >
          <AppIcon :name="expanded ? 'chevron-down' : 'chevron'" class="sidebar-item-icon" />
          <span>{{ t("channel.archived") }}</span>
        </button>
        <template v-if="expanded">
          <div v-if="showArchivedFilter" class="archived-filter">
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
          <p
            v-if="(archivedLoading || searching) && !displayedArchived.length"
            class="archived-empty"
            role="status"
          >
            {{ t("common.loading") }}
          </p>
          <div
            v-else-if="archivedError && !displayedArchived.length"
            class="archived-error"
            role="alert"
          >
            <span>{{ translateMessage(archivedError) }}</span>
            <button type="button" class="archived-retry" @click="retryArchived">
              {{ t("common.retry") }}
            </button>
          </div>
          <p v-else-if="isFiltering && !displayedArchived.length" class="archived-empty">
            {{ t("channel.noArchivedMatches") }}
          </p>
          <p v-else-if="archivedLoaded && !displayedArchived.length" class="archived-empty">
            {{ t("channel.noArchived") }}
          </p>
          <div v-for="item in displayedArchived" :key="item.id" class="sidebar-node channel-node">
            <RouterLink
              v-slot="{ href }"
              :to="{ name: 'channel', params: { channelId: item.id } }"
              custom
            >
              <a
                :href="href"
                class="sidebar-list-item channel-item"
                :class="{ 'is-active': item.id === channelId, 'has-channel-menu': !item.isDefault }"
                :aria-current="item.id === channelId ? 'page' : undefined"
                :title="item.name"
                @click.left.exact.prevent="$emit('select', item.id)"
              >
                <AppIcon name="archive" class="sidebar-item-icon" />
                <span class="sidebar-node-name">{{ item.name }}</span>
              </a>
            </RouterLink>
            <DropdownMenuRoot v-if="!item.isDefault" :modal="false">
              <DropdownMenuTrigger as-child>
                <button
                  type="button"
                  class="channel-menu-button"
                  :aria-label="t('channel.manage', { name: item.name })"
                  :title="t('channel.manage', { name: item.name })"
                  :disabled="disabled"
                >
                  <AppIcon name="more" />
                </button>
              </DropdownMenuTrigger>
              <DropdownMenuPortal>
                <DropdownMenuContent
                  class="room-switcher-menu"
                  :aria-label="t('channel.manage', { name: item.name })"
                  side="bottom"
                  align="end"
                  :side-offset="4"
                  :collision-padding="12"
                >
                  <DropdownMenuItem class="room-menu-action" @select="$emit('unarchive', item)">
                    <AppIcon name="refresh" />{{ t("channel.restoreAction") }}
                  </DropdownMenuItem>
                  <DropdownMenuItem
                    class="room-menu-action room-menu-danger"
                    @select="$emit('delete', item)"
                  >
                    <AppIcon name="trash" />{{ t("common.delete") }}
                  </DropdownMenuItem>
                </DropdownMenuContent>
              </DropdownMenuPortal>
            </DropdownMenuRoot>
          </div>
        </template>
      </div>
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
  } from "reka-ui";
  import { VueDraggable } from "vue-draggable-plus";
  import { computed, onBeforeUnmount, ref, watch } from "vue";
  import { RouterLink } from "vue-router";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import RoomSidebarSection from "@/domains/room/RoomSidebarSection.vue";
  import { translateMessage } from "@/i18n";
  import {
    channelIconName,
    channelWorktreeTooltip,
    isWorktreeChannel,
  } from "@/domains/channel/channelDisplay";
  import { canArchiveChannel } from "@/domains/channel/useChannelArchive";
  import type { Channel } from "@/services/channelApi";
  import { ARCHIVED_CHANNEL_LIMIT, useChannelsStore } from "@/stores/channels";
  import { useNavigationActivity } from "@/stores/navigationActivity";

  const { t } = useI18n();
  const props = defineProps<{
    roomId?: string;
    defaultChannel?: Channel;
    archivedChannels: Channel[];
    archivedTotal?: number;
    channelId?: string;
    disabled: boolean;
  }>();
  const channelsStore = useChannelsStore();
  const activity = useNavigationActivity();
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
  const archivedError = computed(() =>
    effectiveRoomId.value ? channelsStore.archivedError(effectiveRoomId.value) : null,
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
    } catch {
      if (searchController === controller && !controller.signal.aborted) {
        searchResults.value = [];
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

  function retryArchived(): void {
    const roomId = effectiveRoomId.value;
    if (roomId) {
      void channelsStore.loadArchived(roomId, true).catch(() => {});
    }
  }

  watch(
    () => [expanded.value, effectiveRoomId.value] as const,
    ([isExpanded, roomId]) => {
      if (isExpanded && roomId) {
        void channelsStore.loadArchived(roomId).catch(() => {});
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
  defineEmits<{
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
</script>

<style scoped>
  .archived-section {
    display: grid;
    gap: 2px;
    color: hsl(var(--muted-foreground));
  }
  .archived-filter {
    padding: 2px 8px 4px 28px;
  }
  .archived-filter :deep(.app-input-control) {
    min-height: 30px;
    padding: 4px 28px 4px 8px;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .archived-filter :deep(.app-input > .app-clear-button) {
    top: 50%;
    right: 4px;
    transform: translateY(-50%);
  }
  .archived-empty {
    margin: 0;
    padding: 4px 8px 4px 28px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .archived-error {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 4px 8px 4px 28px;
    color: hsl(var(--destructive));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .archived-retry {
    padding: 0;
    color: hsl(var(--primary));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
  }
  .channel-item {
    text-decoration: none;
  }
  .channel-item.has-channel-menu {
    padding-right: 34px;
  }
  .channel-node:hover > .channel-item:not(.is-active) {
    background: hsl(var(--foreground) / 0.04);
  }
  .channel-menu-button {
    position: absolute;
    top: 50%;
    right: 4px;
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
  .channel-menu-button svg {
    width: 15px;
    height: 15px;
  }
  .channel-item.is-active ~ .channel-menu-button {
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
    .channel-node:not(:hover, :focus-within) > .channel-menu-button:not([data-state="open"]) {
      opacity: 0;
      pointer-events: none;
    }
  }
  @media (hover: none), (pointer: coarse) {
    .channel-item.has-channel-menu {
      padding-right: 40px;
    }
    .channel-menu-button {
      width: 34px;
      height: 34px;
      color: hsl(var(--muted-foreground));
    }
  }
</style>
