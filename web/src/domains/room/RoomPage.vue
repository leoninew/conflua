<template>
  <RoomLoadingSkeleton v-if="!snapshot && dataSync.loading.value" :visible="skeletonVisible" />
  <div v-else-if="!snapshot" class="room-initial-state">
    <template v-if="dataSync.loadError.value">
      <AppIcon name="chat" />
      <h1>{{ t("room.unavailable") }}</h1>
      <p role="alert">{{ translateMessage(dataSync.loadError.value) }}</p>
      <div class="room-initial-actions">
        <AppButton @click="dataSync.retry">{{ t("room.reload") }}</AppButton>
      </div>
    </template>
    <template v-else>
      <AppIcon name="chat" />
      <h1>{{ t("room.empty") }}</h1>
      <div class="room-initial-actions">
        <AppButton @click="roomsStore.createOpen = true">{{ t("room.create") }}</AppButton>
      </div>
    </template>
  </div>
  <RoomWorkbench
    v-else
    :details-open="drawerOpen"
    @collapse-details="drawerOpen = false"
    @details-visibility-change="detailsVisible = $event"
  >
    <template #sidebar="{ closeNavigation }">
      <aside class="room-sidebar" :aria-label="t('room.navigation')">
        <ChannelBar
          v-model:channels="sortableChannels"
          v-bind="channelBarProps"
          v-on="bindChannelBarEvents(closeNavigation)"
        />
        <MemberPanel
          :key="composerScope"
          v-bind="memberPanelProps"
          v-on="bindMemberPanelEvents(closeNavigation)"
        />
      </aside>
    </template>

    <section class="conversation-panel" :aria-label="t('room.title')">
      <TabsRoot v-model="activeMainTab" class="conversation-messages">
        <RoomConversationHeader
          ref="conversationHeader"
          v-model:search-text="search.searchText.value"
          :mobile="mobile"
          :active-main-tab="activeMainTab"
          :search-expanded="search.searchExpanded.value"
          :search-active="Boolean(search.keyword.value)"
          :search-results-open="search.resultsOpen.value"
          :search-loading="search.loading.value"
          :search-result-count="search.results.value.length"
          :search-has-more="search.hasMore.value"
          :search-active-index="search.activeResultIndex.value"
          :search-disabled="
            dataSync.loading.value ||
            dataSync.refreshingSessions.value ||
            sending ||
            mutations.clearing.value
          "
          :drawer-open="drawerOpen"
          :is-archived-channel="isArchivedChannel"
          :task-create-disabled="!taskChannelId || tasks.taskSaving.value"
          @open-search="search.openSearch"
          @close-search="search.closeSearch"
          @submit-search="search.submitSearch"
          @toggle-search-results="search.toggleResults"
          @step-search-result="search.stepResult"
          @search-focus-out-outside="search.handleSearchFocusOutOutside"
          @open-drawer="roomPanel.openDrawer"
          @create-task="tasks.openTaskDialog({ kind: 'create' })"
        />
        <TabsContent
          v-if="mobile"
          value="channels"
          class="conversation-tab-content mobile-tab-scroll"
        >
          <ChannelBar
            v-model:channels="sortableChannels"
            v-bind="channelBarProps"
            v-on="bindChannelBarEvents()"
          />
        </TabsContent>
        <TabsContent
          v-if="mobile"
          value="members"
          class="conversation-tab-content mobile-tab-scroll"
        >
          <MemberPanel
            :key="`mobile:${composerScope}`"
            v-bind="memberPanelProps"
            :tap-opens-menu="mobile"
            v-on="bindMemberPanelEvents()"
          />
        </TabsContent>
        <TabsContent value="chat" class="conversation-tab-content">
          <RoomSearchPanel
            :open="search.resultsOpen.value"
            :keyword="search.keyword.value"
            :results="search.results.value"
            :members="orderedMembers"
            :loading="search.loading.value"
            :loading-more="search.loadingMore.value"
            :error="search.error.value"
            :has-more="search.hasMore.value"
            :active-result-id="search.activeResultId.value"
            @close="search.closeResults"
            @retry="search.submitSearch"
            @load-more="search.loadMoreResults"
            @view-context="search.viewContext"
          />
          <div v-if="dataSync.loadError.value" class="room-alert" role="alert">
            <span>{{ translateMessage(dataSync.loadError.value) }}</span>
            <button type="button" @click="dataSync.loadRoom()">{{ t("common.retry") }}</button>
          </div>
          <MessageTimeline
            ref="timeline"
            :readonly="isArchivedChannel"
            :messages="dataSync.messagesCurrent.value ? visibleMessages : []"
            :has-more="snapshot.hasMore"
            :has-newer="snapshot.hasNewer"
            :loading-older="dataSync.loadingOlder.value"
            :loading-newer="dataSync.loadingNewer.value"
            :unavailable="dataSync.loadError.value !== null && !dataSync.messagesCurrent.value"
            :members="orderedMembers"
            :sessions="snapshot.sessions"
            :skill-descriptions="skillDescriptions"
            :selected-message-id="detailMessage?.id"
            :highlight-keyword="search.keyword.value"
            :loading="dataSync.loading.value && !dataSync.messagesCurrent.value"
            :skeleton-visible="skeletonVisible"
            :refreshing="dataSync.loading.value && dataSync.messagesCurrent.value"
            :searching="false"
            @load-older="dataSync.loadOlder"
            @load-newer="dataSync.loadNewer"
            @latest="dataSync.loadLatest"
            @reply="quoteMessage"
            @reference="dataSync.showReference"
            @select="selectMessage"
            @select-member="selectChatMember($event, true)"
          />
          <footer v-if="isArchivedChannel" class="archived-banner">
            <AppIcon name="archive" class="archived-banner-icon" />
            <span class="archived-banner-text">
              <template v-if="archivedAt">{{
                t("channel.archivedAtNotice", { time: formatDateTime(archivedAt) })
              }}</template>
              <template v-else>{{ t("channel.archived") }}</template>
              <template v-if="currentChannel && !currentChannel.isDefault"
                >{{ t("channel.archivedRestoreSeparator")
                }}<button
                  type="button"
                  class="archived-restore-link"
                  @click="mutations.openRestore(currentChannel)"
                >
                  {{ t("channel.restoreAction") }}
                </button></template
              >
            </span>
          </footer>
          <RoomComposer
            v-else
            :key="`${snapshot.room.id}:${currentChannelId}`"
            ref="composer"
            v-model:draft="drafts[composerScope]"
            :channel-id="currentChannelId!"
            :room-id="snapshot.room.id"
            :members="orderedMembers"
            :groups="orderedGroups"
            :messages="dataSync.messagesCurrent.value ? visibleMessages : []"
            :sessions="snapshot.sessions"
            :reply-to="replyTo"
            :sending="sending || mutations.clearing.value"
            :ready="true"
            :collapsible="mobile"
            :catalog="capabilities.catalog.value"
            :skill-descriptions="skillDescriptions"
            @ensure-capabilities="capabilities.ensureLoaded"
            @refresh-capabilities="capabilities.refresh"
            @send="sendMessage"
            @cancel-reply="cancelReply"
          />
        </TabsContent>
        <TabsContent value="tasks" class="conversation-tab-content">
          <TaskPanel
            v-if="taskChannelId"
            :key="taskChannelId"
            :readonly="isArchivedChannel"
            :tasks="tasks.tasks.value"
            :selected-task-id="tasks.selectedTask.value?.id"
            :members="orderedMembers"
            :loading="tasks.taskLoading.value"
            :saving="tasks.taskSaving.value"
            :load-error="tasks.taskLoadError.value"
            :write-error="tasks.taskDialog.value ? undefined : tasks.taskWriteError.value"
            @select="tasks.selectTask"
            @refresh="tasks.refreshTasks"
            @add-subtask="tasks.addSubtask"
            @edit="tasks.editTask"
            @delete="tasks.confirmTaskDelete"
            @update-status="tasks.changeTaskStatus"
          />
        </TabsContent>
      </TabsRoot>
    </section>

    <template #details="{ collapse }">
      <TaskDetails
        v-if="showingTaskDetails"
        :readonly="isArchivedChannel"
        :task="tasks.selectedTask.value"
        :tasks="tasks.tasks.value"
        :members="orderedMembers"
        :saving="tasks.taskSaving.value || !taskChannelId"
        :write-error="tasks.taskDialog.value ? undefined : tasks.taskWriteError.value"
        :name-max-length="sessionNameMaxLength"
        @collapse="collapse"
        @open-source-message="openSourceMessage"
        @edit="tasks.editTask"
        @delete="tasks.confirmTaskDelete"
        @create="tasks.openTaskDialog({ kind: 'create' })"
      />
      <MessageDetails
        v-else
        :readonly="isArchivedChannel"
        :details-tab="detailsTab"
        :room-id="snapshot.room.id"
        :channel-id="currentChannelId!"
        :message="detailMessage"
        :channel="detailChannel"
        :member="detailMember"
        :group="detailGroup"
        :root-group="selectedGroupId === null"
        :members="orderedMembers"
        :sessions="snapshot.sessions"
        :busy="sending || mutations.saving.value || mutations.clearing.value"
        @select-details-tab="roomPanel.selectDetailsTab"
        @close="roomPanel.closeDetails"
        @collapse="collapse"
        @edit-channel="mutations.editChannel"
        @archive-channel="mutations.openArchive"
        @unarchive-channel="mutations.openRestore"
        @delete-channel="mutations.openDelete({ kind: 'channel', node: $event })"
        @edit-member="mutations.editMember"
        @open-terminal="openMemberTerminal"
        @edit-group="mutations.openMemberGroup($event)"
        @delete-group="mutations.openDelete({ kind: 'group', node: $event })"
        @select-member="selectChatMember($event)"
        @delete-member="mutations.openDelete({ kind: 'member', node: $event })"
      >
        <template #queue>
          <MessageQueue
            :messages="queueMessages"
            :has-more="queueHasMore"
            :loading="queueLoading"
            :loading-more="queueLoadingMore"
            :removing-id="queueRemovingId"
            :error="queueError"
            :remove-error="queueRemoveError"
            @select="selectQueueMessage"
            @refresh="messageQueue.refresh"
            @remove="messageQueue.remove"
            @load-more="messageQueue.loadMore"
          />
        </template>
      </MessageDetails>
    </template>
  </RoomWorkbench>
  <RoomDialogsHost
    ref="dialogsHost"
    :active="active"
    :current-room-id="currentRoomId"
    :current-channel-id="currentChannelId"
    :request-scope="requestScope"
    :is-archived-channel="isArchivedChannel"
    :snapshot="snapshot"
    :workspace-path="workspacePath"
    :working-path="currentChannel?.workingPath ?? snapshot?.workingPath"
    :ordered-members="orderedMembers"
    :ordered-groups="orderedGroups"
    :ordered-active-channels="orderedActiveChannels"
    :session-name-max-length="sessionNameMaxLength"
    :interrupting-member-ids="interruptingMemberIds"
    :tasks="tasks"
    :mutations="mutations"
    @interrupt-member="interruptMember"
    @message-terminal-member="messageTerminalMember"
  />
