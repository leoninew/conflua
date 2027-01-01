<template>
  <div
    v-if="mobile"
    class="assistant-drawer-backdrop"
    data-testid="assistant-drawer-backdrop"
    aria-hidden="true"
    @click="emit('close')"
  />
  <aside
    ref="drawerRef"
    class="global-assistant-drawer"
    :class="{ 'is-mobile': mobile }"
    data-testid="global-assistant-drawer"
    role="complementary"
    :aria-label="t('assistant.title')"
    tabindex="-1"
  >
    <header class="assistant-drawer-header">
      <div class="assistant-drawer-header-left">
        <DropdownMenuRoot v-if="directRoom && activeChannels.length > 0">
          <DropdownMenuTrigger as-child>
            <button
              type="button"
              class="assistant-channel-switcher"
              data-testid="assistant-channel-switcher"
              :aria-label="t('assistant.switchChat')"
              :title="currentChannelDisplayName"
            >
              <AppIcon name="chat" class="assistant-channel-switcher-icon" />
              <span class="assistant-channel-switcher-label">{{ currentChannelDisplayName }}</span>
              <AppIcon name="chevron-down" class="assistant-channel-switcher-chevron" />
            </button>
          </DropdownMenuTrigger>
          <DropdownMenuPortal>
            <DropdownMenuContent
              class="assistant-channel-menu"
              data-testid="assistant-channel-menu"
              align="start"
              :side-offset="6"
              :collision-padding="12"
            >
              <DropdownMenuItem
                v-for="channel in activeChannels"
                :key="channel.id"
                class="assistant-channel-menu-item"
                :class="{ 'is-selected': channel.id === activeChannelId }"
                :data-channel-id="channel.id"
                @select="selectChannel(channel.id)"
              >
                <span class="assistant-channel-menu-label">{{ formatChannelLabel(channel) }}</span>
                <AppIcon
                  v-if="channel.id === activeChannelId"
                  name="check"
                  class="assistant-channel-menu-check"
                />
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenuPortal>
        </DropdownMenuRoot>
        <span v-else class="assistant-drawer-title">{{ t("assistant.title") }}</span>

        <AppTooltip :text="t('assistant.newChat')">
          <button
            type="button"
            class="icon-button assistant-header-action"
            data-testid="assistant-new-chat-button"
            :aria-label="t('assistant.newChat')"
            :disabled="!directRoom || creatingChat || loading"
            @click="handleCreateChat"
          >
            <AppSpinner v-if="creatingChat" />
            <AppIcon v-else name="plus" />
          </button>
        </AppTooltip>
      </div>

      <div class="assistant-drawer-header-right">
        <AppTooltip :text="t('assistant.openFullscreen')">
          <button
            type="button"
            class="icon-button assistant-header-action"
            data-testid="assistant-fullscreen-button"
            :aria-label="t('assistant.openFullscreen')"
            :disabled="!activeChannelId"
            @click="handleOpenFullscreen"
          >
            <AppIcon name="maximize" />
          </button>
        </AppTooltip>
        <AppTooltip :text="t('assistant.close')">
          <button
            type="button"
            class="icon-button assistant-header-action"
            data-testid="assistant-close-button"
            :aria-label="t('assistant.close')"
            @click="emit('close')"
          >
            <AppIcon name="close" />
          </button>
        </AppTooltip>
      </div>
    </header>

    <div class="assistant-drawer-body">
      <div
        v-if="loading"
        class="assistant-drawer-status"
        data-testid="assistant-drawer-loading"
        role="status"
      >
        <AppSpinner />
        <span>{{ t("assistant.loading") }}</span>
      </div>

      <div
        v-else-if="loadError"
        class="assistant-drawer-status is-error"
        data-testid="assistant-drawer-error"
        role="alert"
      >
        <AppIcon name="alert-circle" class="assistant-drawer-error-icon" />
        <p class="assistant-drawer-error-text">{{ loadError }}</p>
        <AppButton type="button" variant="secondary" @click="ensureLoaded(true)">
          {{ t("common.retry") }}
        </AppButton>
      </div>

      <DirectChatStage
        v-else-if="directRoom && activeChannelId"
        :room-id="directRoom.id"
        :channel-id="activeChannelId"
        compact
        :context-ref="effectiveContextRef"
        @open-activity="handleOpenActivity"
        @navigate-settings="handleNavigateSettings"
        @messages-updated="handleMessagesUpdated"
      >
        <template v-if="rawContextRef" #before-composer>
          <div class="assistant-context-row">
            <div
              v-if="!contextDismissed"
              class="assistant-context-chip"
              data-testid="assistant-context-chip"
            >
              <AppIcon name="link" class="assistant-context-icon" />
              <span class="assistant-context-text">
                {{
                  t("assistant.contextChip", {
                    room: rawContextRef.roomName,
                    channel: contextChannelDisplayName,
                  })
                }}
              </span>
              <button
                type="button"
                class="assistant-context-dismiss"
                data-testid="assistant-context-dismiss"
                :aria-label="t('assistant.dismissContext')"
                :title="t('assistant.dismissContext')"
                @click="handleDismissContext"
              >
                <AppIcon name="close" />
              </button>
            </div>
            <button
              v-else
              type="button"
              class="assistant-context-restore"
              data-testid="assistant-context-restore"
              @click="assistantDrawerStore.restoreContextScope()"
            >
              <AppIcon name="link" class="assistant-context-icon" />
              <span>{{
                t("assistant.restoreContext", {
                  room: rawContextRef.roomName,
                  channel: contextChannelDisplayName,
                })
              }}</span>
            </button>
          </div>
        </template>
      </DirectChatStage>

      <div v-else class="assistant-drawer-status" role="status">
        <span>{{ t("assistant.unavailable") }}</span>
      </div>
    </div>
  </aside>
