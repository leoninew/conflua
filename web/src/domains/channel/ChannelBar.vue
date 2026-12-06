<template>
  <RoomSidebarSection
    :title="t('channel.label')"
    :action-label="t('channel.create')"
    :busy="disabled"
    @create="$emit('create')"
  >
    <nav class="sidebar-list" :aria-label="t('channel.navigation')">
      <div v-if="defaultChannel" class="sidebar-node sidebar-node-fixed">
        <RouterLink
          v-slot="{ href }"
          :to="{ name: 'channel', params: { channelId: defaultChannel.id } }"
          custom
        >
          <a
            :href="href"
            class="sidebar-list-item channel-item"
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
                class="sidebar-list-item channel-item"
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
          <button
            v-if="canArchiveChannel(item, channelId)"
            type="button"
            class="channel-archive-button"
            :aria-label="t('channel.archiveNamed', { name: item.name })"
            :disabled="disabled"
            @click.stop="$emit('archive', item)"
          >
            {{ t("channel.archive") }}
          </button>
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
          <RouterLink
            v-for="item in displayedArchived"
            :key="item.id"
            v-slot="{ href }"
            :to="{ name: 'channel', params: { channelId: item.id } }"
            custom
          >
            <a
              :href="href"
              class="sidebar-list-item channel-item"
              :class="{ 'is-active': item.id === channelId }"
              :aria-current="item.id === channelId ? 'page' : undefined"
              :title="item.name"
              @click.left.exact.prevent="$emit('select', item.id)"
            >
              <AppIcon name="archive" class="sidebar-item-icon" />
              <span class="sidebar-node-name">{{ item.name }}</span>
            </a>
          </RouterLink>
        </template>
      </div>
    </nav>
  </RoomSidebarSection>
</template>

<script setup lang="ts">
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
    archive: [channel: Channel];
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
  .channel-node:hover > .channel-item:not(.is-active) {
    background: hsl(var(--foreground) / 0.04);
  }
  .channel-archive-button {
    position: absolute;
    top: 50%;
    right: 8px;
    height: 28px;
    padding: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    transform: translateY(-50%);
    opacity: 0;
    pointer-events: none;
  }
  .channel-node:hover > .channel-archive-button,
  .channel-node:has(> .channel-item:focus-visible) > .channel-archive-button,
  .channel-archive-button:focus-visible {
    opacity: 1;
    pointer-events: auto;
  }
  .channel-item.is-active ~ .channel-archive-button,
  .channel-archive-button:is(:hover, :focus-visible):not(:disabled) {
    color: hsl(var(--foreground));
  }
  .channel-archive-button:is(:hover, :focus-visible):not(:disabled) {
    text-decoration: underline;
  }
  .channel-node:has(> .channel-archive-button):hover > .channel-item,
  .channel-node:has(> .channel-archive-button) > .channel-item:focus-visible,
  .channel-node:has(> .channel-archive-button:focus-visible) > .channel-item {
    padding-right: 4rem;
  }
</style>