</template>

<script setup lang="ts">
  import { TabsContent, TabsRoot } from "reka-ui";
  import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch, watchPostEffect } from "vue";
  import { useI18n } from "vue-i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import ChannelBar from "@/domains/channel/ChannelBar.vue";
  import { draftScope } from "@/domains/channel/channelRoutes";
  import { useChannelOrder } from "@/domains/channel/useChannelOrder";
  import MemberPanel from "@/domains/room/MemberPanel.vue";
  import MessageDetails from "@/domains/room/MessageDetails.vue";
  import MessageQueue from "@/domains/room/MessageQueue.vue";
  import MessageTimeline from "@/domains/room/MessageTimeline.vue";
  import { createMessagePublication } from "@/domains/room/messagePublication";
  import RoomComposer from "@/domains/room/RoomComposer.vue";
  import RoomConversationHeader from "@/domains/room/RoomConversationHeader.vue";
  import RoomDialogsHost from "@/domains/room/RoomDialogsHost.vue";
  import RoomLoadingSkeleton from "@/domains/room/RoomLoadingSkeleton.vue";
  import RoomSearchPanel from "@/domains/room/RoomSearchPanel.vue";
  import RoomWorkbench from "@/domains/room/RoomWorkbench.vue";
  import TaskDetails from "@/domains/room/TaskDetails.vue";
  import TaskPanel from "@/domains/room/TaskPanel.vue";
  import { useComposerFocus } from "@/domains/room/useComposerFocus";
  import { useDelayedSkeleton } from "@/domains/room/useDelayedSkeleton";
  import { useMemberInterrupt } from "@/domains/room/useMemberInterrupt";
  import { useMemberResume } from "@/domains/room/useMemberResume";
  import { useMessageQueue } from "@/domains/room/useMessageQueue";
  import { useRoomCapabilities } from "@/domains/room/useRoomCapabilities";
  import { useRoomDataSync } from "@/domains/room/useRoomDataSync";
  import { draftSnapshot, useRoomDraft } from "@/domains/room/useRoomDraft";
  import {
    createRoomMainTabStorage,
    defaultMainTabForViewport,
    normalizeMainTabForViewport,
    useRoomPanel,
  } from "@/domains/room/useRoomPanel";
  import { useRoomResourceMutations } from "@/domains/room/useRoomResourceMutations";
  import { useRoomResourceOrder } from "@/domains/room/useRoomResourceOrder";
  import { useRoomSearch } from "@/domains/room/useRoomSearch";
  import { useRoomTasks } from "@/domains/room/useRoomTasks";
  import { translateMessage } from "@/i18n";
  import {
    DEFAULT_SESSION_NAME_MAX_LENGTH,
    fetchAppInfo,
    normalizeSessionNameMaxLength,
  } from "@/services/appInfoApi";
  import type { Channel } from "@/services/channelApi";
  import {
    fetchRoomSessions,
    type Member,
    type MemberGroup,
    type MessageDraft,
    type RoomMessage,
  } from "@/services/roomApi";
  import { useSpeechPlayback } from "@/services/speechPlayback";
  import { useChannelsStore } from "@/stores/channels";
  import { useNavigationActivity } from "@/stores/navigationActivity";
  import { useRoomsStore } from "@/stores/rooms";
  import { useToastsStore } from "@/stores/toasts";
  import { formatDateTime } from "@/utils/time";

  import "./room.css";

  const props = defineProps<{ roomId?: string; channelId?: string }>();
  const { t } = useI18n();
  const speech = useSpeechPlayback();
  const roomsStore = useRoomsStore();
  const channelsStore = useChannelsStore();
  const activity = useNavigationActivity();
  const toasts = useToastsStore();

  const active = ref(true);
  const currentRoomId = ref<string>();
  const currentChannelId = ref<string>();
  const snapshot = computed(() =>
    currentRoomId.value && currentChannelId.value
      ? roomsStore.snapshots[roomsStore.snapshotKey(currentRoomId.value, currentChannelId.value)]
      : undefined,
  );
  const { defaultChannel, sortableChannels, moveChannel } = useChannelOrder(
    () => currentRoomId.value,
    () => (currentRoomId.value ? channelsStore.activeChannels(currentRoomId.value) : []),
  );
  const orderedActiveChannels = computed(() => [
    ...(defaultChannel.value ? [defaultChannel.value] : []),
    ...sortableChannels.value,
  ]);
  const currentChannel = computed(() =>
    currentRoomId.value && currentChannelId.value
      ? channelsStore.channel(currentRoomId.value, currentChannelId.value)
      : undefined,
  );
  const workspacePath = computed(
    () =>
      snapshot.value?.room.workspacePath ??
      roomsStore.rooms.find((room) => room.id === currentRoomId.value)?.workspacePath,
  );

  const mobileQuery = window.matchMedia("(max-width: 720px)");
  const mobile = ref(mobileQuery.matches);
  function syncMobileViewport(): void {
    mobile.value = mobileQuery.matches;
  }

  const archivedChannels = computed(() =>
    currentRoomId.value ? channelsStore.archivedChannels(currentRoomId.value) : [],
  );
  const archivedTotal = computed(() =>
    currentRoomId.value ? channelsStore.archivedTotal(currentRoomId.value) : 0,
  );
  const isArchivedChannel = computed(
    () => currentChannel.value?.status === "archived" || snapshot.value?.status === "archived",
  );
  const archivedAt = computed(() => currentChannel.value?.archivedAt ?? snapshot.value?.archivedAt);
  const liveChannelId = computed(() =>
    isArchivedChannel.value ? undefined : currentChannelId.value,
  );
  const composerScope = computed(() =>
    currentRoomId.value && currentChannelId.value
      ? draftScope(currentRoomId.value, currentChannelId.value)
      : "",
  );
  const requestScope = computed(() =>
    active.value && currentRoomId.value && currentChannelId.value
      ? draftScope(currentRoomId.value, currentChannelId.value)
      : undefined,
  );
  const {
    members: orderedMembers,
    activeAgents,
    groups: orderedGroups,
    treeOrder,
  } = useRoomResourceOrder(
    () => snapshot.value,
    () => currentChannelId.value,
  );
  const activeMembers = computed(
    () => snapshot.value?.members.filter((member) => !member.deletedAt) ?? [],
  );
  const visibleMessages = computed(() => snapshot.value?.messages ?? []);
  const taskChannelId = computed(() => {
    const id = currentChannelId.value;
    return active.value && (!props.channelId || props.channelId === id) ? id : undefined;
  });

  const mainTabStorage = createRoomMainTabStorage();
  let suspendMainTabPersist = false;
  function withoutMainTabPersist(fn: () => void): void {
    const previous = suspendMainTabPersist;
    suspendMainTabPersist = true;
    try {
      fn();
    } finally {
      suspendMainTabPersist = previous;
    }
  }

  const roomPanel = useRoomPanel(
    () => visibleMessages.value,
    () => taskChannelId.value,
    defaultMainTabForViewport(mobile.value),
  );
  const {
    selectedMemberId,
    selectedGroupId,
    target: detailTarget,
    message: detailMessage,
    drawerOpen,
    mainTab: activeMainTab,
    detailsTab,
    queueScope,
  } = roomPanel;

  const selectedDirectoryId = computed(() =>
    typeof selectedGroupId.value === "string" ? selectedGroupId.value : undefined,
  );
  const detailMember = computed(() => {
    const target = detailTarget.value;
    return target?.kind === "member"
      ? activeMembers.value.find((member) => member.id === target.id)
      : undefined;
  });
  const detailChannel = computed(() => {
    const target = detailTarget.value;
    return target?.kind === "channel" && currentRoomId.value
      ? channelsStore.channel(currentRoomId.value, target.id)
      : undefined;
  });
  const detailGroup = computed(() => {
    const target = detailTarget.value;
    return target?.kind === "group"
      ? (snapshot.value?.groups ?? []).find((group) => group.id === target.id)
      : undefined;
  });
  const detailsVisible = ref(false);
  const showingTaskDetails = computed(
    () =>
      activeMainTab.value === "tasks" &&
      (!detailTarget.value || detailTarget.value.kind === "task"),
  );
  const queueEnabled = computed(
    () =>
      active.value &&
      detailsVisible.value &&
      detailsTab.value === "queue" &&
      !showingTaskDetails.value &&
      !isArchivedChannel.value,
  );

  const messageQueue = useMessageQueue(
    () => (active.value ? currentRoomId.value : undefined),
    () => queueScope.value,
    () => liveChannelId.value,
    () => queueEnabled.value,
  );
  const queueCursor = messageQueue.followEvents();
  const {
    messages: queueMessages,
    hasMore: queueHasMore,
    loading: queueLoading,
    loadingMore: queueLoadingMore,
    removingId: queueRemovingId,
    error: queueError,
    removeError: queueRemoveError,
  } = messageQueue;
  watch([queueError, queueRemoveError], ([error, removeError], [prevError, prevRemoveError]) => {
    if (!active.value) {
      return;
    }
    if (error && error !== prevError) {
      toasts.error(error);
    }
    if (removeError && removeError !== prevRemoveError) {
      toasts.error(removeError);
    }
  });

  const tasks = useRoomTasks({
    taskChannelId,
    active,
    isArchivedChannel,
    activeMainTab,
    roomPanel,
    toasts,
  });

  const sending = ref(false);
  const replyTo = ref<RoomMessage>();
  const sessionNameMaxLength = ref(DEFAULT_SESSION_NAME_MAX_LENGTH);
  const conversationHeader = ref<InstanceType<typeof RoomConversationHeader>>();
  const dialogsHost = ref<InstanceType<typeof RoomDialogsHost>>();
  const composer = ref<InstanceType<typeof RoomComposer>>();
  const composerFocus = useComposerFocus({ activeMainTab, composer });
  const timeline = ref<InstanceType<typeof MessageTimeline>>();
  let pendingScrollMessageId: string | undefined;
  let savedChatPosition: ReturnType<InstanceType<typeof MessageTimeline>["capturePosition"]>;
  let savedChatQuery: string | undefined;

  const { drafts, open: openDraft, finish: finishDraft } = useRoomDraft();
  const publication = createMessagePublication(sessionStorage, toasts, (scope, sent, draftCopy) => {
    if (finishDraft(scope, sent, draftCopy) && scope === requestScope.value) {
      composer.value?.reset();
      replyTo.value = undefined;
    }
  });
  const capabilities = useRoomCapabilities(
    () => roomsStore.rooms.find((room) => room.id === currentRoomId.value),
    () => liveChannelId.value,
  );
  watch(
    () =>
      liveChannelId.value &&
      (visibleMessages.value.some((message) => (message.capabilities?.length ?? 0) > 0) ||
        (drafts.value[composerScope.value]?.capabilities?.length ?? 0) > 0)
        ? liveChannelId.value
        : undefined,
    (channelId) => {
      if (channelId) {
        capabilities.ensureLoaded();
      }
    },
    { immediate: true },
  );
  const skillDescriptions = computed(
    () => new Map(capabilities.catalog.value.skills.map((skill) => [skill.id, skill.description])),
  );

  const search = useRoomSearch({
    active,
    activeMainTab,
    isArchivedChannel,
    roomId: () => currentRoomId.value,
    channelId: () => currentChannelId.value,
    isBusy: () =>
      dataSync.loading.value ||
      dataSync.refreshingSessions.value ||
      sending.value ||
      mutations.clearing.value,
    focusInput: () => conversationHeader.value?.focusSearchInput(),
    onRefreshRoom: () => dataSync.refreshRoom(),
    onJumpToMessage: (message) => dataSync.jumpToMessageContext(message),
  });

  const dataSync = useRoomDataSync({
    getProps: () => props,
    active,
    mobile,
    currentRoomId,
    currentChannelId,
    snapshot,
    isArchivedChannel,
    activeMembers,
    visibleMessages,
    requestScope,
    drafts,
    replyTo,
    sending,
    isClearing: () => mutations.clearing.value,
    filters: search.filters,
    resetSearch: search.resetSearch,
    cancelReply,
    openDraft,
    withoutMainTabPersist,
    loadMainTab: (roomId) => mainTabStorage.load(roomId),
    roomPanel,
    messageQueue,
    queueCursor,
    timeline,
    markTasksStale: tasks.markTasksStale,
    selectMessage,
    onBeforeOpenRoom: () => {
      mutations.closeChannelCreate();
    },
    onBeforeOpenChannel: () => {
      mutations.resetChannelScopedState();
    },
    onPauseReads: () => {
      mutations.abortSessionReads();
      capabilities.pause();
    },
    onActivatedResume: () => {
      capabilities.resume();
      if (currentRoomId.value && currentChannelId.value && mutations.setupMode.value === "member") {
        void mutations.loadSessions();
      }
    },
    onResetRouteEmpty: () => {
      mutations.invalidateSessions();
    },
  });

  const mutations = useRoomResourceMutations({
    active,
    mobile,
    currentRoomId,
    currentChannelId,
    requestScope,
    snapshot,
    currentChannel,
    orderedActiveChannels,
    activeAgents,
    orderedGroups,
    sending,
    activeMainTab,
    roomPanel,
    messageQueue,
    queueCursor,
    dataSync,
    withoutMainTabPersist,
    resetSearch: search.resetSearch,
    cancelReply,
    selectMember,
    selectGroup,
    closeTerminalForMember: (memberId) => dialogsHost.value?.closeTerminalForMember(memberId),
  });

  const skeletonVisible = useDelayedSkeleton(
    () => active.value && dataSync.loading.value && !dataSync.messagesCurrent.value,
    () => (snapshot.value ? dataSync.currentQueryKey.value : "initial"),
  );

  const { interruptingMemberIds, interruptMember } = useMemberInterrupt(
    () => (active.value ? currentRoomId.value : undefined),
    () => currentChannelId.value,
    async (roomId, channelId) => {
      await fetchRoomSessions(roomId, undefined, channelId);
      const metadata = await dataSync.loadChannelMetadata(roomId, channelId, undefined, true);
      roomsStore.syncMetadata(metadata, channelId);
    },
  );
  const { resumingMemberIds, resumeMember } = useMemberResume(
    () => (active.value ? currentRoomId.value : undefined),
    () => currentChannelId.value,
    async (roomId, channelId, resumed) => {
      if (resumed) {
        dataSync.applyResourceChange(resumed.metadata, channelId);
        return;
      }
      const metadata = await dataSync.loadChannelMetadata(roomId, channelId, undefined, true);
      roomsStore.syncMetadata(metadata, channelId);
    },
  );

  const channelBarProps = computed(() => ({
    roomId: currentRoomId.value,
    defaultChannel: defaultChannel.value,
    archivedChannels: archivedChannels.value,
    archivedTotal: archivedTotal.value,
    channelId: currentChannelId.value,
    disabled:
      mutations.saving.value ||
      sending.value ||
      mutations.clearing.value ||
      mutations.archiving.value ||
      !currentRoomId.value,
  }));

  const memberPanelProps = computed(() => ({
    readonly: isArchivedChannel.value,
    members: activeAgents.value,
    groups: orderedGroups.value,
    treeOrder: treeOrder.value,
    snapshot: snapshot.value!,
    channelId: currentChannelId.value,
    busy: sending.value || mutations.saving.value || mutations.clearing.value,
    selectedMemberId: selectedMemberId.value,
    selectedGroupId: selectedGroupId.value,
    interruptingMemberIds: interruptingMemberIds.value,
    resumingMemberIds: resumingMemberIds.value,
    nameMaxLength: sessionNameMaxLength.value,
  }));

  function wrapBefore<Args extends unknown[]>(
    before: (() => void) | undefined,
    fn: (...args: Args) => unknown,
  ) {
    return (...args: Args) => {
      before?.();
      fn(...args);
    };
  }

  function bindChannelBarEvents(closeNavigation?: () => void) {
    return {
      move: moveChannel,
      edit: wrapBefore(closeNavigation, mutations.editChannel),
      archive: wrapBefore(closeNavigation, mutations.openArchive),
      clear: wrapBefore(closeNavigation, mutations.openClear),
      unarchive: wrapBefore(closeNavigation, mutations.openRestore),
      delete: wrapBefore(closeNavigation, (node: Channel) =>
        mutations.openDelete({ kind: "channel", node }),
      ),
      create: wrapBefore(closeNavigation, mutations.openChannelCreate),
      select: (channelId: string) => {
        if (closeNavigation) {
          void dataSync.selectChannel(channelId);
          closeNavigation();
        } else {
          void selectChannelFromMobile(channelId);
        }
      },
    };
  }

  function bindMemberPanelEvents(closeNavigation?: () => void) {
    const closeAfter =
      <Args extends unknown[]>(fn: (...args: Args) => unknown) =>
      (...args: Args) => {
        fn(...args);
        closeNavigation?.();
      };
    return {
      reorder: (order: typeof treeOrder.value) => {
        treeOrder.value = order;
      },
      moveMemberGroup: mutations.moveMemberToGroup,
      moveGroup: mutations.moveGroupToParent,
      interrupt: interruptMember,
      resume: resumeMember,
      openTerminal: closeAfter(openMemberTerminal),
      viewMemberDetails: viewMemberDetails,
      editMember: mutations.editMember,
      deleteMember: (node: Member) => mutations.openDelete({ kind: "member", node }),
      editGroup: (group: MemberGroup) => mutations.openMemberGroup(group),
      deleteGroup: (node: MemberGroup) => mutations.openDelete({ kind: "group", node }),
      select: closeAfter(selectMember),
      selectGroup: closeAfter(selectGroup),
      addMember: wrapBefore(closeNavigation, () =>
        mutations.openMemberSetup(selectedDirectoryId.value),
      ),
      createGroup: wrapBefore(closeNavigation, () =>
        mutations.openMemberGroup(undefined, selectedDirectoryId.value ?? null),
      ),
      addMemberToGroup: wrapBefore(closeNavigation, (group?: MemberGroup) =>
        mutations.openMemberSetup(group?.id),
      ),
      ...(closeNavigation
        ? {}
        : {
            messageMember: (member: Member) => void messageMemberFromMobile(member),
            messageGroup: (group: MemberGroup) => void messageGroupFromMobile(group),
          }),
    };
  }

  function scrollTimelineToMessage(messageId: string): void {
    const instance = timeline.value;
    if (instance && activeMainTab.value === "chat") {
      pendingScrollMessageId = undefined;
      instance.scrollToMessage(messageId);
      return;
    }
    pendingScrollMessageId = messageId;
  }

  watch([currentRoomId, currentChannelId], () => {
    composerFocus.clear();
    pendingScrollMessageId = undefined;
    savedChatPosition = undefined;
    savedChatQuery = undefined;
  });

  watch(
    mobile,
    (isMobile) => {
      const normalized = normalizeMainTabForViewport(activeMainTab.value, isMobile);
      if (normalized !== activeMainTab.value) {
        withoutMainTabPersist(() => {
          activeMainTab.value = normalized;
        });
      }
    },
    { immediate: true },
  );

  watch(
    activeMainTab,
    (tab) => {
      if (suspendMainTabPersist || !currentRoomId.value) {
        return;
      }
      mainTabStorage.save(currentRoomId.value, tab);
    },
    { flush: "sync" },
  );

  watch(activeMainTab, (tab, previous) => {
    if (tab !== "chat") {
      composerFocus.clear();
    }
    if (previous === "chat" && tab !== "chat") {
      search.closeResults();
      if (!search.keyword.value) {
        search.searchOpen.value = false;
      }
      pendingScrollMessageId = undefined;
      savedChatPosition = timeline.value?.capturePosition();
      savedChatQuery = dataSync.loadedQueryKey.value;
    }
  });

  watch(
    timeline,
    (instance) => {
      if (!instance || activeMainTab.value !== "chat") {
        return;
      }
      if (pendingScrollMessageId) {
        const messageId = pendingScrollMessageId;
        pendingScrollMessageId = undefined;
        instance.scrollToMessage(messageId);
        return;
      }
      if (savedChatPosition && savedChatQuery === dataSync.loadedQueryKey.value) {
        instance.restorePosition(savedChatPosition);
      } else if (visibleMessages.value.length) {
        instance.scrollToEnd();
      }
    },
    { flush: "post" },
  );

  watchPostEffect(() => {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    if (
      !active.value ||
      isArchivedChannel.value ||
      !activity.visible ||
      !roomId ||
      !channelId ||
      channelId !== props.channelId ||
      activeMainTab.value !== "chat" ||
      !timeline.value ||
      dataSync.loading.value ||
      dataSync.loadError.value ||
      !dataSync.messagesCurrent.value ||
      snapshot.value?.hasNewer
    ) {
      return;
    }
    const last = visibleMessages.value.at(-1);
    if (last) {
      activity.presented(roomId, channelId, last.seq);
    }
  });

  async function selectChannelFromMobile(channelId: string): Promise<void> {
    await dataSync.selectChannel(channelId);
    activeMainTab.value = "chat";
  }

  function syncDraftTargetsWhenUnmounted(
    mentionedMemberIds: string[],
    mentionedGroupIds: string[] = [],
  ): void {
    const scope = composerScope.value;
    if (!scope || composer.value) {
      return;
    }
    const existing = drafts.value[scope] ?? { content: "", mentionedMemberIds: [] };
    drafts.value[scope] = {
      ...existing,
      mentionedMemberIds,
      mentionedGroupIds,
    };
  }

  async function selectMember(memberId: string): Promise<void> {
    if (selectedMemberId.value === memberId) {
      roomPanel.selectMember(undefined);
      composer.value?.clearMemberSelection();
      syncDraftTargetsWhenUnmounted([]);
      return;
    }
    roomPanel.selectMember(memberId);
    composer.value?.selectMember(memberId);
    const isAgent = activeAgents.value.some((member) => member.id === memberId);
    syncDraftTargetsWhenUnmounted(isAgent ? [memberId] : []);
  }

  async function messageMemberFromMobile(member: Member): Promise<void> {
    roomPanel.selectMember(member.id);
    await composerFocus.focusInChat({ kind: "member", id: member.id });
  }

  function viewMemberDetails(member: Member): void {
    roomPanel.inspectMember(member.id);
    roomPanel.openDrawer();
  }

  function openMemberTerminal(member: Member): void {
    dialogsHost.value?.openMemberTerminal(member);
  }

  async function messageTerminalMember(member: Member): Promise<void> {
    await composerFocus.focusInChat({ kind: "member", id: member.id });
  }

  function selectChatMember(memberId: string, expandIfCollapsed = false): void {
    composer.value?.selectOnlyMember(
      memberId,
      expandIfCollapsed ? { expandIfCollapsed: true } : undefined,
    );
    if (activeMembers.value.some((member) => member.id === memberId)) {
      roomPanel.inspectMember(memberId);
    }
  }

  async function selectGroup(group: MemberGroup | null): Promise<void> {
    roomPanel.selectGroup(group);
    composer.value?.selectGroup(group?.id ?? null);
    if (group === null) {
      syncDraftTargetsWhenUnmounted(activeAgents.value.map((member) => member.id));
    } else {
      syncDraftTargetsWhenUnmounted([], [group.id]);
    }
  }

  async function messageGroupFromMobile(group: MemberGroup): Promise<void> {
    roomPanel.selectGroup(group);
    await composerFocus.focusInChat({ kind: "group", id: group.id });
  }

  function selectMessage(messageId: string): void {
    const message =
      visibleMessages.value.find((message) => message.id === messageId) ??
      queueMessages.value.find((message) => message.id === messageId);
    if (message) {
      roomPanel.selectMessage(message);
      composer.value?.selectSenderIfEmpty(message.senderId);
    }
  }

  async function selectQueueMessage(messageId: string): Promise<void> {
    selectMessage(messageId);
    if (
      activeMainTab.value !== "chat" &&
      visibleMessages.value.some(({ id }) => id === messageId)
    ) {
      savedChatPosition = undefined;
      savedChatQuery = undefined;
      pendingScrollMessageId = messageId;
      activeMainTab.value = "chat";
      await nextTick();
    }
    if (activeMainTab.value === "chat") {
      scrollTimelineToMessage(messageId);
    }
  }

  async function openSourceMessage(seq: number): Promise<void> {
    const channelId = currentChannelId.value;
    drawerOpen.value = false;
    savedChatPosition = undefined;
    savedChatQuery = undefined;
    let found = visibleMessages.value.find((message) => message.seq === seq);
    if (found) {
      roomPanel.selectMessage(found);
      pendingScrollMessageId = found.id;
      activeMainTab.value = "chat";
      await nextTick();
      if (pendingScrollMessageId === found.id && timeline.value) {
        scrollTimelineToMessage(found.id);
      }
      return;
    }
    pendingScrollMessageId = undefined;
    activeMainTab.value = "chat";
    if (channelId) {
      selectedMemberId.value = undefined;
      search.resetSearch();
      if (
        !(await dataSync.loadRoom({ aroundSeq: seq, preservePosition: false })) ||
        channelId !== currentChannelId.value
      ) {
        return;
      }
      found = visibleMessages.value.find((message) => message.seq === seq);
    }
    if (!found) {
      toasts.error({ key: "tasks.sourceUnavailable", params: { seq } });
      return;
    }
    roomPanel.selectMessage(found);
    await nextTick();
    scrollTimelineToMessage(found.id);
  }

  function quoteMessage(message: RoomMessage): void {
    if (sending.value) {
      return;
    }
    replyTo.value = message;
    void composer.value?.quote(message);
  }

  function cancelReply(): void {
    const scope = requestScope.value;
    const draft = scope ? drafts.value[scope] : undefined;
    if (draft) {
      draft.replyToMessageId = undefined;
    }
    replyTo.value = undefined;
  }

  async function sendMessage(draft: MessageDraft): Promise<void> {
    const scope = requestScope.value;
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const editing = scope ? drafts.value[scope] : undefined;
    if (
      isArchivedChannel.value ||
      sending.value ||
      mutations.clearing.value ||
      !scope ||
      !roomId ||
      !channelId ||
      !editing
    ) {
      return;
    }
    const current = () => scope === requestScope.value;
    sending.value = true;
    try {
      const sentMessage = await publication.send(roomId, channelId, draft, draftSnapshot(editing));
      if (!sentMessage) {
        return;
      }
      toasts.success({ key: "notice.published" });
      if (!current()) {
        return;
      }
      speech.stopSpeech();
      if (activeMainTab.value !== "tasks") {
        roomPanel.selectMessage(sentMessage);
      } else {
        savedChatPosition = undefined;
        savedChatQuery = undefined;
      }
      selectedMemberId.value = undefined;
      await dataSync.loadRoom({ preservePosition: false });
      const latest = visibleMessages.value.at(-1);
      if (current() && activeMainTab.value !== "tasks" && latest && latest.seq > sentMessage.seq) {
        roomPanel.followLatestMessage(latest, sentMessage.id);
      }
    } finally {
      sending.value = false;
    }
    await nextTick();
    if (current()) {
      timeline.value?.scrollToEnd();
    }
  }

  async function loadAppConfig(): Promise<void> {
    try {
      const info = await fetchAppInfo();
      sessionNameMaxLength.value = normalizeSessionNameMaxLength(info.sessionNameMaxLength);
    } catch {
      sessionNameMaxLength.value = DEFAULT_SESSION_NAME_MAX_LENGTH;
    }
  }

  onMounted(() => {
    mobileQuery.addEventListener("change", syncMobileViewport);
    void loadAppConfig();
    void dataSync.initialize();
  });

  onBeforeUnmount(() => {
    mobileQuery.removeEventListener("change", syncMobileViewport);
  });

  watch(isArchivedChannel, (archived) => {
    if (!archived) {
      return;
    }
    dataSync.stopActiveEvents();
    queueCursor.reset();
    messageQueue.reset();
    tasks.clearTaskDialog();
    mutations.closeArchivedDialogs();
  });