</template>

<script setup lang="ts">
  import {
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRoute, useRouter } from "vue-router";

  import AppButton from "@/components/AppButton.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import {
    assistantContextScopeKey,
    nextAssistantChatName,
    resolveAssistantContextRef,
  } from "@/domains/direct/assistantContextRef";
  import DirectChatStage from "@/domains/direct/DirectChatStage.vue";
  import { findLastConfirmedMessage } from "@/domains/room/optimisticMessage";
  import { isDirectRoom } from "@/domains/room/projectDisplay";
  import { describeApiError } from "@/services/api";
  import { issueChannelId, type Channel } from "@/services/channelApi";
  import { useRemoteContext } from "@/services/remoteContext";
  import { fetchRoomMetadata, type RoomMessage } from "@/services/roomApi";
  import { useAssistantDrawerStore } from "@/stores/assistantDrawer";
  import { useChannelsStore } from "@/stores/channels";
  import { useMemberActivityStore } from "@/stores/memberActivity";
  import { useNavigationActivity } from "@/stores/navigationActivity";
  import { useRoomsStore } from "@/stores/rooms";
  import { useToastsStore } from "@/stores/toasts";

  defineProps<{
    mobile?: boolean;
  }>();

  const emit = defineEmits<{
    close: [];
  }>();

  const { t } = useI18n();
  const route = useRoute();
  const router = useRouter();
  const remote = useRemoteContext();
  const roomsStore = useRoomsStore();
  const channelsStore = useChannelsStore();
  const assistantDrawerStore = useAssistantDrawerStore();
  const memberActivityStore = useMemberActivityStore();
  const activity = useNavigationActivity();
  const toasts = useToastsStore();

  const drawerRef = ref<HTMLElement>();
  const loading = ref(false);
  const loadError = ref("");
  const creatingChat = ref(false);

  const directRoom = computed(() => roomsStore.rooms.find((room) => isDirectRoom(room)));
  const activeChannels = computed(() =>
    directRoom.value ? channelsStore.activeChannels(directRoom.value.id) : [],
  );

  const activeChannelId = computed(() => {
    const room = directRoom.value;
    if (!room) {
      return undefined;
    }
    const stored = assistantDrawerStore.selectedChannelId;
    if (stored && activeChannels.value.some((channel) => channel.id === stored)) {
      return stored;
    }
    return channelsStore.entryChannelId(room.id) ?? activeChannels.value[0]?.id;
  });

  const currentChannel = computed(() =>
    activeChannels.value.find((channel) => channel.id === activeChannelId.value),
  );

  function formatChannelLabel(channel: Pick<Channel, "name" | "isDefault">): string {
    if (channel.isDefault && channel.name.trim().toLowerCase() === "default") {
      return t("assistant.defaultChatName");
    }
    return channel.name;
  }

  const currentChannelDisplayName = computed(() =>
    currentChannel.value ? formatChannelLabel(currentChannel.value) : t("assistant.title"),
  );

  const rawContextRef = computed(() =>
    resolveAssistantContextRef({
      routeName: route.name,
      roomIdParam: route.params.roomId,
      channelIdParam: route.params.channelId,
      rooms: roomsStore.rooms,
      findChannel: (roomId, channelId) => channelsStore.channel(roomId, channelId),
      resolveEntryChannelId: (roomId) => channelsStore.entryChannelId(roomId),
    }),
  );

  const contextScopeKey = computed(() => assistantContextScopeKey(rawContextRef.value));
  const contextDismissed = computed(() =>
    assistantDrawerStore.isContextDismissed(contextScopeKey.value),
  );
  const effectiveContextRef = computed(() =>
    rawContextRef.value && !contextDismissed.value ? rawContextRef.value : null,
  );
  const contextChannelDisplayName = computed(() => {
    const refValue = rawContextRef.value;
    if (!refValue) {
      return "";
    }
    const matched = channelsStore.channel(refValue.roomId, refValue.channelId);
    if (matched) {
      return formatChannelLabel(matched);
    }
    return refValue.channelName;
  });

  let loadToken = 0;

  async function ensureLoaded(force = false): Promise<void> {
    const token = ++loadToken;
    loadError.value = "";
    const needsRooms = force || !directRoom.value;
    const initialRoom = directRoom.value;
    const needsChannels = force || (initialRoom ? !channelsStore.isLoaded(initialRoom.id) : true);

    if (!needsRooms && !needsChannels) {
      if (
        activeChannelId.value &&
        assistantDrawerStore.selectedChannelId !== activeChannelId.value
      ) {
        assistantDrawerStore.setSelectedChannel(activeChannelId.value);
      }
      return;
    }

    loading.value = true;
    try {
      if (needsRooms) {
        await roomsStore.load();
      }
      if (token !== loadToken) {
        return;
      }
      const room = directRoom.value;
      if (!room) {
        return;
      }
      if (force || !channelsStore.isLoaded(room.id)) {
        await channelsStore.load(room.id, force);
      }
      if (token !== loadToken) {
        return;
      }
      const resolved =
        assistantDrawerStore.selectedChannelId &&
        channelsStore
          .activeChannels(room.id)
          .some((channel) => channel.id === assistantDrawerStore.selectedChannelId)
          ? assistantDrawerStore.selectedChannelId
          : channelsStore.entryChannelId(room.id);
      if (resolved) {
        assistantDrawerStore.setSelectedChannel(resolved);
      }
    } catch (caught) {
      if (token === loadToken) {
        const descriptor = describeApiError(caught, "errors.channelLoad");
        loadError.value = descriptor.params
          ? t(descriptor.key, descriptor.params)
          : t(descriptor.key);
      }
    } finally {
      if (token === loadToken) {
        loading.value = false;
      }
    }
  }

  function selectChannel(channelId: string): void {
    const room = directRoom.value;
    assistantDrawerStore.setSelectedChannel(channelId);
    if (room) {
      channelsStore.remember(room.id, channelId);
    }
  }

  async function handleCreateChat(): Promise<void> {
    const room = directRoom.value;
    if (!room || creatingChat.value) {
      return;
    }
    creatingChat.value = true;
    try {
      const channelId = await issueChannelId(room.id);
      const created = await channelsStore.create(room.id, {
        name: nextAssistantChatName(activeChannels.value, t("assistant.newChatName")),
        description: "",
        channelId,
        useWorktree: false,
      });
      assistantDrawerStore.setSelectedChannel(created.id);
    } catch (caught) {
      toasts.error(describeApiError(caught, "errors.save"));
    } finally {
      creatingChat.value = false;
    }
  }

  function handleOpenFullscreen(): void {
    const channelId = activeChannelId.value;
    if (!channelId) {
      return;
    }
    const query =
      remote.accessMode.value === "gate" && remote.serverDeviceId.value
        ? { device: remote.serverDeviceId.value }
        : undefined;
    assistantDrawerStore.close();
    void router.push({
      name: "channel",
      params: { channelId },
      ...(query ? { query } : {}),
    });
  }

  function handleDismissContext(): void {
    if (contextScopeKey.value) {
      assistantDrawerStore.dismissContextScope(contextScopeKey.value);
    }
  }

  function handleMessagesUpdated(messages: RoomMessage[]): void {
    const room = directRoom.value;
    const channelId = activeChannelId.value;
    if (!room || !channelId) {
      return;
    }
    const last = findLastConfirmedMessage(messages);
    if (last) {
      activity.presented(room.id, channelId, last.seq);
    }
  }

  async function handleOpenActivity(payload: {
    sessionId: string;
    memberId?: string | null;
  }): Promise<void> {
    const room = directRoom.value;
    const channelId = activeChannelId.value;
    if (!room || !channelId) {
      return;
    }
    try {
      const scope = roomsStore.snapshotKey(room.id, channelId);
      const cachedSnapshot = roomsStore.snapshots[scope];
      const metadata = cachedSnapshot ?? (await fetchRoomMetadata(room.id, undefined, channelId));
      const member =
        (payload.memberId
          ? metadata.members.find((item) => item.id === payload.memberId)
          : undefined) ?? metadata.members.find((item) => item.sessionId === payload.sessionId);
      if (!member) {
        return;
      }
      memberActivityStore.openCrossScope({
        roomId: room.id,
        roomName: room.name,
        channelId,
        channelName: currentChannel.value?.name ?? "",
        isDefaultChannel: Boolean(currentChannel.value?.isDefault),
        member,
      });
    } catch (caught) {
      toasts.error(describeApiError(caught, "errors.channelLoad"));
    }
  }

  function handleNavigateSettings(): void {
    assistantDrawerStore.close();
    void router.push({ name: "preferences", hash: "#settings-agents" });
  }

  watch(
    () => directRoom.value?.id,
    () => {
      void ensureLoaded(false);
    },
    { immediate: true },
  );

  defineExpose({
    drawerRef,
    activeChannelId,
    rawContextRef,
    effectiveContextRef,
    contextDismissed,
    ensureLoaded,
    selectChannel,
    handleCreateChat,
    handleOpenFullscreen,
    handleDismissContext,
  });
