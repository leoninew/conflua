<template>
  <RoomLoadingSkeleton v-if="!snapshot && loading" :visible="skeletonVisible" />
  <div v-else-if="!snapshot" class="room-initial-state">
    <template v-if="loadError">
      <AppIcon name="chat" />
      <h1>{{ t("room.unavailable") }}</h1>
      <p role="alert">{{ translateMessage(loadError) }}</p>
      <div class="room-initial-actions">
        <AppButton @click="retry">{{ t("room.reload") }}</AppButton>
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
          :room-id="currentRoomId"
          :default-channel="defaultChannel"
          :archived-channels="archivedChannels"
          :archived-total="archivedTotal"
          :channel-id="currentChannelId"
          :disabled="saving || sending || clearing || archiving || !currentRoomId"
          @move="moveChannel"
          @edit="
            closeNavigation();
            editChannel($event);
          "
          @archive="
            closeNavigation();
            openArchive($event);
          "
          @clear="
            closeNavigation();
            openClear($event);
          "
          @unarchive="
            closeNavigation();
            restoreTarget = $event;
          "
          @delete="
            closeNavigation();
            openDelete({ kind: 'channel', node: $event });
          "
          @create="
            closeNavigation();
            openChannelCreate();
          "
          @select="
            selectChannel($event);
            closeNavigation();
          "
        />
        <MemberPanel
          :key="composerScope"
          :readonly="isArchivedChannel"
          :members="activeAgents"
          :groups="orderedGroups"
          :tree-order="treeOrder"
          :snapshot="snapshot"
          :channel-id="currentChannelId"
          :busy="sending || saving || clearing"
          :selected-member-id="selectedMemberId"
          :selected-group-id="selectedGroupId"
          :interrupting-member-ids="interruptingMemberIds"
          :resuming-member-ids="resumingMemberIds"
          :name-max-length="sessionNameMaxLength"
          @reorder="treeOrder = $event"
          @move-member-group="moveMemberToGroup"
          @move-group="moveGroupToParent"
          @interrupt="interruptMember"
          @resume="resumeMember"
          @open-terminal="
            openMemberTerminal($event);
            closeNavigation();
          "
          @view-member-details="viewMemberDetails"
          @edit-member="editMember"
          @delete-member="openDelete({ kind: 'member', node: $event })"
          @edit-group="openMemberGroup($event)"
          @delete-group="openDelete({ kind: 'group', node: $event })"
          @select="
            selectMember($event);
            closeNavigation();
          "
          @add-member="
            closeNavigation();
            openMemberSetup(selectedDirectoryId);
          "
          @create-group="
            closeNavigation();
            openMemberGroup(undefined, selectedDirectoryId ?? null);
          "
          @select-group="
            selectGroup($event);
            closeNavigation();
          "
          @add-member-to-group="
            closeNavigation();
            openMemberSetup($event?.id);
          "
        />
      </aside>
    </template>

    <section class="conversation-panel" :aria-label="t('room.title')">
      <TabsRoot v-model="activeMainTab" class="conversation-messages">
        <header
          class="room-panel-heading conversation-heading"
          :class="{ 'conversation-heading-tasks': activeMainTab === 'tasks' }"
        >
          <div class="conversation-title">
            <TabsList class="conversation-tabs" :aria-label="t('room.mainTabs')">
              <template v-if="mobile">
                <TabsTrigger value="channels" class="conversation-tab">{{
                  t("channel.label")
                }}</TabsTrigger>
                <TabsTrigger value="members" class="conversation-tab">{{
                  t("sidebar.members")
                }}</TabsTrigger>
              </template>
              <TabsTrigger value="chat" class="conversation-tab">{{ t("room.title") }}</TabsTrigger>
              <TabsTrigger value="tasks" class="conversation-tab">{{
                t("tasks.panel")
              }}</TabsTrigger>
            </TabsList>
            <div
              v-if="activeMainTab === 'chat' || activeMainTab === 'tasks'"
              class="conversation-title-actions"
            >
              <button
                v-if="activeMainTab === 'chat' && !searchExpanded"
                type="button"
                class="icon-button search-toggle"
                :aria-label="t('room.openSearch')"
                :title="t('room.openSearch')"
                aria-expanded="false"
                @click="openSearch"
              >
                <AppIcon name="search" />
              </button>
              <AppButton
                variant="plain"
                class="icon-button details-toggle"
                :aria-label="t('sidebar.openRight')"
                :title="t('sidebar.openDetails')"
                :aria-expanded="drawerOpen"
                @click="roomPanel.openDrawer"
              >
                <AppIcon name="panel-right-open" />
              </AppButton>
            </div>
          </div>
          <div
            v-if="activeMainTab === 'chat' && searchExpanded"
            class="conversation-actions conversation-search-actions"
          >
            <form
              ref="searchForm"
              class="conversation-search"
              role="search"
              :aria-label="t('room.searchRoom')"
              @submit.prevent="submitSearch"
              @focusout="onSearchFocusOut"
            >
              <div class="conversation-search-field">
                <button
                  type="submit"
                  class="conversation-search-submit"
                  :aria-label="searchText.trim() ? t('room.search') : t('room.refresh')"
                  :title="searchText.trim() ? t('room.search') : t('room.refresh')"
                  :disabled="loading || refreshingSessions || sending || clearing"
                >
                  <AppIcon name="search" />
                </button>
                <AppInput
                  v-model="searchText"
                  type="search"
                  name="keyword"
                  maxlength="200"
                  :placeholder="t('room.searchPlaceholder')"
                  :aria-label="t('room.search')"
                  :clear-label="t('room.clearSearch')"
                  autocomplete="off"
                  @keydown.escape="closeSearch"
                />
              </div>
            </form>
          </div>
          <div
            v-else-if="activeMainTab === 'tasks' && !isArchivedChannel"
            class="conversation-actions task-heading-actions"
          >
            <AppButton
              variant="primary"
              class="task-create-button"
              :disabled="!taskChannelId || taskSaving"
              @click="openTaskDialog({ kind: 'create' })"
            >
              {{ t("tasks.create") }}
            </AppButton>
          </div>
        </header>
        <TabsContent
          v-if="mobile"
          value="channels"
          class="conversation-tab-content mobile-tab-scroll"
        >
          <ChannelBar
            v-model:channels="sortableChannels"
            :room-id="currentRoomId"
            :default-channel="defaultChannel"
            :archived-channels="archivedChannels"
            :archived-total="archivedTotal"
            :channel-id="currentChannelId"
            :disabled="saving || sending || clearing || archiving || !currentRoomId"
            @move="moveChannel"
            @edit="editChannel($event)"
            @archive="openArchive($event)"
            @clear="openClear($event)"
            @unarchive="restoreTarget = $event"
            @delete="openDelete({ kind: 'channel', node: $event })"
            @create="openChannelCreate()"
            @select="selectChannelFromMobile($event)"
          />
        </TabsContent>
        <TabsContent
          v-if="mobile"
          value="members"
          class="conversation-tab-content mobile-tab-scroll"
        >
          <MemberPanel
            :key="`mobile:${composerScope}`"
            :readonly="isArchivedChannel"
            :tap-opens-menu="mobile"
            :members="activeAgents"
            :groups="orderedGroups"
            :tree-order="treeOrder"
            :snapshot="snapshot"
            :channel-id="currentChannelId"
            :busy="sending || saving || clearing"
            :selected-member-id="selectedMemberId"
            :selected-group-id="selectedGroupId"
            :interrupting-member-ids="interruptingMemberIds"
            :resuming-member-ids="resumingMemberIds"
            :name-max-length="sessionNameMaxLength"
            @reorder="treeOrder = $event"
            @move-member-group="moveMemberToGroup"
            @move-group="moveGroupToParent"
            @interrupt="interruptMember"
            @resume="resumeMember"
            @open-terminal="openMemberTerminal($event)"
            @view-member-details="viewMemberDetails"
            @edit-member="editMember"
            @delete-member="openDelete({ kind: 'member', node: $event })"
            @edit-group="openMemberGroup($event)"
            @delete-group="openDelete({ kind: 'group', node: $event })"
            @select="selectMemberFromMobile($event)"
            @message-member="messageMemberFromMobile($event)"
            @message-group="messageGroupFromMobile($event)"
            @add-member="openMemberSetup(selectedDirectoryId)"
            @create-group="openMemberGroup(undefined, selectedDirectoryId ?? null)"
            @select-group="selectGroupFromMobile($event)"
            @add-member-to-group="openMemberSetup($event?.id)"
          />
        </TabsContent>
        <TabsContent value="chat" class="conversation-tab-content">
          <div v-if="loadError" class="room-alert" role="alert">
            <span>{{ translateMessage(loadError) }}</span>
            <button type="button" @click="loadRoom()">{{ t("common.retry") }}</button>
          </div>
          <MessageTimeline
            ref="timeline"
            :readonly="isArchivedChannel"
            :messages="messagesCurrent ? visibleMessages : []"
            :has-more="snapshot.hasMore"
            :has-newer="snapshot.hasNewer"
            :loading-older="loadingOlder"
            :unavailable="loadError !== null && !messagesCurrent"
            :members="orderedMembers"
            :sessions="snapshot.sessions"
            :skill-descriptions="skillDescriptions"
            :selected-message-id="detailMessage?.id"
            :loading="loading && !messagesCurrent"
            :skeleton-visible="skeletonVisible"
            :refreshing="loading && messagesCurrent"
            :searching="Boolean(keyword)"
            @load-older="loadOlder"
            @latest="loadLatest"
            @reply="quoteMessage"
            @reference="showReference"
            @select="selectMessage"
            @select-member="selectTimelineMember"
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
                  @click="restoreTarget = currentChannel"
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
            :messages="messagesCurrent ? visibleMessages : []"
            :sessions="snapshot.sessions"
            :reply-to="replyTo"
            :sending="sending || clearing"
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
            :tasks="tasks"
            :selected-task-id="selectedTask?.id"
            :members="orderedMembers"
            :loading="taskLoading"
            :saving="taskSaving"
            :load-error="taskLoadError"
            :write-error="taskDialog ? undefined : taskWriteError"
            @select="selectTask"
            @refresh="refreshTasks"
            @add-subtask="addSubtask"
            @edit="editTask"
            @delete="confirmTaskDelete"
            @update-status="changeTaskStatus"
          />
        </TabsContent>
      </TabsRoot>
    </section>

    <template #details="{ collapse }">
      <TaskDetails
        v-if="showingTaskDetails"
        :readonly="isArchivedChannel"
        :task="selectedTask"
        :tasks="tasks"
        :members="orderedMembers"
        :saving="taskSaving || !taskChannelId"
        :write-error="taskDialog ? undefined : taskWriteError"
        :name-max-length="sessionNameMaxLength"
        @collapse="collapse"
        @open-source-message="openSourceMessage"
        @edit="editTask"
        @delete="confirmTaskDelete"
        @create="openTaskDialog({ kind: 'create' })"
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
        :busy="sending || saving || clearing"
        @select-details-tab="roomPanel.selectDetailsTab"
        @close="roomPanel.closeDetails"
        @collapse="collapse"
        @edit-channel="editChannel"
        @archive-channel="openArchive"
        @unarchive-channel="restoreTarget = $event"
        @delete-channel="openDelete({ kind: 'channel', node: $event })"
        @edit-member="editMember"
        @open-terminal="openMemberTerminal"
        @edit-group="openMemberGroup($event)"
        @delete-group="openDelete({ kind: 'group', node: $event })"
        @select-member="selectDetailsMember"
        @delete-member="openDelete({ kind: 'member', node: $event })"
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
  <TaskEditDialog
    v-if="taskDialog?.kind === 'edit' || taskDialog?.kind === 'create'"
    :task="taskDialog.kind === 'edit' ? taskDialog.task : undefined"
    :initial-parent-task-id="taskDialog.kind === 'create' ? taskDialog.parentTaskId : undefined"
    :tasks="tasks"
    :members="orderedMembers"
    :saving="taskSaving"
    :error="taskWriteError"
    @close="closeTaskDialog"
    @create="(request) => saveTask((channelId) => createTask(channelId, request))"
    @update="(id, request) => saveTask((channelId) => updateTask(channelId, id, request))"
  />
  <AppDialog
    v-if="taskDialog?.kind === 'delete'"
    :open="true"
    :busy="taskSaving"
    :title="t('tasks.deleteTitle', { seq: taskDialog.task.seq })"
    initial-focus="#task-confirm-cancel"
    @close="closeTaskDialog"
  >
    <div class="setup-form-content">
      <p>{{ t("tasks.deletePrompt", { title: taskDialog.task.title }) }}</p>
      <p v-if="taskWriteError" class="field-error" role="alert">
        {{ translateMessage(taskWriteError) }}
      </p>
    </div>
    <footer class="dialog-actions">
      <AppButton
        id="task-confirm-cancel"
        variant="secondary"
        :disabled="taskSaving"
        @click="closeTaskDialog"
      >
        {{ t("common.cancel") }}
      </AppButton>
      <AppButton variant="warning" :loading="taskSaving" @click="confirmTaskRemoval">
        {{ t("common.delete") }}
      </AppButton>
    </footer>
  </AppDialog>
  <ChannelCreateDialog
    :open="channelCreateOpen"
    :room-id="currentRoomId"
    :source-channel-id="currentChannelId"
    :workspace-path="
      snapshot?.room.workspacePath ??
      roomsStore.rooms.find((room) => room.id === currentRoomId)?.workspacePath
    "
    @close="channelCreateOpen = false"
    @created="openCreatedChannel"
  />
  <ChannelEditDialog
    :channel="editingChannel"
    :saving="saving"
    :error="setupError"
    @close="editingChannel = undefined"
    @save="saveChannel"
  />
  <ChannelArchiveDialog
    :channel="archiveTarget"
    :busy="archiving"
    :error="archiveError"
    :partial-result="archivePartial"
    @close="closeArchive"
    @confirm="archiveChannel"
  />
  <ChannelUnarchiveDialog
    v-if="restoreTarget"
    :key="restoreTarget.id"
    :channel="restoreTarget"
    @close="restoreTarget = undefined"
    @restored="onRestored"
  />
  <RoomSetupDialog
    :mode="setupMode"
    :saving="saving"
    :error="setupError"
    :sessions="sessions"
    :sessions-loading="sessionsLoading"
    :sessions-error="sessionsError"
    :room-id="currentRoomId"
    :channel-id="currentChannelId"
    :groups="orderedGroups"
    :group-id="newMemberGroupId"
    :new-session-created="!!newMemberSessionId"
    @close="setupMode = undefined"
    @create-member="saveNewMember"
    @reload-sessions="loadSessions"
  />
  <MemberEditDialog
    :member="editingMember"
    :linked-session="editingLinkedSession"
    :session-name-max-length="sessionNameMaxLength"
    :groups="orderedGroups"
    :current-channel-id="currentChannelId"
    :working-path="currentChannel?.workingPath ?? snapshot?.workingPath"
    :channels="orderedActiveChannels"
    :saving="saving"
    :error="setupError"
    @close="editingMember = undefined"
    @save="saveMember"
  />
  <MemberGroupDialog
    :open="groupDialogOpen"
    :group="editingGroup"
    :default-parent-group-id="newGroupParentId"
    :groups="orderedGroups"
    :saving="saving"
    :error="setupError"
    @close="groupDialogOpen = false"
    @save="saveMemberGroup"
  />
  <RoomDeleteDialog
    :target="deleteTarget"
    :group-has-contents="deleteGroupHasContents"
    :group-removal-partial="groupRemovalPartial"
    :room-id="currentRoomId"
    :channel-id="currentChannelId"
    :locked="deleteLocked"
    :member-deleted="memberDeleted"
    :saving="saving"
    :error="setupError"
    :session-bindings="deleteSessionBindings"
    :recovery-session-id="deleteRecoverySessionId"
    @close="deleteTarget = undefined"
    @confirm="deleteNode"
  />
  <RoomClearDialog
    :channel="clearTarget"
    :saving="clearing"
    :error="clearError"
    @close="clearTarget = undefined"
    @confirm="clearSelectedChannel"
  />
  <MemberTerminalDrawer
    :open="Boolean(terminalMember && currentRoomId && currentChannelId)"
    :room-id="currentRoomId ?? ''"
    :channel-id="currentChannelId ?? ''"
    :member="terminalMember"
    :session-name="terminalSessionName"
    :runtime="terminalRuntime"
    :interrupting="Boolean(terminalMember && interruptingMemberIds.includes(terminalMember.id))"
    @close="closeMemberTerminal"
    @interrupt="interruptMember"
    @message="messageTerminalMember"
  />