</script>

<style scoped>
  .archived-banner {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    padding: 10px 16px;
    border-top: 1px solid hsl(var(--border));
    background: hsl(var(--muted));
    color: hsl(var(--muted-foreground));
  }
  .archived-banner-icon {
    flex-shrink: 0;
  }
  .archived-banner-text {
    min-width: 0;
  }
  .archived-restore-link {
    padding: 0;
    border: 0;
    background: none;
    color: hsl(var(--primary));
    font: inherit;
    cursor: pointer;
  }
  .archived-restore-link:hover {
    text-decoration: underline;
  }
  .room-initial-state {
    display: flex;
    min-height: 100%;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 14px;
    padding: 32px;
    text-align: center;
  }
  .room-initial-state > svg {
    width: 36px;
    height: 36px;
    margin-bottom: 8px;
    color: hsl(var(--primary));
  }
  .room-initial-state h1 {
    font-size: var(--font-size-title);
    line-height: var(--line-height-title);
    font-weight: 600;
  }
  .room-initial-state p {
    max-width: 420px;
    color: hsl(var(--muted-foreground));
  }
  .room-initial-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: 10px;
  }
  .room-alert {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 24px;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    background: hsl(var(--destructive) / 0.04);
    color: hsl(var(--destructive));
  }
  .room-alert button {
    margin-left: auto;
    flex-shrink: 0;
    text-decoration: underline;
  }
  @media (max-width: 720px) {
    .room-alert {
      padding: 8px 16px;
    }
  }
</style>