</script>

<style scoped>
  .assistant-drawer-backdrop {
    position: fixed;
    inset: 0;
    z-index: 19;
    background: hsl(var(--foreground) / 0.28);
  }
  .global-assistant-drawer {
    position: absolute;
    z-index: 20;
    inset: 0 0 0 auto;
    display: flex;
    flex-direction: column;
    width: 440px;
    max-width: 100%;
    height: 100%;
    min-width: 0;
    outline: none;
    border-left: 1px solid hsl(var(--border));
    background: hsl(var(--background));
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    box-shadow: var(--shadow-drawer-left);
  }
  .global-assistant-drawer.is-mobile {
    position: fixed;
    inset: var(--app-viewport-offset-top, 0px) 0 auto 0;
    width: 100%;
    height: var(--app-viewport-height, 100dvh);
    border-left: 0;
    box-shadow: none;
  }
  .assistant-drawer-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-shrink: 0;
    min-height: 52px;
    padding: 8px max(12px, env(safe-area-inset-right)) 8px max(12px, env(safe-area-inset-left));
    border-bottom: 1px solid hsl(var(--border));
    background: hsl(var(--card));
  }
  .global-assistant-drawer.is-mobile .assistant-drawer-header {
    padding-top: max(8px, env(safe-area-inset-top));
  }
  .assistant-drawer-header-left {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex: 1 1 auto;
  }
  .assistant-drawer-header-right {
    display: flex;
    align-items: center;
    gap: 2px;
    flex: none;
  }
  .assistant-drawer-title {
    font-weight: 600;
    color: hsl(var(--foreground));
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .assistant-channel-switcher {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    max-width: 240px;
    min-height: 32px;
    padding: 4px 8px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: transparent;
    color: hsl(var(--foreground));
    font-weight: 600;
    cursor: pointer;
    transition:
      background 120ms ease,
      border-color 120ms ease;
  }
  .assistant-channel-switcher:hover,
  .assistant-channel-switcher[data-state="open"] {
    border-color: hsl(var(--border));
    background: hsl(var(--muted) / 0.6);
  }
  .assistant-channel-switcher-icon,
  .assistant-channel-switcher-chevron {
    flex: none;
    width: 15px;
    height: 15px;
    color: hsl(var(--muted-foreground));
  }
  .assistant-channel-switcher-label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .assistant-header-action {
    flex: none;
  }
  .assistant-drawer-body {
    display: flex;
    flex-direction: column;
    flex: 1 1 0;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }
  .global-assistant-drawer.is-mobile .assistant-drawer-body {
    padding-bottom: env(safe-area-inset-bottom);
  }
  .assistant-drawer-status {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    flex: 1 1 0;
    padding: 32px 20px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    text-align: center;
  }
  .assistant-drawer-status.is-error {
    color: hsl(var(--foreground));
  }
  .assistant-drawer-error-icon {
    width: 24px;
    height: 24px;
    color: hsl(var(--destructive));
  }
  .assistant-drawer-error-text {
    margin: 0;
    color: hsl(var(--muted-foreground));
    max-width: 320px;
  }
  .assistant-context-row {
    display: flex;
    align-items: center;
    margin-bottom: 8px;
    min-width: 0;
  }
  .assistant-context-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    max-width: 100%;
    min-width: 0;
    padding: 2px 6px 2px 8px;
    border: 1px solid hsl(var(--border));
    border-radius: 999px;
    background: hsl(var(--muted) / 0.55);
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .assistant-context-icon {
    flex: none;
    width: 12px;
    height: 12px;
  }
  .assistant-context-text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .assistant-context-dismiss {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 18px;
    height: 18px;
    padding: 0;
    border: 0;
    border-radius: 999px;
    background: transparent;
    color: hsl(var(--muted-foreground));
    cursor: pointer;
  }
  .assistant-context-dismiss:hover {
    background: hsl(var(--foreground) / 0.08);
    color: hsl(var(--foreground));
  }
  .assistant-context-dismiss :deep(svg) {
    width: 12px;
    height: 12px;
  }
  .assistant-context-restore {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    max-width: 100%;
    padding: 2px 8px;
    border: 1px dashed hsl(var(--border));
    border-radius: 999px;
    background: transparent;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    cursor: pointer;
  }
  .assistant-context-restore:hover {
    border-color: hsl(var(--primary) / 0.45);
    color: hsl(var(--foreground));
  }
  @media (max-width: 720px) {
    .assistant-channel-switcher,
    .assistant-header-action {
      min-width: 44px;
      min-height: 44px;
    }
    .assistant-context-dismiss {
      width: 28px;
      height: 28px;
    }
  }
</style>

<style>
  .assistant-channel-menu {
    z-index: 50;
    min-width: 180px;
    max-width: min(320px, calc(100vw - 24px));
    max-height: 320px;
    overflow-y: auto;
    padding: 4px;
    border: 1px solid hsl(var(--border));
    border-radius: var(--radius-md);
    background: hsl(var(--popover));
    color: hsl(var(--popover-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    box-shadow: var(--shadow-md);
  }
  .assistant-channel-menu-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-height: 32px;
    padding: 5px 8px;
    border-radius: 4px;
    outline: none;
    cursor: pointer;
  }
  .assistant-channel-menu-item[data-highlighted] {
    background: hsl(var(--accent));
    color: hsl(var(--accent-foreground));
  }
  .assistant-channel-menu-item.is-selected {
    color: hsl(var(--primary));
    font-weight: 500;
  }
  .assistant-channel-menu-label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .assistant-channel-menu-check {
    flex: none;
    width: 14px;
    height: 14px;
  }
</style>