</template>

<script setup lang="ts">
  import { TabsContent, TabsList, TabsRoot, TabsTrigger } from "reka-ui";
  import {
    computed,
    nextTick,
    onActivated,
    onBeforeUnmount,
    onDeactivated,
    onMounted,
    ref,
    watch,
    watchPostEffect,
  } from "vue";
  import { useRoute, useRouter } from "vue-router";
  import { useI18n } from "vue-i18n";
  import { translateMessage } from "@/i18n";
  import type { MessageDescriptor } from "@/i18n";

  import AppButton from "@/components/AppButton.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppInput from "@/components/AppInput.vue";
  import ChannelBar from "@/domains/channel/ChannelBar.vue";
  import ChannelArchiveDialog, {
    type ChannelArchiveConfirm,
  } from "@/domains/channel/ChannelArchiveDialog.vue";
  import ChannelCreateDialog from "@/domains/channel/ChannelCreateDialog.vue";
  import ChannelEditDialog from "@/domains/channel/ChannelEditDialog.vue";
  import ChannelUnarchiveDialog from "@/domains/channel/ChannelUnarchiveDialog.vue";
  import { formatDateTime } from "@/utils/time";
  import { draftScope } from "@/domains/channel/channelRoutes";
  import { createMessagePublication } from "@/domains/room/messagePublication";
  import { useChannelOrder } from "@/domains/channel/useChannelOrder";
  import { useChannelArchive } from "@/domains/channel/useChannelArchive";
  import MemberEditDialog from "@/domains/room/MemberEditDialog.vue";
  import MemberGroupDialog from "@/domains/room/MemberGroupDialog.vue";
  import MemberPanel from "@/domains/room/MemberPanel.vue";
  import MemberTerminalDrawer from "@/domains/room/MemberTerminalDrawer.vue";
  import { memberSessionName, memberSessionRuntime } from "@/domains/room/memberSessionName";
  import MessageDetails from "@/domains/room/MessageDetails.vue";
  import MessageQueue from "@/domains/room/MessageQueue.vue";
  import MessageTimeline from "@/domains/room/MessageTimeline.vue";
  import RoomComposer from "@/domains/room/RoomComposer.vue";
  import RoomClearDialog from "@/domains/room/RoomClearDialog.vue";
  import RoomDeleteDialog from "@/domains/room/RoomDeleteDialog.vue";
  import type { DeleteOptions, DeleteTarget } from "@/domains/room/RoomDeleteDialog.vue";
  import RoomLoadingSkeleton from "@/domains/room/RoomLoadingSkeleton.vue";
  import RoomSetupDialog from "@/domains/room/RoomSetupDialog.vue";
  import RoomWorkbench from "@/domains/room/RoomWorkbench.vue";
  import { useComposerFocus } from "@/domains/room/useComposerFocus";
  import { useMessageQueue } from "@/domains/room/useMessageQueue";
  import { useMemberInterrupt } from "@/domains/room/useMemberInterrupt";
  import { useMemberResume } from "@/domains/room/useMemberResume";
  import {
    createdChannelMainTab,
    createRoomMainTabStorage,
    defaultMainTabForViewport,
    normalizeMainTabForViewport,
    resolveRoomMainTab,
    useRoomPanel,
  } from "@/domains/room/useRoomPanel";
  import { useRoomCapabilities } from "@/domains/room/useRoomCapabilities";
  import { draftSnapshot, useRoomDraft } from "@/domains/room/useRoomDraft";
  import { useRoomResourceOrder } from "@/domains/room/useRoomResourceOrder";
  import { createNewSessionSelectionStorage } from "@/domains/room/useSessionModels";
  import TaskDetails from "@/domains/room/TaskDetails.vue";
  import TaskEditDialog from "@/domains/room/TaskEditDialog.vue";
  import TaskPanel from "@/domains/room/TaskPanel.vue";
  import { pickDefaultTask } from "@/domains/room/taskTree";
  import { loadRoomEventUpdates, tasksChanged } from "@/domains/room/roomEventUpdates";
  import { messageQueryKey, mergeRefreshedSnapshot } from "@/domains/room/roomMessageQuery";
  import {
    createRoomMetadataLoader,
    type MetadataMutationToken,
  } from "@/domains/room/roomMetadataLoader";
  import { useDelayedSkeleton } from "@/domains/room/useDelayedSkeleton";
  import { ApiClientError, describeApiError, isUnknownWrite } from "@/services/api";
  import type { GroupRemovalPartial, SessionBinding } from "@/services/api";
  import {
    DEFAULT_SESSION_NAME_MAX_LENGTH,
    fetchAppInfo,
    normalizeSessionNameMaxLength,
  } from "@/services/appInfoApi";
  import { roomCacheKey } from "@/services/cacheKeys";
  import { useBackHandler } from "@/services/mobileBack";
  import {
    addRoomMember,
    fetchRoom,
    fetchRoomMessages,
    fetchRoomMessage,
    fetchRoomMetadata,
    fetchRoomSessions,
    removeRoomMember,
    updateRoomMember,
    saveRoomMemberGroup,
    updateRoomMemberGroup,
    deleteRoomMemberGroup,
  } from "@/services/roomApi";
  import type {
    AgentRuntime,
    NewMember,
    Member,
    MessageDraft,
    RoomMessage,
    MessageQuery,
    RoomEventPage,
    RoomMetadata,
    SessionCandidate,
    UpdateMember,
    MemberGroup,
    SaveMemberGroup,
  } from "@/services/roomApi";
  import { canOpenMemberTerminal } from "@/services/memberTerminal";
  import { subscribeRoomEvents } from "@/services/roomEvents";
  import { planIncomingSpeech, useSpeechPlayback } from "@/services/speechPlayback";
  import { fetchChannel, type Channel, type UpdateChannel } from "@/services/channelApi";
  import {
    createTask,
    deleteTask,
    updateTask,
    type Task,
    type TaskStatus,
  } from "@/services/taskApi";
  import { useRoomsStore } from "@/stores/rooms";
  import { useNavigationActivity } from "@/stores/navigationActivity";
  import { useChannelsStore } from "@/stores/channels";
  import { usePreferencesStore } from "@/stores/preferences";
  import { useSessionModelsStore } from "@/stores/sessionModels";
  import { useChannelTasks } from "@/stores/tasks";
  import { useToastsStore } from "@/stores/toasts";

  import "./room.css";

  type ResourceDeleteTarget = Exclude<DeleteTarget, { kind: "room" }>;
  type TaskDialog =
    { kind: "edit" | "delete"; task: Task } | { kind: "create"; parentTaskId?: string };

  const props = defineProps<{ roomId?: string; channelId?: string }>();
  const { locale, t } = useI18n();
  const speech = useSpeechPlayback();
  const currentRoute = useRoute();
  const router = useRouter();
  const roomsStore = useRoomsStore();
  const channelsStore = useChannelsStore();
  const preferencesStore = usePreferencesStore();
  const sessionModelsStore = useSessionModelsStore();
  const active = ref(true);
  let activatedBefore = false;
  const toasts = useToastsStore();
  const currentRoomId = ref<string>();
  const currentChannelId = ref<string>();
  const channelCreateOpen = ref(false);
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
  const restoreTarget = ref<Channel>();
  const composerScope = computed(() =>
    currentRoomId.value && currentChannelId.value
      ? draftScope(currentRoomId.value, currentChannelId.value)
      : "",
  );
  const searchText = ref("");
  const keyword = ref("");
  const searchOpen = ref(false);
  const searchExpanded = computed(() => searchOpen.value || Boolean(keyword.value));
  const searchForm = ref<HTMLFormElement>();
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
  const {
    tasks,
    loading: taskLoading,
    saving: taskSaving,
    loadError: taskLoadError,
    writeError: taskWriteError,
    refresh: refreshTasks,
    markStale: markTasksStale,
    mutate: mutateTasks,
    dispose: disposeTasks,
  } = useChannelTasks(() => taskChannelId.value, {
    enabled: () => activeMainTab.value === "tasks",
  });
  watch(taskLoadError, (error) => {
    if (error && active.value) {
      toasts.error(error);
    }
  });
  const taskDialog = ref<TaskDialog>();
  const tasksById = computed(() => new Map(tasks.value.map((task) => [task.id, task])));
  const selectedTask = computed(() => {
    const target = detailTarget.value;
    return target?.kind === "task" ? tasksById.value.get(target.id) : undefined;
  });
  watch(taskChannelId, () => {
    taskDialog.value = undefined;
  });
  watch([tasks, activeMainTab, detailTarget], () => {
    roomPanel.syncTasks(tasks.value, pickDefaultTask(tasks.value)?.id);
  });
  watch(tasksById, (index) => {
    const dialog = taskDialog.value;
    const taskId = dialog && "task" in dialog ? dialog.task.id : undefined;
    const parentId = dialog?.kind === "create" ? dialog.parentTaskId : undefined;
    if ((taskId && !index.has(taskId)) || (parentId && !index.has(parentId))) {
      closeTaskDialog();
    }
  });
  onBeforeUnmount(disposeTasks);
  const loadedQueryKey = ref<string>();
  const currentQueryKey = computed(() =>
    messageQueryKey(currentRoomId.value, currentChannelId.value, filters()),
  );
  const messagesCurrent = computed(
    () => Boolean(snapshot.value) && loadedQueryKey.value === currentQueryKey.value,
  );
  const requestScope = computed(() =>
    active.value && currentRoomId.value && currentChannelId.value
      ? draftScope(currentRoomId.value, currentChannelId.value)
      : undefined,
  );
  const { interruptingMemberIds, interruptMember } = useMemberInterrupt(
    () => (active.value ? currentRoomId.value : undefined),
    () => currentChannelId.value,
    async (roomId, channelId) => {
      await fetchRoomSessions(roomId, undefined, channelId);
      const metadata = await loadChannelMetadata(roomId, channelId, undefined, true);
      roomsStore.syncMetadata(metadata, channelId);
    },
  );
  const { resumingMemberIds, resumeMember } = useMemberResume(
    () => (active.value ? currentRoomId.value : undefined),
    () => currentChannelId.value,
    async (roomId, channelId, resumed) => {
      if (resumed) {
        applyResourceChange(resumed.metadata, channelId);
        return;
      }
      const metadata = await loadChannelMetadata(roomId, channelId, undefined, true);
      roomsStore.syncMetadata(metadata, channelId);
    },
  );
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
  const loading = ref(true);
  const skeletonVisible = useDelayedSkeleton(
    () => active.value && loading.value && !messagesCurrent.value,
    () => (snapshot.value ? currentQueryKey.value : "initial"),
  );
  const refreshingSessions = ref(false);
  const loadingOlder = ref(false);
  const sending = ref(false);
  const loadError = ref<MessageDescriptor | null>(null);
  const replyTo = ref<RoomMessage>();
  const composer = ref<InstanceType<typeof RoomComposer>>();
  const composerFocus = useComposerFocus({ activeMainTab, composer });
  const timeline = ref<InstanceType<typeof MessageTimeline>>();
  let pendingScrollMessageId: string | undefined;
  let savedChatPosition: ReturnType<InstanceType<typeof MessageTimeline>["capturePosition"]>;
  let savedChatQuery: string | undefined;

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
      if (!keyword.value) {
        searchOpen.value = false;
      }
      pendingScrollMessageId = undefined;
      savedChatPosition = timeline.value?.capturePosition();
      savedChatQuery = loadedQueryKey.value;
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
      if (savedChatPosition && savedChatQuery === loadedQueryKey.value) {
        instance.restorePosition(savedChatPosition);
      } else if (visibleMessages.value.length) {
        instance.scrollToEnd();
      }
    },
    { flush: "post" },
  );
  const activity = useNavigationActivity();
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
      loading.value ||
      loadError.value ||
      !messagesCurrent.value ||
      keyword.value
    ) {
      return;
    }
    const last = visibleMessages.value.at(-1);
    if (last) {
      activity.presented(roomId, channelId, last.seq);
    }
  });
  const { drafts, open: openDraft, finish: finishDraft } = useRoomDraft();
  const publication = createMessagePublication(sessionStorage, toasts, (scope, sent, snapshot) => {
    if (finishDraft(scope, sent, snapshot) && scope === requestScope.value) {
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
  const setupMode = ref<"member">();
  const editingMember = ref<Member>();
  const sessionNameMaxLength = ref(DEFAULT_SESSION_NAME_MAX_LENGTH);
  const editingLinkedSession = computed(() => {
    const member = editingMember.value;
    const currentSnapshot = snapshot.value;
    if (!member?.sessionId || !currentSnapshot) {
      return undefined;
    }
    const matched = currentSnapshot.sessions.find((session) => session.id === member.sessionId);
    if (!matched) {
      return undefined;
    }
    return {
      ...matched,
      runtime:
        matched.runtime ??
        memberSessionRuntime(member, currentSnapshot.members, currentSnapshot.sessions),
    };
  });
  const terminalMemberId = ref<string>();
  const terminalMember = computed(() => {
    const memberId = terminalMemberId.value;
    if (!memberId) {
      return undefined;
    }
    const candidate = snapshot.value?.members.find((member) => member.id === memberId);
    return candidate && canOpenMemberTerminal(candidate) ? candidate : undefined;
  });
  const terminalSessionName = computed(() =>
    terminalMember.value && snapshot.value
      ? memberSessionName(terminalMember.value, snapshot.value.members, snapshot.value.sessions)
      : undefined,
  );
  const terminalRuntime = computed(() =>
    terminalMember.value && snapshot.value
      ? memberSessionRuntime(terminalMember.value, snapshot.value.members, snapshot.value.sessions)
      : undefined,
  );
  const editingGroup = ref<MemberGroup>();
  const groupDialogOpen = ref(false);
  watch(requestScope, () => {
    groupDialogOpen.value = false;
    terminalMemberId.value = undefined;
  });
  watch(
    () => [terminalMemberId.value, terminalMember.value, Boolean(snapshot.value)] as const,
    ([memberId, member, hasSnapshot]) => {
      if (memberId && hasSnapshot && !member) {
        terminalMemberId.value = undefined;
      }
    },
  );
  const editingChannel = ref<Channel>();
  const deleteTarget = ref<ResourceDeleteTarget>();
  const groupRemovalPartial = ref<GroupRemovalPartial>();
  const saving = ref(false);
  const clearTarget = ref<Channel>();
  const clearing = ref(false);
  const {
    target: archiveTarget,
    busy: archiving,
    error: archiveError,
    partialResult: archivePartial,
    open: openArchive,
    close: closeArchive,
    confirm: confirmArchive,
  } = useChannelArchive(
    () => currentRoomId.value,
    () => currentChannelId.value,
    () => saving.value || sending.value || clearing.value,
  );
  const clearError = ref<MessageDescriptor | null>(null);
  const setupError = ref<MessageDescriptor | null>(null);
  const newMemberSessionId = ref<string>();
  const newMemberGroupId = ref<string>();
  const newGroupParentId = ref<string | null>(null);
  const selectedDirectoryId = computed(() =>
    typeof selectedGroupId.value === "string" ? selectedGroupId.value : undefined,
  );
  const deleteGroupHasContents = computed(() => {
    if (deleteTarget.value?.kind !== "group") {
      return false;
    }
    const groupId = deleteTarget.value.node.id;
    return (
      orderedGroups.value.some((group) => group.parentGroupId === groupId) ||
      activeAgents.value.some((member) => member.groupId === groupId)
    );
  });
  const deleteLocked = ref(false);
  const memberDeleted = ref(false);
  const deleteSessionBindings = ref<SessionBinding[]>([]);
  const deleteRecoverySessionId = ref<string>();
  const sessions = ref<SessionCandidate[]>([]);
  const sessionsLoading = ref(false);
  const sessionsError = ref<MessageDescriptor | null>(null);
  let sessionsVersion = 0;
  let loadVersion = 0;
  let initializationVersion = 0;

  let stopEvents: (() => void) | undefined;
  let queryController: AbortController | undefined;
  let sessionsController: AbortController | undefined;
  let refreshController: AbortController | undefined;
  const metadataLoader = createRoomMetadataLoader(fetchRoomMetadata);

  function filters(): MessageQuery {
    return {
      keyword: keyword.value || undefined,
    };
  }

  function resetSearch(): void {
    searchText.value = "";
    keyword.value = "";
    searchOpen.value = false;
  }

  async function openSearch(): Promise<void> {
    searchOpen.value = true;
    await nextTick();
    searchForm.value?.querySelector<HTMLInputElement>("input[type='search']")?.focus();
  }

  function onSearchFocusOut(event: FocusEvent): void {
    const nextFocus = event.relatedTarget;
    if (nextFocus instanceof Node && searchForm.value?.contains(nextFocus)) {
      return;
    }
    if (!searchText.value.trim() && !keyword.value) {
      searchOpen.value = false;
    }
  }

  function closeSearch(): void {
    searchOpen.value = false;
    if (searchText.value || keyword.value) {
      const hadKeyword = Boolean(keyword.value);
      searchText.value = "";
      keyword.value = "";
      if (hadKeyword) {
        void loadLatest();
      }
    }
  }

  async function submitSearch(): Promise<void> {
    if (loading.value || refreshingSessions.value || sending.value || clearing.value) {
      return;
    }
    keyword.value = searchText.value.trim();
    if (keyword.value || isArchivedChannel.value) {
      await loadLatest();
    } else {
      await refreshRoom();
    }
  }

  function cancelQueries(): number {
    stopEvents?.();
    stopEvents = undefined;
    queryController?.abort();
    queryController = new AbortController();
    loadingOlder.value = false;
    return ++loadVersion;
  }

  async function refreshRoomChannels(roomId: string): Promise<void> {
    await channelsStore.load(roomId, true);
    if (channelsStore.archivedLoaded(roomId)) {
      void channelsStore.refreshArchived(roomId);
    }
  }

  function startEvents(scope: string, roomId: string, version: number): void {
    const current = roomsStore.snapshots[scope];
    const channelId = currentChannelId.value;
    if (isArchivedChannel.value || !current || !channelId || version !== loadVersion) {
      return;
    }
    stopEvents = subscribeRoomEvents(
      roomId,
      queueCursor.resume(current.eventId),
      async (page: RoomEventPage) => {
        if (version !== loadVersion || isArchivedChannel.value) {
          return;
        }
        if (page.resyncRequired) {
          queueCursor.reset();
          roomPanel.closeDetails();
          replyTo.value = undefined;
          messageQueue.reset();
          try {
            await refreshRoomChannels(roomId);
          } catch {
            // Keep existing channel cache when resync channel refresh fails.
          }
          if (version !== loadVersion || isArchivedChannel.value) {
            return;
          }
          await loadRoom();
          return;
        }
        const events = page.events.filter((event) => event.eventId > current.eventId);
        if (tasksChanged(events)) {
          markTasksStale();
        }
        if (!events.length) {
          queueCursor.advance(page);
          return;
        }
        const hasRoomEvent = events.some((event) => event.kind === "room");
        if (hasRoomEvent) {
          await refreshRoomChannels(roomId);
          if (version !== loadVersion || isArchivedChannel.value) {
            return;
          }
        }
        const signal = queryController?.signal;
        const retainedIds = new Set(current.messages.map((message) => message.id));
        if (detailMessage.value) {
          retainedIds.add(detailMessage.value.id);
        }
        if (replyTo.value) {
          retainedIds.add(replyTo.value.id);
        }
        const { state, messages } = await loadRoomEventUpdates(
          roomId,
          channelId,
          events,
          filters(),
          retainedIds,
          signal,
          {
            metadataEventId: roomsStore.metadataVersion(roomId, channelId),
            activityEventId: roomsStore.activityVersion(roomId, channelId),
            fetchMetadata: (targetRoomId, eventSignal, targetChannelId) =>
              loadChannelMetadata(targetRoomId, targetChannelId, eventSignal, false, hasRoomEvent),
          },
        );
        if (version !== loadVersion) {
          return;
        }
        if (state) {
          if ("room" in state) {
            roomsStore.syncMetadata(state, channelId);
          } else {
            roomsStore.syncActivity(roomId, state, channelId);
          }
        }
        queueCursor.advance(page);
        if (clearUnavailableFilters()) {
          await loadRoom();
          return;
        }
        const wasAtEnd = timeline.value?.isAtEnd();
        const previousLast = current.messages.at(-1);
        const previousSeq = previousLast?.seq ?? 0;
        roomsStore.applyMessages(roomId, messages, filters(), channelId);
        roomPanel.syncMessages(messages);
        const updatedReply = messages.find((message) => message.id === replyTo.value?.id);
        if (updatedReply) {
          replyTo.value = updatedReply;
        }
        current.eventId = page.nextEventId;
        const newest = current.messages.at(-1);
        if (newest && newest.seq > previousSeq) {
          const speechPlan = planIncomingSpeech(
            current.messages,
            previousSeq,
            (senderId) => current.members.find((member) => member.id === senderId)?.kind,
          );
          if (speechPlan.stopCurrent) {
            speech.stopSpeech();
          }
          if (
            speechPlan.enqueueMessages.length > 0 &&
            speech.autoReadEnabled.value &&
            active.value &&
            activeMainTab.value === "chat" &&
            !isArchivedChannel.value &&
            (typeof document === "undefined" || document.visibilityState === "visible")
          ) {
            for (const item of speechPlan.enqueueMessages) {
              speech.enqueueMessageSpeech(item.id, item.content, locale.value);
            }
          }
          if (activeMainTab.value !== "tasks") {
            roomPanel.followLatestMessage(newest, previousLast?.id);
          }
          if (wasAtEnd) {
            await nextTick();
            if (version === loadVersion) {
              timeline.value?.scrollToEnd();
            }
          }
        }
      },
      undefined,
      channelId,
    );
  }

  function clearUnavailableFilters(): boolean {
    let changed = false;
    const target = detailTarget.value;
    if (
      target?.kind === "member" &&
      !activeMembers.value.some((member) => member.id === target.id)
    ) {
      roomPanel.closeDetails();
    }
    if (
      target?.kind === "group" &&
      target.id !== null &&
      !(snapshot.value?.groups ?? []).some((group) => group.id === target.id)
    ) {
      roomPanel.closeDetails();
    }
    if (
      selectedMemberId.value &&
      !activeMembers.value.some((member) => member.id === selectedMemberId.value)
    ) {
      selectedMemberId.value = undefined;
      changed = true;
    }
    return changed;
  }

  async function loadRoom(
    options: { beforeSeq?: number; preservePosition?: boolean; initial?: boolean } = {},
  ): Promise<boolean> {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    if (!roomId || !channelId || !active.value) {
      return false;
    }
    const scope = roomsStore.snapshotKey(roomId, channelId);
    const query = filters();
    const queryKey = messageQueryKey(roomId, channelId, query);
    const previous =
      options.beforeSeq === undefined && options.preservePosition !== false && messagesCurrent.value
        ? snapshot.value
        : undefined;
    const endSeq = previous?.messages.at(-1)?.seq;
    const beforeSeq =
      options.beforeSeq ??
      (endSeq !== undefined && timeline.value?.isAtEnd() === false ? endSeq + 1 : undefined);
    const version = cancelQueries();
    loading.value = true;
    loadError.value = null;
    try {
      const result = await fetchRoom(
        roomId,
        { ...query, beforeSeq },
        queryController?.signal,
        channelId,
      );
      if (version !== loadVersion) {
        return false;
      }
      const position = previous ? timeline.value?.capturePosition() : undefined;
      roomsStore.sync(previous ? mergeRefreshedSnapshot(previous, result) : result, channelId);
      if (!options.initial) {
        markTasksStale();
      }
      loadedQueryKey.value = queryKey;
      roomPanel.syncMessages(result.messages);
      if (position) {
        await nextTick();
        if (version !== loadVersion) {
          return false;
        }
        timeline.value?.restorePosition(position);
      }
      if (clearUnavailableFilters()) {
        return await loadRoom();
      }
      await refreshDetailMessage(roomId, version);
      await refreshReplyTo(roomId, version);
      if (version !== loadVersion) {
        return false;
      }
      startEvents(scope, roomId, version);
      return true;
    } catch (caught) {
      if (version === loadVersion) {
        loadError.value = describeApiError(caught, "errors.messageLoad");
        toasts.error(loadError.value);
      }
      return false;
    } finally {
      if (version === loadVersion) {
        loading.value = false;
      }
    }
  }

  async function refreshDetailMessage(roomId: string, version: number): Promise<void> {
    const target = detailTarget.value;
    const channelId = currentChannelId.value;
    if (target?.kind !== "message" || !channelId) {
      return;
    }
    const selected = target.message;
    try {
      const message = await fetchRoomMessage(
        roomId,
        selected.id,
        queryController?.signal,
        channelId,
      );
      if (version === loadVersion) {
        roomPanel.syncMessages([message]);
      }
    } catch (caught) {
      if (version === loadVersion) {
        toasts.error(describeApiError(caught, "errors.detailLoad"));
      }
    }
  }

  async function refreshReplyTo(roomId: string, version: number): Promise<void> {
    const scope = requestScope.value;
    const channelId = currentChannelId.value;
    const draft = scope ? drafts.value[scope] : undefined;
    const messageId = draft?.replyToMessageId;
    if (!messageId || !channelId) {
      return;
    }
    const current = () =>
      version === loadVersion &&
      currentRoomId.value === roomId &&
      scope !== undefined &&
      drafts.value[scope]?.replyToMessageId === messageId;
    try {
      const message =
        visibleMessages.value.find((message) => message.id === messageId) ??
        (await fetchRoomMessage(roomId, messageId, queryController?.signal, channelId));
      if (current()) {
        replyTo.value = message;
      }
    } catch (caught) {
      if (!current()) {
        return;
      }
      if (caught instanceof ApiClientError && caught.status === 404) {
        cancelReply();
      }
      toasts.error(describeApiError(caught, "errors.detailLoad"));
    }
  }

  async function loadLatest(): Promise<void> {
    if (!(await loadRoom({ preservePosition: false }))) {
      return;
    }
    await nextTick();
    timeline.value?.scrollToEnd();
  }

  async function loadOlder(): Promise<void> {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const beforeSeq = snapshot.value?.nextBeforeSeq;
    if (!roomId || !channelId || !beforeSeq || loadingOlder.value || loading.value) {
      return;
    }
    const scope = roomsStore.snapshotKey(roomId, channelId);
    const version = cancelQueries();
    loadingOlder.value = true;
    try {
      const page = await fetchRoomMessages(
        roomId,
        { ...filters(), beforeSeq },
        queryController?.signal,
        channelId,
      );
      if (version !== loadVersion) {
        return;
      }
      timeline.value?.rememberScroll();
      roomsStore.prependPage(roomId, page, channelId);
      await nextTick();
      timeline.value?.restoreScroll();
    } catch (caught) {
      if (version === loadVersion) {
        toasts.error(describeApiError(caught, "errors.historyLoad"));
      }
    } finally {
      if (version === loadVersion) {
        loadingOlder.value = false;
        startEvents(scope, roomId, version);
      }
    }
  }

  async function resolveRoomIdForChannel(channelId: string): Promise<string | undefined> {
    if (currentRoomId.value && channelsStore.resolveChannelId(currentRoomId.value, channelId)) {
      return currentRoomId.value;
    }
    for (const room of roomsStore.rooms) {
      if (channelsStore.resolveChannelId(room.id, channelId)) {
        return room.id;
      }
    }
    const found = await fetchChannel("", channelId);
    return found.roomId;
  }

  async function openDirectChannel(channelId: string): Promise<void> {
    const version = ++initializationVersion;
    loading.value = true;
    loadError.value = null;
    try {
      const roomId = await resolveRoomIdForChannel(channelId);
      if (!active.value || version !== initializationVersion) {
        return;
      }
      if (!roomId) {
        loadError.value = { key: "errors.channel_not_found" };
        loading.value = false;
        return;
      }
      await openRoom(roomId, channelId);
    } catch (caught) {
      if (!active.value || version !== initializationVersion) {
        return;
      }
      loadError.value = describeApiError(caught, "errors.channelLoad");
      toasts.error(loadError.value);
      loading.value = false;
    }
  }

  async function initialize(): Promise<void> {
    const version = ++initializationVersion;
    loading.value = true;
    loadError.value = null;
    try {
      await roomsStore.load();
      if (!active.value || version !== initializationVersion) {
        return;
      }
      if (props.roomId) {
        await openRoom(props.roomId, props.channelId);
      } else if (props.channelId) {
        await openDirectChannel(props.channelId);
      } else if (roomsStore.rooms.length) {
        const targetRoomId = roomsStore.entryRoomId();
        if (targetRoomId) {
          await router.replace({
            name: "room-entry",
            params: { roomId: targetRoomId },
            query: currentRoute.query,
          });
        } else {
          loading.value = false;
        }
      } else {
        loading.value = false;
      }
    } catch (caught) {
      if (!active.value || version !== initializationVersion) {
        return;
      }
      loadError.value = describeApiError(caught, "errors.roomLoad");
      toasts.error(loadError.value);
      loading.value = false;
    }
  }

  async function openRoom(roomId: string, requestedChannelId?: string): Promise<void> {
    initializationVersion++;
    const version = cancelQueries();
    loading.value = true;
    loadError.value = null;
    resetSearch();
    const nextMainTab = resolveRoomMainTab(mainTabStorage.load(roomId), mobile.value);
    withoutMainTabPersist(() => {
      roomPanel.reset(nextMainTab);
    });
    currentRoomId.value = roomId;
    currentChannelId.value = undefined;
    roomsStore.rememberRoom(roomId);
    channelCreateOpen.value = false;
    const hadCachedChannels = Boolean(channelsStore.loadedRooms[roomCacheKey(roomId, "channels")]);
    try {
      await refreshRoomChannels(roomId);
    } catch {
      if (version !== loadVersion || !active.value) {
        return;
      }
      if (!hadCachedChannels) {
        loadError.value = channelsStore.errors[roomCacheKey(roomId, "channels")] ?? {
          key: "errors.channelLoad",
        };
        toasts.error(loadError.value);
        loading.value = false;
        return;
      }
    }
    if (version !== loadVersion || !active.value) {
      return;
    }
    let channelId = requestedChannelId
      ? channelsStore.resolveChannelId(roomId, requestedChannelId)
      : channelsStore.entryChannelId(roomId);
    if (!channelId && requestedChannelId) {
      try {
        const lookedUp = await channelsStore.lookup(roomId, requestedChannelId);
        if (version !== loadVersion || !active.value) {
          return;
        }
        if (lookedUp.roomId === roomId) {
          channelId = lookedUp.id;
        }
      } catch {
        // Fall through to channel_not_found state.
      }
    }
    if (!channelId) {
      loadError.value = { key: "errors.channel_not_found" };
      loading.value = false;
      return;
    }
    const route = channelRoute(roomId, channelId);
    if (requestedChannelId !== route.params.channelId) {
      void router.replace(route);
    }
    await openChannel(roomId, channelId);
  }

  function channelRoute(_roomId: string, channelId: string) {
    return {
      name: "channel",
      params: { channelId },
    };
  }

  async function openChannel(
    roomId: string,
    channelId: string,
    showDetails = false,
  ): Promise<void> {
    resetSearch();
    currentChannelId.value = channelId;
    queueCursor.reset();
    channelsStore.remember(roomId, channelId);
    channelsStore.retainArchived(roomId, channelId);
    cancelQueries();
    const scope = roomsStore.snapshotKey(roomId, channelId);
    loadedQueryKey.value = undefined;
    delete roomsStore.snapshots[scope];
    setupMode.value = undefined;
    editingMember.value = undefined;
    editingChannel.value = undefined;
    deleteTarget.value = undefined;
    clearTarget.value = undefined;
    clearError.value = null;
    sessionsVersion++;
    sessionsController?.abort();
    sessions.value = [];
    sessionsLoading.value = false;
    sessionsError.value = null;
    roomPanel.changeChannel();
    if (showDetails || isArchivedChannel.value) {
      roomPanel.selectChannel(channelId);
    }
    messageQueue.reset();
    replyTo.value = undefined;
    openDraft(scope);
    if (!(await loadRoom({ initial: true }))) {
      return;
    }
    await nextTick();
    if (currentRoomId.value === roomId && currentChannelId.value === channelId) {
      timeline.value?.scrollToEnd();
    }
  }

  async function retry(): Promise<void> {
    if (preferencesStore.error) {
      void preferencesStore.load();
    }
    if (currentRoomId.value && !currentChannelId.value) {
      await openRoom(currentRoomId.value, props.channelId);
    } else if (currentRoomId.value) {
      await loadRoom();
    } else {
      await initialize();
    }
  }

  async function onRestored(channel: Channel): Promise<void> {
    restoreTarget.value = undefined;
    toasts.success({ key: "notice.channelRestored" });
    if (channel.id !== currentChannelId.value || channel.roomId !== currentRoomId.value) {
      return;
    }
    if (snapshot.value) {
      snapshot.value.status = "active";
      snapshot.value.archivedAt = null;
    }
    channelsStore.remember(channel.roomId, channel.id);
    await loadRoom();
  }

  function openChannelCreate(): void {
    if (!currentChannelId.value) {
      return;
    }
    channelCreateOpen.value = true;
  }

  async function selectChannel(channelId: string): Promise<void> {
    const roomId = currentRoomId.value;
    if (!roomId) {
      return;
    }
    if (channelId === currentChannelId.value) {
      roomPanel.selectChannel(channelId);
      return;
    }
    await openChannel(roomId, channelId, true);
    if (currentRoomId.value === roomId && currentChannelId.value === channelId) {
      await router.push(channelRoute(roomId, channelId));
    }
  }

  async function selectChannelFromMobile(channelId: string): Promise<void> {
    await selectChannel(channelId);
    activeMainTab.value = "chat";
  }

  async function openCreatedChannel(channelId: string): Promise<void> {
    channelCreateOpen.value = false;
    toasts.success({ key: "notice.channelCreated" });
    if (!currentRoomId.value) {
      return;
    }
    await selectChannel(channelId);
    activeMainTab.value = createdChannelMainTab(activeMainTab.value, mobile.value);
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

  function selectMemberFromMobile(memberId: string): void {
    void selectMember(memberId);
  }

  async function messageMemberFromMobile(member: Member): Promise<void> {
    roomPanel.selectMember(member.id);
    await composerFocus.focusInChat({ kind: "member", id: member.id });
  }

  function viewMemberDetails(member: Member): void {
    roomPanel.inspectMember(member.id);
    roomPanel.openDrawer();
  }

  function selectTimelineMember(memberId: string): void {
    composer.value?.selectOnlyMember(memberId, { expandIfCollapsed: true });
    if (activeMembers.value.some((member) => member.id === memberId)) {
      roomPanel.inspectMember(memberId);
    }
  }

  function selectDetailsMember(memberId: string): void {
    composer.value?.selectOnlyMember(memberId);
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

  function selectGroupFromMobile(group: MemberGroup | null): void {
    void selectGroup(group);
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

  function selectTask(taskId: string): void {
    roomPanel.selectTask(taskId);
    roomPanel.openDrawer();
  }

  function openTaskDialog(dialog: TaskDialog): void {
    if (!isArchivedChannel.value && taskChannelId.value && !taskSaving.value) {
      taskWriteError.value = undefined;
      taskDialog.value = dialog;
    }
  }

  function closeTaskDialog(): void {
    if (!taskSaving.value) {
      taskDialog.value = undefined;
      taskWriteError.value = undefined;
    }
  }

  function addSubtask(parentTaskId: string): void {
    openTaskDialog({ kind: "create", parentTaskId });
  }

  function editTask(task: Task): void {
    openTaskDialog({ kind: "edit", task });
  }

  function confirmTaskDelete(task: Task): void {
    openTaskDialog({ kind: "delete", task });
  }

  async function changeTaskStatus(taskId: string, status: TaskStatus): Promise<void> {
    if (isArchivedChannel.value) {
      return;
    }
    if (
      !(await mutateTasks((channelId) => updateTask(channelId, taskId, { status }))) &&
      taskWriteError.value
    ) {
      toasts.error(taskWriteError.value);
    }
  }

  async function saveTask(operation: (channelId: string) => Promise<unknown>): Promise<void> {
    if (isArchivedChannel.value) {
      return;
    }
    if (await mutateTasks(operation)) {
      closeTaskDialog();
    }
  }

  async function confirmTaskRemoval(): Promise<void> {
    const dialog = taskDialog.value;
    if (dialog?.kind === "delete") {
      await saveTask((channelId) => deleteTask(channelId, dialog.task.id));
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
      resetSearch();
      if (!(await loadRoom({ beforeSeq: seq + 1 })) || channelId !== currentChannelId.value) {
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
      clearing.value ||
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
      await loadRoom({ preservePosition: false });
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

  const newSessionStorage = createNewSessionSelectionStorage();
  const setupRuntime = ref<AgentRuntime>(newSessionStorage.load().runtime ?? "codex");

  function openMemberSetup(groupId?: string): void {
    setupError.value = null;
    editingMember.value = undefined;
    deleteTarget.value = undefined;
    newMemberGroupId.value = groupId;
    const initialRuntime = newSessionStorage.load().runtime ?? "codex";
    setupRuntime.value = initialRuntime;
    setupMode.value = "member";
    newMemberSessionId.value = undefined;
    void loadSessions(initialRuntime);
  }

  async function loadSessions(runtime: AgentRuntime = setupRuntime.value): Promise<void> {
    if (!currentRoomId.value || !currentChannelId.value || !active.value) {
      return;
    }
    setupRuntime.value = runtime;
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const version = ++sessionsVersion;
    sessionsController?.abort();
    sessionsController = new AbortController();
    sessionsLoading.value = true;
    sessionsError.value = null;
    try {
      const result = await fetchRoomSessions(roomId, sessionsController.signal, channelId, runtime);
      if (version === sessionsVersion) {
        sessions.value = result;
      }
    } catch (caught) {
      if (version === sessionsVersion) {
        sessions.value = [];
        sessionsError.value = describeApiError(caught, "errors.sessionLoad");
      }
    } finally {
      if (version === sessionsVersion) {
        sessionsLoading.value = false;
      }
    }
  }

  async function refreshRoom(): Promise<void> {
    if (
      !currentRoomId.value ||
      !currentChannelId.value ||
      refreshingSessions.value ||
      sending.value ||
      clearing.value
    ) {
      return;
    }
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const version = initializationVersion;
    refreshController = new AbortController();
    refreshingSessions.value = true;
    try {
      const runtimes = Array.from(
        new Set<AgentRuntime>(
          (snapshot.value?.sessions ?? []).map((session) => session.runtime ?? "codex"),
        ),
      );
      if (!runtimes.length) {
        runtimes.push("codex");
      }
      await Promise.all([
        ...runtimes.map((runtime) =>
          fetchRoomSessions(roomId, refreshController!.signal, channelId, runtime),
        ),
        refreshRoomChannels(roomId).catch(() => undefined),
      ]);
    } catch (caught) {
      if (active.value && version === initializationVersion) {
        toasts.error(describeApiError(caught, "errors.sessionRefresh"));
      }
    } finally {
      if (version === initializationVersion) {
        refreshingSessions.value = false;
      }
    }
    if (
      !active.value ||
      version !== initializationVersion ||
      roomId !== currentRoomId.value ||
      channelId !== currentChannelId.value ||
      !(await loadRoom())
    ) {
      return;
    }
    sessionModelsStore.refreshChannel(roomId, channelId);
  }

  function editChannel(channel: Channel): void {
    if (channel.isDefault) {
      return;
    }
    setupError.value = null;
    editingChannel.value = channel;
  }

  async function archiveChannel({ name, closeSession }: ChannelArchiveConfirm): Promise<void> {
    const target = archiveTarget.value;
    const archived = await confirmArchive(name, closeSession);
    if (archived) {
      toasts.success({ key: "notice.channelArchived" });
    }
    const current = currentChannel.value;
    if (
      !target ||
      current?.id !== target.id ||
      current.roomId !== target.roomId ||
      current.status !== "archived" ||
      (!archived && archivePartial.value?.channelId !== target.id)
    ) {
      return;
    }
    if (snapshot.value) {
      snapshot.value.status = current.status;
      snapshot.value.archivedAt = current.archivedAt ?? null;
    }
    channelsStore.retainArchived(current.roomId, current.id);
    await loadRoom();
  }

  async function saveChannel(channelId: string, request: UpdateChannel): Promise<void> {
    if (!currentRoomId.value || channelsStore.channel(currentRoomId.value, channelId)?.isDefault) {
      return;
    }
    const roomId = currentRoomId.value;
    await saveSetup(async () => {
      await channelsStore.update(roomId, channelId, request);
    }, "notice.channelSaved");
  }

  function editMember(member: Member): void {
    setupError.value = null;
    deleteTarget.value = undefined;
    editingMember.value = member;
    setupMode.value = undefined;
  }

  function openMemberTerminal(member: Member): void {
    if (!canOpenMemberTerminal(member)) {
      return;
    }
    terminalMemberId.value = member.id;
  }

  function closeMemberTerminal(): void {
    terminalMemberId.value = undefined;
  }

  async function messageTerminalMember(member: Member): Promise<void> {
    closeMemberTerminal();
    await composerFocus.focusInChat({ kind: "member", id: member.id });
  }

  function openMemberGroup(group?: MemberGroup, parentGroupId: string | null = null): void {
    if (saving.value) {
      return;
    }
    setupError.value = null;
    editingGroup.value = group;
    newGroupParentId.value = group ? null : parentGroupId;
    groupDialogOpen.value = true;
  }

  async function saveMemberGroup(
    groupId: string | undefined,
    request: SaveMemberGroup,
  ): Promise<void> {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const scope = requestScope.value;
    if (!groupDialogOpen.value || saving.value || !roomId || !channelId || !scope) {
      return;
    }
    await saveSetup(async () => {
      const mutation = metadataLoader.beginMutation(roomId, channelId);
      const savedGroup = await saveRoomMemberGroup(roomId, channelId, request, groupId);
      if (scope === requestScope.value) {
        groupDialogOpen.value = false;
      }
      try {
        applyResourceChange(
          await metadataLoader.loadPostMutation(roomId, channelId, mutation),
          channelId,
        );
      } catch (caught) {
        toasts.error(describeApiError(caught, "errors.roomLoad"));
        return;
      }
      if (groupId === undefined) {
        await nextTick();
        if (scope === requestScope.value) {
          const group = snapshot.value?.groups?.find((candidate) => candidate.id === savedGroup.id);
          if (group) {
            await selectGroup(group);
          }
        }
      }
    }, "groups.saved");
  }

  async function moveMemberToGroup(memberId: string, groupId: string | null): Promise<void> {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const member = snapshot.value?.members.find((candidate) => candidate.id === memberId);
    if (
      !roomId ||
      !channelId ||
      !requestScope.value ||
      sending.value ||
      clearing.value ||
      !member ||
      member.kind !== "agent" ||
      member.deletedAt ||
      (member.groupId ?? null) === groupId
    ) {
      return;
    }
    await saveSetup(async () => {
      try {
        const result = await updateRoomMember(roomId, memberId, { groupId }, channelId);
        applyResourceChange(result.metadata, channelId);
      } catch (caught) {
        await refreshMemberTreeMetadata(roomId, channelId);
        throw caught;
      }
    }, "notice.memberSaved");
  }

  async function moveGroupToParent(groupId: string, parentGroupId: string | null): Promise<void> {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const group = snapshot.value?.groups?.find((candidate) => candidate.id === groupId);
    if (
      !roomId ||
      !channelId ||
      !requestScope.value ||
      sending.value ||
      clearing.value ||
      !group ||
      group.parentGroupId === parentGroupId
    ) {
      return;
    }
    await saveSetup(async () => {
      const mutation = metadataLoader.beginMutation(roomId, channelId);
      try {
        await updateRoomMemberGroup(roomId, channelId, groupId, { parentGroupId });
      } catch (caught) {
        await refreshMemberTreeMetadata(roomId, channelId);
        throw caught;
      }
      if (!(await refreshMemberTreeMetadata(roomId, channelId, mutation))) {
        toasts.error({ key: "groups.moveRefreshFailed" });
      }
    }, "groups.saved");
  }

  async function refreshMemberTreeMetadata(
    roomId: string,
    channelId: string,
    mutation?: MetadataMutationToken,
  ): Promise<boolean> {
    try {
      const metadata = mutation
        ? await metadataLoader.loadPostMutation(roomId, channelId, mutation)
        : await loadChannelMetadata(roomId, channelId, undefined, true);
      applyResourceChange(metadata, channelId);
      return true;
    } catch {
      return false;
    }
  }

  function openDelete(target: ResourceDeleteTarget): void {
    if (target.kind === "channel" && target.node.isDefault) {
      return;
    }
    setupMode.value = undefined;
    editingMember.value = undefined;
    setupError.value = null;
    deleteLocked.value = false;
    groupRemovalPartial.value = undefined;
    memberDeleted.value = false;
    deleteSessionBindings.value = [];
    deleteRecoverySessionId.value = undefined;
    deleteTarget.value = target;
  }

  function openClear(channel: Channel | undefined = currentChannel.value): void {
    if (
      !channel ||
      channel.status === "archived" ||
      clearing.value ||
      saving.value ||
      sending.value
    ) {
      return;
    }
    clearError.value = null;
    clearTarget.value = channel;
  }

  async function clearSelectedChannel(): Promise<void> {
    const roomId = currentRoomId.value;
    const target = clearTarget.value;
    if (!roomId || !target || target.roomId !== roomId || saving.value || sending.value) {
      return;
    }
    const targetChannelId = target.id;
    const isCurrent = targetChannelId === currentChannelId.value;
    clearing.value = true;
    saving.value = true;
    clearError.value = null;
    const version = isCurrent ? cancelQueries() : loadVersion;
    if (isCurrent) {
      messageQueue.cancel();
    }
    try {
      const result = await roomsStore.clear(roomId, targetChannelId);
      toasts.success({
        key: "notice.cleared",
        params: { messages: result.removedMessages, members: result.removedMembers },
      });
      if (currentRoomId.value !== roomId) {
        return;
      }
      clearTarget.value = undefined;
      if (!isCurrent || currentChannelId.value !== targetChannelId) {
        return;
      }
      withoutMainTabPersist(() => {
        roomPanel.reset(activeMainTab.value);
      });
      queueCursor.reset();
      messageQueue.reset();
      cancelReply();
      resetSearch();
      await loadLatest();
    } catch (caught) {
      const message = describeApiError(caught, "errors.clear");
      if (currentRoomId.value === roomId && clearTarget.value?.id === targetChannelId) {
        clearError.value = message;
        if (isCurrent && currentChannelId.value === targetChannelId) {
          startEvents(roomsStore.snapshotKey(roomId, targetChannelId), roomId, version);
          void messageQueue.refresh();
        }
      }
      toasts.error(message);
    } finally {
      clearing.value = false;
      saving.value = false;
    }
  }

  async function saveSetup(action: () => Promise<void>, successMessage: string): Promise<void> {
    if (saving.value) {
      return;
    }
    saving.value = true;
    setupError.value = null;
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    try {
      await action();
      toasts.success({ key: successMessage });
      if (roomId === currentRoomId.value && channelId === currentChannelId.value) {
        setupMode.value = undefined;
        editingMember.value = undefined;
        editingChannel.value = undefined;
      }
    } catch (caught) {
      const message = describeApiError(caught, "errors.save");
      if (roomId === currentRoomId.value && channelId === currentChannelId.value) {
        setupError.value = message;
      }
      toasts.error(message);
    } finally {
      saving.value = false;
    }
  }

  function loadChannelMetadata(
    roomId: string,
    channelId: string,
    signal?: AbortSignal,
    forceNew = false,
    fromRoomEvent = false,
  ): Promise<RoomMetadata> {
    return metadataLoader.load(roomId, channelId, { signal, forceNew, fromRoomEvent });
  }

  function applyResourceChange(metadata: RoomMetadata, channelId: string): void {
    roomsStore.syncMetadata(metadata, channelId);
    activity.wake();
    if (
      metadata.room.id === currentRoomId.value &&
      channelId === currentChannelId.value &&
      clearUnavailableFilters()
    ) {
      void loadRoom();
    }
  }

  async function saveNewMember(request: NewMember): Promise<void> {
    if (!currentRoomId.value || !currentChannelId.value) {
      return;
    }
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const version = initializationVersion;
    const current = () =>
      version === initializationVersion &&
      roomId === currentRoomId.value &&
      channelId === currentChannelId.value;
    if (saving.value) {
      return;
    }
    const memberListWasEmpty = activeAgents.value.length === 0;
    saving.value = true;
    setupError.value = null;
    const submitted =
      request.session.kind === "new" && newMemberSessionId.value
        ? {
            ...request,
            session: {
              kind: "existing" as const,
              id: newMemberSessionId.value,
              runtime: request.session.runtime,
            },
          }
        : request;
    try {
      const added = await addRoomMember(roomId, submitted, channelId);
      applyResourceChange(added.metadata, channelId);
      toasts.success({ key: "notice.memberAdded" });
      await nextTick();
      if (current()) {
        setupMode.value = undefined;
        if (
          memberListWasEmpty &&
          activeAgents.value.length === 1 &&
          activeAgents.value[0]?.id === added.id &&
          !selectedMemberId.value
        ) {
          await selectMember(added.id);
        }
      }
    } catch (caught) {
      if (
        current() &&
        request.session.kind === "new" &&
        caught instanceof ApiClientError &&
        caught.code === "member_add_failed" &&
        caught.sessionId
      ) {
        newMemberSessionId.value = caught.sessionId;
      }
      const message = describeApiError(caught, "errors.memberAddFailed");
      if (current()) {
        setupError.value = message;
      } else {
        toasts.error(message);
      }
    } finally {
      saving.value = false;
    }
  }

  async function saveMember(memberId: string, request: UpdateMember): Promise<void> {
    if (!currentRoomId.value || !currentChannelId.value) {
      return;
    }
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const targetChannelId = request.targetChannelId?.trim() || undefined;
    const isMigrating = Boolean(targetChannelId && targetChannelId !== channelId);

    if (!isMigrating) {
      await saveSetup(async () => {
        try {
          const result = await updateRoomMember(roomId, memberId, request, channelId);
          applyResourceChange(result.metadata, channelId);
        } catch (caught) {
          if (caught instanceof ApiClientError && caught.code === "member_update_partial") {
            await refreshMemberTreeMetadata(roomId, channelId);
            const updated = snapshot.value?.members.find((candidate) => candidate.id === memberId);
            if (updated && editingMember.value?.id === memberId) {
              editingMember.value = updated;
            }
          }
          throw caught;
        }
      }, "notice.memberSaved");
      return;
    }

    if (saving.value || !targetChannelId) {
      return;
    }
    saving.value = true;
    setupError.value = null;
    const targetChannel = orderedActiveChannels.value.find(
      (channel) => channel.id === targetChannelId,
    );
    const targetChannelName = targetChannel
      ? targetChannel.isDefault
        ? t("channel.default")
        : targetChannel.name
      : targetChannelId;
    const goToTargetChannel = {
      label: { key: "notice.goToChannel" },
      onClick: () => {
        if (currentRoomId.value === roomId) {
          void selectChannel(targetChannelId);
        } else {
          void router.push(channelRoute(roomId, targetChannelId));
        }
      },
    };
    const closeMigratedMemberUi = () => {
      if (roomId === currentRoomId.value && channelId === currentChannelId.value) {
        if (editingMember.value?.id === memberId) {
          editingMember.value = undefined;
        }
        if (terminalMemberId.value === memberId) {
          closeMemberTerminal();
        }
      }
    };

    try {
      const result = await updateRoomMember(roomId, memberId, request, channelId);
      applyResourceChange(result.metadata, channelId);
      closeMigratedMemberUi();
      toasts.success(
        { key: "notice.memberMigrated", params: { channel: targetChannelName } },
        { action: goToTargetChannel },
      );
    } catch (caught) {
      if (caught instanceof ApiClientError && caught.code === "member_update_partial") {
        await refreshMemberTreeMetadata(roomId, channelId);
        closeMigratedMemberUi();
        toasts.error(
          {
            key: "notice.memberMigratedSessionRenameFailed",
            params: { channel: targetChannelName },
            requestId: caught.requestId,
          },
          { action: goToTargetChannel },
        );
        return;
      }
      const message =
        caught instanceof ApiClientError && caught.code === "member_name_conflict"
          ? { key: "errors.memberMigrateNameConflict", requestId: caught.requestId }
          : caught instanceof ApiClientError && caught.code === "member_session_conflict"
            ? { key: "errors.memberMigrateSessionConflict", requestId: caught.requestId }
            : describeApiError(caught, "errors.save");
      if (roomId === currentRoomId.value && channelId === currentChannelId.value) {
        setupError.value = message;
      }
      toasts.error(message);
    } finally {
      saving.value = false;
    }
  }

  async function deleteNode({ closeSession }: DeleteOptions): Promise<void> {
    if (
      saving.value ||
      deleteLocked.value ||
      sending.value ||
      clearing.value ||
      !currentRoomId.value ||
      !currentChannelId.value ||
      !deleteTarget.value
    ) {
      return;
    }
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    const target = deleteTarget.value;
    const current = () =>
      deleteTarget.value === target &&
      roomId === currentRoomId.value &&
      channelId === currentChannelId.value;
    if (target.kind === "channel" && target.node.isDefault) {
      return;
    }
    saving.value = true;
    setupError.value = null;
    deleteSessionBindings.value = [];
    deleteRecoverySessionId.value = undefined;
    try {
      if (target.kind === "channel") {
        await channelsStore.remove(roomId, target.node.id);
        delete roomsStore.snapshots[roomsStore.snapshotKey(roomId, target.node.id)];
        if (currentRoomId.value === roomId) {
          deleteTarget.value = undefined;
          if (currentChannelId.value === target.node.id) {
            await router.replace({ name: "room-entry", params: { roomId } });
          } else if (
            detailTarget.value?.kind === "channel" &&
            detailTarget.value.id === target.node.id
          ) {
            roomPanel.closeDetails();
          }
        }
        toasts.success({ key: "notice.channelDeleted" });
        return;
      }
      if (target.kind === "group") {
        const mutation = metadataLoader.beginMutation(roomId, channelId);
        await deleteRoomMemberGroup(roomId, channelId, target.node.id);
        if (current()) {
          deleteTarget.value = undefined;
          groupDialogOpen.value = false;
          if (detailTarget.value?.kind === "group" && detailTarget.value.id === target.node.id) {
            roomPanel.closeDetails();
          }
        }
        toasts.success({ key: "groups.deleted" });
        const metadata = await metadataLoader.loadPostMutation(roomId, channelId, mutation);
        applyResourceChange(metadata, channelId);
        return;
      }
      const sessionId = target.kind === "member" ? target.node.sessionId : null;
      const result = await removeRoomMember(
        roomId,
        target.node.id,
        { closeSession, expectedSessionId: sessionId },
        channelId,
      );
      applyResourceChange(result.metadata, channelId);
      toasts.success({
        key:
          result.sessionClose?.status === "not_found"
            ? "notice.memberDeletedSessionNotFound"
            : result.sessionClose
              ? "notice.memberDeletedAndClosed"
              : "notice.memberDeleted",
      });
      if (current()) {
        deleteTarget.value = undefined;
      }
    } catch (caught) {
      if (
        target.kind === "group" &&
        caught instanceof ApiClientError &&
        caught.groupRemovalPartial?.groupId === target.node.id
      ) {
        const message = describeApiError(caught, "errors.member_group_removal_partial");
        if (current()) {
          groupRemovalPartial.value = caught.groupRemovalPartial;
          deleteLocked.value = true;
          groupDialogOpen.value = false;
          setupError.value = message;
          void loadRoom();
        } else {
          toasts.error(message);
        }
        return;
      }
      if (
        target.kind === "member" &&
        caught instanceof ApiClientError &&
        caught.outcome === "partial" &&
        caught.removedMember?.id === target.node.id
      ) {
        applyResourceChange(caught.removedMember.metadata, channelId);
        const message = describeApiError(
          caught,
          isUnknownWrite(caught) ? "errors.sessionCloseUnknown" : "errors.sessionCloseFailed",
        );
        if (current()) {
          memberDeleted.value = true;
          deleteLocked.value = true;
          deleteSessionBindings.value = caught.bindings ?? [];
          deleteRecoverySessionId.value = caught.sessionId;
          setupError.value = message;
        } else {
          toasts.success({ key: "notice.memberDeleted" });
          toasts.error(message);
        }
        return;
      }
      const unknown =
        (target.kind === "member" || target.kind === "group") && isUnknownWrite(caught);
      const message = describeApiError(
        caught,
        unknown
          ? target.kind === "group"
            ? "errors.groupDeleteUnknown"
            : "errors.memberDeleteUnknown"
          : "errors.remove",
      );
      if (current()) {
        setupError.value = message;
        deleteLocked.value = unknown;
        deleteSessionBindings.value =
          caught instanceof ApiClientError ? (caught.bindings ?? []) : [];
        if (unknown) {
          void loadRoom();
        }
      } else {
        toasts.error(message);
      }
    } finally {
      saving.value = false;
    }
  }

  async function showReference(messageId: string): Promise<void> {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    if (!roomId || !channelId) {
      return;
    }
    if (!visibleMessages.value.some((message) => message.id === messageId)) {
      const version = loadVersion;
      try {
        const message = await fetchRoomMessage(
          roomId,
          messageId,
          queryController?.signal,
          channelId,
        );
        if (version !== loadVersion) {
          return;
        }
        selectedMemberId.value = undefined;
        resetSearch();
        if (!(await loadRoom({ beforeSeq: message.seq + 1 }))) {
          return;
        }
      } catch (caught) {
        if (version === loadVersion) {
          toasts.error(describeApiError(caught, "errors.reference"));
        }
        return;
      }
    }
    selectMessage(messageId);
    await nextTick();
    timeline.value?.scrollToMessage(messageId);
  }

  function pauseReads(): void {
    initializationVersion++;
    cancelQueries();
    messageQueue.cancel();
    sessionsVersion++;
    sessionsController?.abort();
    refreshController?.abort();
    sessionsLoading.value = false;
    refreshingSessions.value = false;
    capabilities.pause();
    speech.stopSpeech();
  }

  watch([currentRoomId, currentChannelId], () => {
    speech.stopSpeech();
  });

  onDeactivated(() => {
    active.value = false;
    pauseReads();
  });
  onActivated(() => {
    if (!activatedBefore) {
      activatedBefore = true;
      return;
    }
    active.value = true;
    queueCursor.reset();
    capabilities.resume();
    if (currentRoomId.value && currentChannelId.value) {
      void loadRoom();
      if (setupMode.value === "member") {
        void loadSessions();
      }
    } else {
      void initialize();
    }
  });
  onBeforeUnmount(pauseReads);

  watch(searchText, (value) => {
    if (active.value && !value.trim() && keyword.value) {
      keyword.value = "";
      void loadLatest();
    }
  });

  watch([() => props.roomId, () => props.channelId], ([roomId, channelId]) => {
    if (!roomId && !channelId) {
      cancelQueries();
      messageQueue.reset();
      withoutMainTabPersist(() => {
        roomPanel.reset(defaultMainTabForViewport(mobile.value));
      });
      sessionsVersion++;
      currentRoomId.value = undefined;
      currentChannelId.value = undefined;
      void initialize();
      return;
    }
    if (!roomId && channelId) {
      if (
        currentRoomId.value &&
        channelsStore.loadedRooms[roomCacheKey(currentRoomId.value, "channels")] &&
        channelsStore.resolveChannelId(currentRoomId.value, channelId)
      ) {
        if (channelId !== currentChannelId.value) {
          void openChannel(currentRoomId.value, channelId);
        }
        return;
      }
      void openDirectChannel(channelId);
      return;
    }
    if (
      !roomId ||
      !channelId ||
      currentRoomId.value !== roomId ||
      !currentChannelId.value ||
      !channelsStore.loadedRooms[roomCacheKey(roomId, "channels")]
    ) {
      if (roomId) {
        void openRoom(roomId, channelId);
      }
      return;
    }
    if (!channelsStore.resolveChannelId(roomId, channelId)) {
      cancelQueries();
      messageQueue.reset();
      withoutMainTabPersist(() => {
        roomPanel.reset(defaultMainTabForViewport(mobile.value));
      });
      currentChannelId.value = undefined;
      loadError.value = { key: "errors.channel_not_found" };
      loading.value = false;
      return;
    }
    if (channelId !== currentChannelId.value) {
      void openChannel(roomId, channelId);
    }
  });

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
    void initialize();
  });

  onBeforeUnmount(() => {
    mobileQuery.removeEventListener("change", syncMobileViewport);
  });

  useBackHandler(
    () => active.value && activeMainTab.value === "chat" && searchExpanded.value,
    () => closeSearch(),
  );
  useBackHandler(
    () =>
      active.value &&
      Boolean(terminalMember.value && currentRoomId.value && currentChannelId.value),
    () => closeMemberTerminal(),
  );

  watch(currentChannelId, () => {
    restoreTarget.value = undefined;
  });
  watch(isArchivedChannel, (archived) => {
    if (!archived) {
      return;
    }
    stopEvents?.();
    stopEvents = undefined;
    queueCursor.reset();
    messageQueue.reset();
    taskDialog.value = undefined;
    editingChannel.value = undefined;
    editingMember.value = undefined;
    setupMode.value = undefined;
    groupDialogOpen.value = false;
    terminalMemberId.value = undefined;
    if (clearTarget.value?.id === currentChannelId.value) {
      clearTarget.value = undefined;
    }
    if (deleteTarget.value?.kind !== "channel") {
      deleteTarget.value = undefined;
    }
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
</style>
