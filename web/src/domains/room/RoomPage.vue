<template>
  <RoomLoadingSkeleton v-if="!hasRoomContext && dataSync.loading.value" :visible="true" />
  <div v-else-if="!hasRoomContext" class="room-initial-state">
    <template v-if="dataSync.loadError.value">
      <AppIcon name="chat" />
      <h1>{{ t("room.unavailable") }}</h1>
      <p role="alert">{{ translateMessage(dataSync.loadError.value) }}</p>
      <div class="room-initial-actions">
        <AppButton @click="dataSync.retry">{{ t("room.reload") }}</AppButton>
        <AppButton
          v-if="activePeer && peerSwitcher"
          variant="secondary"
          @click="returnToLocalDevice"
        >
          {{ t("settings.back") }}
        </AppButton>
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
    ref="workbench"
    :details-open="drawerOpen"
    :files-mode="!mobile && sidebarView === 'files'"
    :hide-details="isDirectCurrentRoom"
    @open-details="roomPanel.openDrawer"
    @collapse-details="drawerOpen = false"
    @toggle-details="drawerOpen = !drawerOpen"
    @details-visibility-change="detailsVisible = $event"
  >
    <template #rail-switcher>
      <div v-if="!mobile" class="room-panel-rail-switcher" role="tablist">
        <AppTooltip :text="t('workspace.tabs.channels')">
          <button
            type="button"
            class="icon-button room-panel-rail-btn"
            :class="{ 'is-active': sidebarView === 'channels' }"
            role="tab"
            :aria-selected="sidebarView === 'channels'"
            :aria-label="t('workspace.tabs.channels')"
            data-testid="room-rail-channels"
            @click="sidebarView = 'channels'"
          >
            <AppIcon name="hash" />
          </button>
        </AppTooltip>
        <AppTooltip :text="t('workspace.tabs.files')">
          <button
            type="button"
            class="icon-button room-panel-rail-btn"
            :class="{ 'is-active': sidebarView === 'files' }"
            role="tab"
            :aria-selected="sidebarView === 'files'"
            :aria-label="t('workspace.tabs.files')"
            data-testid="room-rail-files"
            @click="sidebarView = 'files'"
          >
            <AppIcon name="folder-open" />
          </button>
        </AppTooltip>
      </div>
    </template>

    <template #sidebar="{ closeNavigation }">
      <WorkspaceMultiRootSidebar
        v-if="!mobile && sidebarView === 'files'"
        ref="workspaceSidebarRef"
        :workspace="workspaceStore"
        :active-channel-id="currentChannelId"
        :show-external-ide-button="canOpenLocalDesktopWorkspace"
        :can-open-local-actions="canOpenLocalDesktopWorkspace"
        :can-quote-to-chat="!isArchivedChannel"
        :external-ide-label="externalIdeButtonLabel"
        @open-external-root="handleOpenWorkspaceExternalRoot"
        @open-external="handleOpenWorkspaceExternal"
        @open-explorer="handleOpenWorkspaceExplorer"
        @open-terminal="handleOpenWorkspaceTerminal"
        @quote-path="handleQuoteWorkspacePath"
      >
        <template #header-left>
          <div class="sidebar-mode-tabs" role="tablist">
            <button
              type="button"
              class="sidebar-mode-tab"
              role="tab"
              :aria-selected="false"
              data-testid="sidebar-tab-channels"
              @click="sidebarView = 'channels'"
            >
              <span>{{ t("workspace.tabs.channels") }}</span>
            </button>
            <button
              type="button"
              class="sidebar-mode-tab is-active"
              role="tab"
              :aria-selected="true"
              data-testid="sidebar-tab-files"
              @click="sidebarView = 'files'"
            >
              <span>{{ t("workspace.tabs.files") }}</span>
            </button>
          </div>
        </template>
      </WorkspaceMultiRootSidebar>
      <div v-else class="room-sidebar-shell">
        <header v-if="!mobile" class="sidebar-mode-header">
          <div class="sidebar-mode-tabs" role="tablist">
            <button
              type="button"
              class="sidebar-mode-tab is-active"
              role="tab"
              :aria-selected="true"
              data-testid="sidebar-tab-channels"
              @click="sidebarView = 'channels'"
            >
              <span>{{ t("workspace.tabs.channels") }}</span>
            </button>
            <button
              type="button"
              class="sidebar-mode-tab"
              role="tab"
              :aria-selected="false"
              data-testid="sidebar-tab-files"
              @click="sidebarView = 'files'"
            >
              <span>{{ t("workspace.tabs.files") }}</span>
            </button>
          </div>
          <button
            type="button"
            class="icon-button"
            :aria-label="t(isDirectCurrentRoom ? 'direct.newChat' : 'channel.create')"
            :title="t(isDirectCurrentRoom ? 'direct.newChat' : 'channel.create')"
            :disabled="channelBarProps.disabled || mutations.creatingChannel.value"
            @click="mutations.quickCreateChannel()"
          >
            <AppSpinner v-if="mutations.creatingChannel.value" />
            <AppIcon v-else name="plus" />
          </button>
        </header>
        <aside
          class="room-sidebar"
          :class="{ 'room-sidebar-has-switcher': !mobile }"
          :aria-label="t('room.navigation')"
        >
          <ChannelBar
            v-model:channels="sortableChannels"
            v-bind="channelBarProps"
            :direct-mode="isDirectCurrentRoom"
            v-on="bindChannelBarEvents(closeNavigation)"
          />
          <MemberPanel
            v-if="!isDirectCurrentRoom"
            v-bind="memberPanelProps"
            v-on="bindMemberPanelEvents(closeNavigation)"
          />
        </aside>
      </div>
    </template>

    <WorkspaceEditorStage
      v-if="!mobile && sidebarView === 'files'"
      :workspace="workspaceStore"
      :show-external-ide-button="canOpenLocalDesktopWorkspace"
      :can-open-local-actions="canOpenLocalDesktopWorkspace"
      :can-quote-to-chat="!isArchivedChannel"
      :can-create-worktree-channel="!isDirectCurrentRoom"
      :external-ide-label="externalIdeButtonLabel"
      @open-external="handleOpenWorkspaceExternal"
      @open-explorer="handleOpenWorkspaceExplorer"
      @quote-path="handleQuoteWorkspacePath"
      @quote-commit="handleQuoteWorkspaceCommit"
      @switch-channel="handleSwitchChannelFromGitGraph"
      @create-worktree-channel="handleCreateWorktreeChannelFromGitGraph"
      @preview-image="handlePreviewWorkspaceImage"
    />

    <section
      v-show="mobile || sidebarView !== 'files'"
      class="conversation-panel"
      :aria-label="t('room.title')"
    >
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
          :search-keyword="search.keyword.value"
          :search-disabled="
            dataSync.loading.value ||
            dataSync.refreshingSessions.value ||
            sending ||
            mutations.clearing.value
          "
          :drawer-open="drawerOpen"
          :details-visible="detailsVisible"
          :is-archived-channel="isArchivedChannel"
          :direct-mode="isDirectCurrentRoom"
          :show-git-graph-action="!mobile && !isDirectCurrentRoom"
          :task-create-disabled="!taskChannelId || tasks.taskSaving.value"
          @open-search="search.openSearch"
          @close-search="search.closeSearch"
          @submit-search="search.submitSearch"
          @toggle-search-results="search.toggleResults"
          @step-search-result="search.stepResult"
          @search-focus-out-outside="search.handleSearchFocusOutOutside"
          @open-git-graph="handleOpenGitGraphFromHeader"
          @open-drawer="openDetailsPanel"
          @create-task="tasks.openTaskDialog({ kind: 'create' })"
        />
        <TabsContent
          v-if="mobile"
          ref="channelsPullRef"
          value="channels"
          class="conversation-tab-content mobile-tab-scroll"
          v-on="pullRefreshListeners(channelsPull)"
        >
          <div
            v-if="mobile && channelsPull.phase.value !== 'idle'"
            class="room-pull-refresh-indicator"
            role="status"
            aria-live="polite"
            v-bind="pullRefreshIndicatorAttrs(channelsPull)"
          >
            <AppIcon
              :name="channelsPull.phase.value === 'refreshing' ? 'loader' : 'arrow-down'"
              class="room-pull-refresh-icon"
              :class="{
                'is-spinning': channelsPull.phase.value === 'refreshing',
                'is-ready': channelsPull.phase.value === 'ready',
              }"
            />
            <span>{{ pullRefreshLabel(channelsPull.phase.value) }}</span>
          </div>
          <ChannelBar
            v-model:channels="sortableChannels"
            v-bind="channelBarProps"
            :direct-mode="isDirectCurrentRoom"
            v-on="bindChannelBarEvents()"
          />
        </TabsContent>
        <TabsContent
          v-if="mobile && !isDirectCurrentRoom"
          value="members"
          class="conversation-tab-content mobile-tab-scroll"
        >
          <MemberPanel
            v-bind="memberPanelProps"
            :tap-opens-menu="mobile"
            v-on="bindMemberPanelEvents()"
          />
        </TabsContent>
        <TabsContent
          ref="chatPullRef"
          value="chat"
          class="conversation-tab-content"
          v-on="pullRefreshListeners(chatPull, '.room-composer')"
        >
          <div
            v-if="mobile && chatPull.phase.value !== 'idle'"
            class="room-pull-refresh-indicator"
            role="status"
            aria-live="polite"
            v-bind="pullRefreshIndicatorAttrs(chatPull)"
          >
            <AppIcon
              :name="chatPull.phase.value === 'refreshing' ? 'loader' : 'arrow-down'"
              class="room-pull-refresh-icon"
              :class="{
                'is-spinning': chatPull.phase.value === 'refreshing',
                'is-ready': chatPull.phase.value === 'ready',
              }"
            />
            <span>{{ pullRefreshLabel(chatPull.phase.value) }}</span>
          </div>
          <RoomSearchPanel
            :open="search.resultsOpen.value"
            :keyword="search.keyword.value"
            :highlight-terms="search.highlightTerms.value"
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
            @copy-link="interactions.copyMessageLink"
          />
          <div
            v-if="search.timelineFilterActive.value && search.error.value"
            class="room-alert"
            role="alert"
          >
            <span>{{ translateMessage(search.error.value) }}</span>
            <button type="button" @click="search.submitSearch()">{{ t("common.retry") }}</button>
          </div>
          <div v-else-if="dataSync.loadError.value" class="room-alert" role="alert">
            <span>{{ translateMessage(dataSync.loadError.value) }}</span>
            <button type="button" @click="dataSync.retry()">{{ t("common.retry") }}</button>
          </div>
          <RoomConnectionBanner
            :offline="!network.isOnline.value"
            :reconnecting="dataSync.showReconnectBanner.value && !isArchivedChannel"
            :reconnected="network.reconnectedRecently.value"
            :busy="dataSync.loading.value"
            @reconnect="dataSync.reconnectNow"
          />
          <DirectChatStage
            v-if="isDirectCurrentRoom"
            ref="directStage"
            v-model:draft="drafts[composerScope]"
            external-stream
            external-draft
            :room-id="snapshot?.room.id ?? currentRoomId ?? ''"
            :channel-id="currentChannelId ?? ''"
            :channels="orderedActiveChannels"
            :channel-key="timelineChannelKey"
            :messages="timelineMessages"
            :readonly="isArchivedChannel"
            :reply-to="replyTo ?? null"
            :members="orderedMembers"
            :sessions="snapshot?.sessions ?? []"
            :catalog="capabilities.catalog.value"
            :skill-descriptions="skillDescriptions"
            :selected-message-id="detailMessage?.id"
            :jump-target-message-id="dataSync.jumpTargetMessageId.value"
            :highlight-keyword="search.highlightTerms.value"
            :has-more="
              search.timelineFilterActive.value
                ? search.hasMore.value
                : (snapshot?.hasMore ?? false)
            "
            :has-newer="search.timelineFilterActive.value ? false : (snapshot?.hasNewer ?? false)"
            :loading-older="
              search.timelineFilterActive.value
                ? search.loadingMore.value
                : dataSync.loadingOlder.value
            "
            :loading-newer="search.timelineFilterActive.value ? false : dataSync.loadingNewer.value"
            :unavailable="
              search.timelineFilterActive.value
                ? false
                : dataSync.loadError.value !== null && !dataSync.messagesCurrent.value
            "
            :loading="
              search.timelineFilterActive.value
                ? search.loading.value
                : dataSync.loading.value && !dataSync.messagesCurrent.value
            "
            :skeleton-visible="skeletonVisible"
            :refreshing="
              search.timelineFilterActive.value
                ? false
                : dataSync.loading.value && dataSync.messagesCurrent.value
            "
            :searching="search.timelineFilterActive.value"
            :busy="
              sending ||
              mutations.saving.value ||
              mutations.clearing.value ||
              messageDelete.deleting.value
            "
            :workspace-links-enabled="true"
            :workspace-image-context="messageWorkspaceImageContext"
            :can-open-local-actions="canOpenLocalDesktopWorkspace"
            @ensure-capabilities="capabilities.ensureLoaded"
            @refresh-capabilities="capabilities.refresh"
            @load-older="handleTimelineLoadOlder"
            @load-newer="dataSync.loadNewer"
            @latest="dataSync.loadLatest"
            @open-workspace-file="handleOpenWorkspaceFile"
            @open-workspace-file-external="handleOpenWorkspaceFileExternal"
            @open-activity="handleDirectOpenActivity"
            @filter-member-messages="filterMemberMessages"
            @select="selectTimelineMessage"
            @open-message-details="viewTimelineMessageDetails"
            @copy-link="interactions.copyMessageLink"
            @reference="dataSync.showReference"
            @export-message="interactions.exportMessageMarkdown"
            @delete-message="messageDelete.open"
            @reply-message="quoteMessage"
            @cancel-reply="cancelReply"
            @select-channel="selectDetailChannel"
            @message-sent="handleDirectMessageSent"
            @finish-draft="handleDirectFinishDraft"
            @selection-changed="handleDirectSelectionChanged"
            @navigate-settings="navigateToAgentSettings"
          />
          <template v-else>
            <MessageTimeline
              ref="timeline"
              :channel-id="currentChannelId ?? ''"
              :channels="orderedActiveChannels"
              :channel-key="timelineChannelKey"
              :readonly="isArchivedChannel"
              :messages="timelineMessages"
              :has-more="
                search.timelineFilterActive.value
                  ? search.hasMore.value
                  : (snapshot?.hasMore ?? false)
              "
              :has-newer="search.timelineFilterActive.value ? false : (snapshot?.hasNewer ?? false)"
              :loading-older="
                search.timelineFilterActive.value
                  ? search.loadingMore.value
                  : dataSync.loadingOlder.value
              "
              :loading-newer="
                search.timelineFilterActive.value ? false : dataSync.loadingNewer.value
              "
              :unavailable="
                search.timelineFilterActive.value
                  ? false
                  : dataSync.loadError.value !== null && !dataSync.messagesCurrent.value
              "
              :members="orderedMembers"
              :sessions="snapshot?.sessions ?? []"
              :skill-descriptions="skillDescriptions"
              :selected-message-id="detailMessage?.id"
              :active-activity-member-id="activeActivityMemberId"
              :live-progress-by-session="memberActivityStore.liveProgressBySession"
              :jump-target-message-id="dataSync.jumpTargetMessageId.value"
              :highlight-keyword="search.highlightTerms.value"
              :loading="
                search.timelineFilterActive.value
                  ? search.loading.value
                  : dataSync.loading.value && !dataSync.messagesCurrent.value
              "
              :skeleton-visible="skeletonVisible"
              :refreshing="
                search.timelineFilterActive.value
                  ? false
                  : dataSync.loading.value && dataSync.messagesCurrent.value
              "
              :searching="search.timelineFilterActive.value"
              :busy="
                sending ||
                mutations.saving.value ||
                mutations.clearing.value ||
                messageDelete.deleting.value
              "
              :interrupting-member-ids="interruptingMemberIds"
              :resuming-member-ids="resumingMemberIds"
              :closing-session-member-ids="closingSessionMemberIds"
              :workspace-links-enabled="true"
              :workspace-image-context="messageWorkspaceImageContext"
              :can-open-local-actions="canOpenLocalDesktopWorkspace"
              @load-older="handleTimelineLoadOlder"
              @open-workspace-file="handleOpenWorkspaceFile"
              @open-workspace-file-external="handleOpenWorkspaceFileExternal"
              @load-newer="dataSync.loadNewer"
              @latest="dataSync.loadLatest"
              @reply="quoteMessage"
              @copy-link="interactions.copyMessageLink"
              @reference="dataSync.showReference"
              @select="selectTimelineMessage"
              @view-message-details="viewTimelineMessageDetails"
              @export-message="interactions.exportMessageMarkdown"
              @delete-message="messageDelete.open"
              @message-member="messageMember"
              @filter-member-messages="filterMemberMessages"
              @view-member-details="viewMemberDetails"
              @open-activity="openMemberActivity"
              @toggle-activity="toggleMemberActivity"
              @interrupt-member="interruptMember"
              @resume-member="resumeMember"
              @toggle-hosting-mode="mutations.toggleMemberHostingMode"
              @edit-member="mutations.editMember"
              @close-member-session="closeMemberSession"
              @delete-member="mutations.openDelete({ kind: 'member', node: $event })"
              @select-channel="selectDetailChannel"
            />
            <RoomComposer
              v-if="!isArchivedChannel"
              ref="composer"
              v-model:draft="drafts[composerScope]"
              :channel-id="currentChannelId ?? ''"
              :room-id="snapshot?.room.id ?? currentRoomId ?? ''"
              :members="orderedMembers"
              :groups="orderedGroups"
              :messages="dataSync.messagesCurrent.value ? visibleMessages : []"
              :sessions="snapshot?.sessions ?? []"
              :reply-to="replyTo"
              :send-failure="interactions.sendFailure.value"
              :sending="sending || mutations.clearing.value"
              :ready="Boolean(snapshot)"
              :collapsible="mobile"
              :catalog="capabilities.catalog.value"
              :skill-descriptions="skillDescriptions"
              @ensure-capabilities="capabilities.ensureLoaded"
              @refresh-capabilities="capabilities.refresh"
              @send="sendMessage"
              @retry-send="interactions.retryFailedSend"
              @dismiss-send-failure="interactions.dismissSendFailure"
              @cancel-reply="cancelReply"
            />
          </template>
          <footer v-if="isArchivedChannel" class="archived-banner">
            <div class="archived-banner-inner">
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
            </div>
          </footer>
        </TabsContent>
        <TabsContent
          v-if="!isDirectCurrentRoom"
          ref="tasksPullRef"
          value="tasks"
          class="conversation-tab-content"
          v-on="pullRefreshListeners(tasksPull, '.task-dag-container')"
        >
          <div
            v-if="mobile && tasksPull.phase.value !== 'idle'"
            class="room-pull-refresh-indicator"
            role="status"
            aria-live="polite"
            v-bind="pullRefreshIndicatorAttrs(tasksPull)"
          >
            <AppIcon
              :name="tasksPull.phase.value === 'refreshing' ? 'loader' : 'arrow-down'"
              class="room-pull-refresh-icon"
              :class="{
                'is-spinning': tasksPull.phase.value === 'refreshing',
                'is-ready': tasksPull.phase.value === 'ready',
              }"
            />
            <span>{{ pullRefreshLabel(tasksPull.phase.value) }}</span>
          </div>
          <TaskPanel
            v-if="taskChannelId"
            :channel-id="taskChannelId"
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
            @create="tasks.openTaskDialog({ kind: 'create' })"
            @add-subtask="tasks.addSubtask"
            @edit="tasks.editTask"
            @delete="tasks.confirmTaskDelete"
            @update-status="tasks.changeTaskStatus"
            @open-source-message="openSourceMessage"
          />
        </TabsContent>
        <TabsContent v-if="mobile" value="files" class="conversation-tab-content">
          <MobileWorkspaceBrowser
            ref="mobileWorkspaceBrowserRef"
            :workspace="workspaceStore"
            :active-channel-id="currentChannelId"
            :active="active && mobile && activeMainTab === 'files' && !mobileViewerOpen"
            @open-file="handleMobileOpenFile"
            @open-diff="handleMobileOpenDiff"
            @open-commit-diff="handleMobileOpenCommitDiff"
          />
        </TabsContent>
      </TabsRoot>
    </section>

    <template #details="{ collapse, drawer }">
      <TaskDetails
        v-if="!isDirectCurrentRoom && showingTaskDetails"
        :readonly="isArchivedChannel"
        :drawer="drawer"
        :task="tasks.selectedTask.value"
        :tasks="tasks.tasks.value"
        :members="orderedMembers"
        :saving="tasks.taskSaving.value || !taskChannelId"
        :write-error="tasks.taskDialog.value ? undefined : tasks.taskWriteError.value"
        :name-max-length="sessionNameMaxLength"
        @collapse="collapse"
        @open-source-message="openSourceMessage"
        @select-task="tasks.selectTask"
        @add-subtask="tasks.addSubtask"
        @edit="tasks.editTask"
        @delete="tasks.confirmTaskDelete"
        @create="tasks.openTaskDialog({ kind: 'create' })"
      />
      <MessageDetails
        v-else
        :readonly="isArchivedChannel"
        :direct-mode="isDirectCurrentRoom"
        :drawer="drawer"
        :details-tab="detailsTab"
        :room-id="snapshot?.room.id ?? currentRoomId ?? ''"
        :channel-id="currentChannelId ?? ''"
        :message="detailMessage"
        :channel="detailChannel"
        :member="detailMember"
        :group="detailGroup"
        :root-group="selectedGroupId === null"
        :channels="orderedActiveChannels"
        :members="orderedMembers"
        :groups="orderedGroups"
        :tree-order="treeOrder"
        :sessions="snapshot?.sessions ?? []"
        :interrupting-member-ids="interruptingMemberIds"
        :resuming-member-ids="resumingMemberIds"
        :closing-session-member-ids="closingSessionMemberIds"
        :batch-resuming="batchResuming"
        :batch-closing-sessions="batchClosingSessions"
        :busy="
          sending ||
          mutations.saving.value ||
          mutations.clearing.value ||
          messageDelete.deleting.value ||
          !snapshot
        "
        @select-details-tab="roomPanel.selectDetailsTab"
        @collapse="collapse"
        @edit-channel="mutations.editChannel"
        @export-channel="interactions.exportChannelMarkdown"
        @archive-channel="mutations.openArchive"
        @clear-channel="mutations.openClear"
        @unarchive-channel="mutations.openRestore"
        @delete-channel="mutations.openDelete({ kind: 'channel', node: $event })"
        @toggle-hosting-mode="mutations.toggleMemberHostingMode"
        @edit-member="mutations.editMember"
        @open-activity="openMemberActivity"
        @message-member="messageMember"
        @filter-member-messages="filterMemberMessages"
        @interrupt-member="interruptMember"
        @resume-member="resumeMember"
        @close-member-session="closeMemberSession"
        @message-group="messageGroup"
        @add-member-to-group="mutations.openMemberSetup($event?.id)"
        @close-member-sessions="closeMemberSessions"
        @resume-members="resumeMembers"
        @edit-group="mutations.openMemberGroup($event)"
        @delete-group="mutations.openDelete({ kind: 'group', node: $event })"
        @select-channel="selectDetailChannel"
        @select-member="selectChatMember($event)"
        @delete-member="mutations.openDelete({ kind: 'member', node: $event })"
        @export-message="interactions.exportMessageMarkdown"
        @delete-message="messageDelete.open"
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
    :current-room-id="currentRoomId"
    :current-channel-id="currentChannelId"
    :room="currentRoom"
    :working-path="editingMemberWorkingPath"
    :ordered-members="orderedMembers"
    :ordered-groups="orderedGroups"
    :ordered-active-channels="orderedActiveChannels"
    :session-name-max-length="sessionNameMaxLength"
    :tasks="tasks"
    :mutations="mutations"
    :message-delete="messageDelete"
  />
  <MobileWorkspaceViewer
    :open="active && mobile && mobileViewerOpen"
    :workspace="workspaceStore"
    :initial-entry="mobileViewerEntry"
    @close="closeMobileViewer"
  />
  <ImageLightbox
    :open="active && !mobile && workspaceLightboxOpen"
    :images="workspaceLightboxImages"
    :initial-index="0"
    @close="closeWorkspaceLightbox"
  />
</template>

<script setup lang="ts">
  import { TabsContent, TabsRoot } from "reka-ui";
  import {
    computed,
    nextTick,
    onActivated,
    onBeforeUnmount,
    onDeactivated,
    onMounted,
    provide,
    ref,
    watch,
  } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRouter } from "vue-router";

  import AppButton from "@/components/AppButton.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import ImageLightbox from "@/components/ImageLightbox.vue";
  import type { LightboxImage } from "@/components/imageLightboxState";
  import {
    MobileWorkspaceBrowser,
    MobileWorkspaceViewer,
    WORKSPACE_TRANSLATE_KEY,
    WorkspaceEditorStage,
    WorkspaceMultiRootSidebar,
    isPreviewablePath,
    isWorkspaceRequestCanceledError,
    resolveWorkspaceFileLink,
    useWorkspaceMultiRoot,
    type MobileOpenCommitDiffPayload,
    type MobileViewerEntry,
    type WorkspaceExternalOpenPayload,
  } from "@/domains/workspace";
  import {
    formatWorkspacePathReference,
    resolveDesktopOpenErrorKey,
    type WorkspaceLocalTargetPayload,
  } from "@/domains/workspace/workspaceContextMenu";
  import { useOptionalDesktopPeerSwitcher } from "@/domains/remote/desktopPeerSwitcher";
  import type { PullToRefreshPhase } from "@/composables/usePullToRefresh";
  import ChannelBar from "@/domains/channel/ChannelBar.vue";
  import { draftScope } from "@/domains/channel/channelRoutes";
  import { useChannelOrder } from "@/domains/channel/useChannelOrder";
  import MemberPanel from "@/domains/room/MemberPanel.vue";
  import MessageDetails from "@/domains/room/MessageDetails.vue";
  import MessageQueue from "@/domains/room/MessageQueue.vue";
  import DirectChatStage from "@/domains/direct/DirectChatStage.vue";
  import MessageTimeline from "@/domains/room/MessageTimeline.vue";
  import { createComposerRouting } from "@/domains/room/composerRecipients";
  import type { WorkspaceImageContext } from "@/domains/room/messageMarkdown";
  import { createMessagePublication } from "@/domains/room/messagePublication";
  import { useMemberDisplayName } from "@/domains/room/memberDisplayName";
  import {
    displayRoomName,
    isDirectRoom,
    resolveChannelDisplayWorkingPath,
  } from "@/domains/room/projectDisplay";
  import { buildSenderSearchQuery } from "@/domains/room/roomSearchQuery";
  import { resolveSkillTargetRuntimes } from "@/domains/room/skillTargetRuntimes";
  import RoomComposer from "@/domains/room/RoomComposer.vue";
  import RoomConnectionBanner from "@/domains/room/RoomConnectionBanner.vue";
  import RoomConversationHeader from "@/domains/room/RoomConversationHeader.vue";
  import RoomDialogsHost from "@/domains/room/RoomDialogsHost.vue";
  import RoomLoadingSkeleton from "@/domains/room/RoomLoadingSkeleton.vue";
  import RoomSearchPanel from "@/domains/room/RoomSearchPanel.vue";
  import RoomWorkbench from "@/domains/room/RoomWorkbench.vue";
  import TaskDetails from "@/domains/room/TaskDetails.vue";
  import TaskPanel from "@/domains/room/TaskPanel.vue";
  import { useComposerFocus, type ComposerFocusInstance } from "@/domains/room/useComposerFocus";
  import { useDelayedSkeleton } from "@/domains/room/useDelayedSkeleton";
  import { useMemberInterrupt } from "@/domains/room/useMemberInterrupt";
  import { useMemberResume } from "@/domains/room/useMemberResume";
  import { useMemberSessionClose } from "@/domains/room/useMemberSessionClose";
  import { useMessageDelete } from "@/domains/room/useMessageDelete";
  import { useMessageQueue } from "@/domains/room/useMessageQueue";
  import { useRoomAndroidShare } from "@/domains/room/useRoomAndroidShare";
  import { useRoomCapabilities } from "@/domains/room/useRoomCapabilities";
  import { hasRoomWorkbenchContext, useRoomDataSync } from "@/domains/room/useRoomDataSync";
  import { useRoomDraft } from "@/domains/room/useRoomDraft";
  import type { TimelineHandle } from "@/domains/room/useRoomEventStream";
  import { useRoomInteractions } from "@/domains/room/useRoomInteractions";
  import {
    createRoomMainTabStorage,
    createRoomSidebarViewStorage,
    defaultMainTabForViewport,
    resolveRoomSidebarView,
    useRoomPanel,
    type RoomSidebarView,
  } from "@/domains/room/useRoomPanel";
  import {
    pullRefreshIndicatorAttrs,
    pullRefreshLabelKey,
    pullRefreshListeners,
    useRoomPullRefresh,
  } from "@/domains/room/useRoomPullRefresh";
  import { useRoomResourceMutations } from "@/domains/room/useRoomResourceMutations";
  import { useRoomResourceOrder } from "@/domains/room/useRoomResourceOrder";
  import { useRoomSearch } from "@/domains/room/useRoomSearch";
  import { useRoomSidebarBindings } from "@/domains/room/useRoomSidebarBindings";
  import { useRoomTasks } from "@/domains/room/useRoomTasks";
  import { useRoomWorkbenchShortcuts } from "@/domains/room/useRoomWorkbenchShortcuts";
  import { translateMessage } from "@/i18n";
  import {
    DEFAULT_SESSION_NAME_MAX_LENGTH,
    fetchAppInfo,
    normalizeSessionNameMaxLength,
  } from "@/services/appInfoApi";
  import { markWorkspaceFrameMounted } from "@/services/appFrameReadiness";
  import { roomCacheKey } from "@/services/cacheKeys";
  import type { Channel } from "@/services/channelApi";
  import {
    hasBlockingModalOpen,
    isMacPlatform,
    isShortcutRecording,
  } from "@/services/keyboardShortcuts";
  import {
    canOpenLocalDesktopWorkspace,
    formatExternalEditorLabel,
    openWorkspaceInEditor,
    openWorkspaceInExplorer,
    openWorkspaceInTerminal,
  } from "@/services/desktopShellUx";
  import type {
    SendDirectMessageResponse,
    UpdateDirectSelectionResponse,
  } from "@/services/directChatApi";
  import { useNetworkStatus } from "@/services/networkStatus";
  import { activePeer } from "@/services/remoteContext";
  import { type Member, type MemberGroup, type RoomMessage } from "@/services/roomApi";
  import { isAgentRuntime } from "@/services/runtimeRegistry";
  import { useChannelsStore } from "@/stores/channels";
  import { useDirectChatStore } from "@/stores/directChat";
  import { useMemberActivityStore } from "@/stores/memberActivity";
  import { usePreferencesStore } from "@/stores/preferences";
  import { useRoomsStore } from "@/stores/rooms";
  import { useToastsStore } from "@/stores/toasts";
  import { formatDateTime } from "@/utils/time";

  import "./room.css";

  const props = defineProps<{ roomId?: string; channelId?: string }>();
  const { t } = useI18n();
  const router = useRouter();
  const displayMemberName = useMemberDisplayName();
  const roomsStore = useRoomsStore();
  const channelsStore = useChannelsStore();
  const directChatStore = useDirectChatStore();
  const memberActivityStore = useMemberActivityStore();
  const preferencesStore = usePreferencesStore();
  const toasts = useToastsStore();
  const network = useNetworkStatus();
  const peerSwitcher = useOptionalDesktopPeerSwitcher();

  function returnToLocalDevice(): void {
    peerSwitcher?.select(undefined);
  }

  provide(WORKSPACE_TRANSLATE_KEY, (key, params) => (params ? t(key, params) : t(key)));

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
  const currentRoom = computed(
    () => snapshot.value?.room ?? roomsStore.rooms.find((room) => room.id === currentRoomId.value),
  );
  const isDirectCurrentRoom = computed(() => isDirectRoom(currentRoom.value));
  const currentRoomChannelsLoaded = computed(() =>
    Boolean(
      currentRoomId.value &&
      channelsStore.loadedRooms[roomCacheKey(currentRoomId.value, "channels")],
    ),
  );
  const hasRoomContext = computed(() =>
    hasRoomWorkbenchContext({
      hasSnapshot: Boolean(snapshot.value),
      roomId: currentRoomId.value,
      channelId: currentChannelId.value,
      hasRoom: Boolean(currentRoom.value),
      channelsLoaded: currentRoomChannelsLoaded.value,
    }),
  );
  const messageWorkspaceImageContext = computed<WorkspaceImageContext | undefined>(() => {
    const roomId = currentRoomId.value;
    if (!roomId) {
      return undefined;
    }
    const channel = currentChannel.value;
    const rootId =
      channel?.status === "active" && channel.workspaceKind === "worktree" && channel.id
        ? `channel:${channel.id}`
        : "main";
    return { roomId, rootId };
  });
  const editingMemberWorkingPath = computed(() =>
    resolveChannelDisplayWorkingPath({
      room: currentRoom.value,
      channel: currentChannel.value,
      snapshotWorkingPath: snapshot.value?.workingPath,
    }),
  );

  const mobileQuery = window.matchMedia("(max-width: 720px)");
  const mobile = ref(mobileQuery.matches);
  const sidebarViewStorage = createRoomSidebarViewStorage();
  let suspendSidebarViewPersist = false;
  function withoutSidebarViewPersist(fn: () => void): void {
    const previous = suspendSidebarViewPersist;
    suspendSidebarViewPersist = true;
    try {
      fn();
    } finally {
      suspendSidebarViewPersist = previous;
    }
  }
  const sidebarView = ref<RoomSidebarView>("channels");
  const desktopWorkspaceActivatedRoomId = ref("");
  const mobileWorkspaceActivatedRoomId = ref("");
  const mobileViewerOpen = ref(false);
  const mobileViewerEntry = ref<MobileViewerEntry | null>(null);
  const workspaceSidebarRef = ref<InstanceType<typeof WorkspaceMultiRootSidebar>>();
  const mobileWorkspaceBrowserRef = ref<InstanceType<typeof MobileWorkspaceBrowser>>();
  let workspaceLinkJumpController: AbortController | null = null;
  let workspaceLinkJumpSeq = 0;

  function cancelPendingWorkspaceLinkJump(): void {
    workspaceLinkJumpSeq += 1;
    workspaceLinkJumpController?.abort();
    workspaceLinkJumpController = null;
  }
  const workspaceStore = useWorkspaceMultiRoot({
    roomId: () => {
      const roomId = currentRoomId.value ?? "";
      if (!roomId) {
        return "";
      }
      if (mobile.value) {
        return mobileWorkspaceActivatedRoomId.value === roomId ? roomId : "";
      }
      return desktopWorkspaceActivatedRoomId.value === roomId ? roomId : "";
    },
    activeChannelId: () => currentChannelId.value,
    autoLoad: true,
    autoLoadChanges: false,
  });
  const externalIdeButtonLabel = computed(() => {
    const editor = preferencesStore.externalEditor;
    if (editor === "auto" || editor === "custom") {
      return "";
    }
    return t("externalEditor.openIn", { editor: formatExternalEditorLabel(editor) });
  });
  function closeMobileViewer(): void {
    mobileViewerOpen.value = false;
    mobileViewerEntry.value = null;
  }
  function syncMobileViewport(): void {
    mobile.value = mobileQuery.matches;
    if (mobile.value && sidebarView.value === "files") {
      withoutSidebarViewPersist(() => {
        sidebarView.value = "channels";
      });
    }
    if (!mobile.value && mobileViewerOpen.value) {
      closeMobileViewer();
    }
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
    defaultMainTabForViewport(mobile.value),
  );
  const {
    selectedGroupId,
    target: detailTarget,
    message: detailMessage,
    drawerOpen,
    mainTab: activeMainTab,
    detailsTab,
    queueScope,
  } = roomPanel;

  watch(
    currentRoomId,
    (nextRoomId, prevRoomId) => {
      if (nextRoomId !== prevRoomId) {
        cancelPendingWorkspaceLinkJump();
        desktopWorkspaceActivatedRoomId.value = "";
        mobileWorkspaceActivatedRoomId.value = "";
        closeMobileViewer();
        const nextSidebarView = nextRoomId
          ? resolveRoomSidebarView(sidebarViewStorage.load(nextRoomId), mobile.value)
          : "channels";
        withoutSidebarViewPersist(() => {
          sidebarView.value = nextSidebarView;
        });
      }
    },
    { flush: "sync" },
  );

  watch(
    sidebarView,
    (view) => {
      if (suspendSidebarViewPersist || mobile.value || !currentRoomId.value) {
        return;
      }
      sidebarViewStorage.save(currentRoomId.value, view);
    },
    { flush: "sync" },
  );

  watch(
    [mobile, sidebarView, currentRoomId],
    ([isMobile, view, roomId]) => {
      if (!isMobile && view === "files" && roomId) {
        desktopWorkspaceActivatedRoomId.value = roomId;
      }
    },
    { immediate: true, flush: "sync" },
  );

  watch(
    [mobile, activeMainTab, currentRoomId],
    ([isMobile, tab, roomId]) => {
      if (isMobile && tab === "files" && roomId) {
        mobileWorkspaceActivatedRoomId.value = roomId;
      }
    },
    { immediate: true, flush: "sync" },
  );

  const selectedDirectoryId = computed(() =>
    typeof selectedGroupId.value === "string" ? selectedGroupId.value : undefined,
  );
  const detailMember = computed(() => {
    const target = detailTarget.value;
    return target?.kind === "member"
      ? activeMembers.value.find((member) => member.id === target.id)
      : undefined;
  });
  const sidebarSelectedMemberId = computed(() =>
    detailTarget.value?.kind === "member" ? detailTarget.value.id : undefined,
  );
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
  watch(
    activeMainTab,
    (tab, prevTab) => {
      if (tab === "tasks" && prevTab !== "tasks" && detailTarget.value?.kind === "message") {
        roomPanel.closeDetails();
      }
    },
    { flush: "sync" },
  );
  watch(
    [isDirectCurrentRoom, mobile, activeMainTab, detailsTab],
    ([isDirect, isMobile, mainTab, dTab]) => {
      if (!isDirect) {
        return;
      }
      if (mainTab === "tasks" || (isMobile && mainTab === "members")) {
        withoutMainTabPersist(() => {
          activeMainTab.value = "chat";
        });
      }
      if (dTab === "queue") {
        roomPanel.selectDetailsTab("details");
      }
    },
    { immediate: true, flush: "sync" },
  );
  watch(
    isDirectCurrentRoom,
    (isDirect) => {
      if (isDirect) {
        memberActivityStore.close();
        drawerOpen.value = false;
      }
    },
    { immediate: true },
  );
  const showingTaskDetails = computed(
    () =>
      !isDirectCurrentRoom.value &&
      activeMainTab.value === "tasks" &&
      (!detailTarget.value || detailTarget.value.kind === "task"),
  );
  const queueEnabled = computed(
    () =>
      active.value &&
      !isDirectCurrentRoom.value &&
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

  const sending = ref(false);
  const replyTo = ref<RoomMessage>();
  const sessionNameMaxLength = ref(DEFAULT_SESSION_NAME_MAX_LENGTH);
  const workbench = ref<InstanceType<typeof RoomWorkbench>>();
  function openDetailsPanel(): void {
    if (workbench.value) {
      workbench.value.expandDetails();
    } else {
      roomPanel.openDrawer();
    }
  }

  const tasks = useRoomTasks({
    taskChannelId,
    active,
    isArchivedChannel,
    activeMainTab,
    roomPanel,
    toasts,
    openDetails: openDetailsPanel,
  });
  const conversationHeader = ref<InstanceType<typeof RoomConversationHeader>>();
  const composer = ref<InstanceType<typeof RoomComposer>>();
  const directStage = ref<InstanceType<typeof DirectChatStage>>();
  const timeline = ref<InstanceType<typeof MessageTimeline>>();
  const activeComposer = computed<ComposerFocusInstance | undefined>(() =>
    isDirectCurrentRoom.value ? directStage.value : composer.value,
  );
  const activeTimeline = computed<TimelineHandle | undefined>(() =>
    isDirectCurrentRoom.value ? directStage.value : timeline.value,
  );
  const composerFocus = useComposerFocus({
    activeMainTab,
    composer: activeComposer,
    readonly: isArchivedChannel,
  });

  const { drafts, open: openDraft, finish: finishDraft } = useRoomDraft();
  const publication = createMessagePublication(sessionStorage, toasts, (scope, sent, draftCopy) => {
    if (finishDraft(scope, sent, draftCopy) && scope === requestScope.value) {
      composer.value?.reset();
      replyTo.value = undefined;
    }
  });
  const composerRouting = computed(() =>
    createComposerRouting(orderedMembers.value, orderedGroups.value),
  );
  const skillTargetRuntimes = computed(() => {
    if (isDirectCurrentRoom.value) {
      const runtime =
        directChatStore.getState(currentChannelId.value)?.runtime ??
        directStage.value?.selection.runtime;
      return runtime && isAgentRuntime(runtime) ? [runtime] : [];
    }
    const draft = composerScope.value ? drafts.value[composerScope.value] : undefined;
    const recipientIds = draft ? composerRouting.value.resolve(draft).recipientIds : [];
    return resolveSkillTargetRuntimes(
      orderedMembers.value,
      snapshot.value?.sessions ?? [],
      recipientIds,
    );
  });
  const capabilities = useRoomCapabilities(
    () => roomsStore.rooms.find((room) => room.id === currentRoomId.value),
    () => liveChannelId.value,
    () => skillTargetRuntimes.value,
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
    members: () => snapshot.value?.members ?? [],
    groups: () => orderedGroups.value,
    humanDisplayNames: () => [preferencesStore.userName, t("member.you")].filter(Boolean),
    isBusy: () =>
      dataSync.loading.value ||
      dataSync.refreshingSessions.value ||
      sending.value ||
      mutations.clearing.value,
    focusInput: (focusOptions) => conversationHeader.value?.focusSearchInput(focusOptions),
    onRefreshRoom: () => dataSync.refreshRoom(),
    onJumpToMessage: (message) => dataSync.jumpToMessageContext(message),
    onFilteredResultsLoaded: async () => {
      await nextTick();
      if (search.timelineFilterActive.value && !search.loading.value) {
        activeTimeline.value?.scrollToEnd();
      }
    },
    onFocusFilteredMessage: async (message) => {
      selectTimelineMessage(message.id);
      await nextTick();
      activeTimeline.value?.scrollToMessage(message.id);
    },
  });

  const timelineMessages = computed(() =>
    search.timelineFilterActive.value
      ? search.filteredMessages.value
      : dataSync.messagesCurrent.value
        ? visibleMessages.value
        : [],
  );
  const timelineChannelKey = computed(() =>
    search.timelineFilterActive.value && requestScope.value
      ? `${requestScope.value}:filter:${search.keyword.value}`
      : requestScope.value,
  );

  watch(
    () => search.timelineFilterActive.value,
    (activeFilter, wasActiveFilter) => {
      if (
        wasActiveFilter &&
        !activeFilter &&
        !search.viewingContext.value &&
        !snapshot.value?.hasNewer
      ) {
        void nextTick(() => activeTimeline.value?.scrollToEnd());
      }
    },
  );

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
    cancelReply: () => interactions.cancelReply(),
    openDraft,
    withoutMainTabPersist,
    loadMainTab: (roomId) => mainTabStorage.load(roomId),
    removeMainTab: (roomId) => mainTabStorage.remove(roomId),
    roomPanel,
    messageQueue,
    queueCursor,
    timeline: activeTimeline,
    markTasksStale: tasks.markTasksStale,
    selectMessage: (messageId) => interactions.selectMessage(messageId),
    onBeforeOpenRoom: () => {
      mutations.closeChannelCreate();
      mutations.cancelInlineRename();
      mutations.clearRoomDeleteState();
      messageDelete.reset();
    },
    onBeforeOpenChannel: () => {
      closeMobileViewer();
      cancelPendingWorkspaceLinkJump();
      mutations.resetChannelScopedState();
      messageDelete.reset();
    },
    onPauseReads: () => {
      closeMobileViewer();
      cancelPendingWorkspaceLinkJump();
      mutations.abortSessionReads();
      capabilities.pause();
    },
    onActivatedResume: () => {
      capabilities.resume();
      if (currentRoomId.value && currentChannelId.value && mutations.setupMode.value === "member") {
        void mutations.loadSessions();
      }
      androidShare.checkIncomingAndroidShare();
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
    cancelReply: () => interactions.cancelReply(),
    selectMember: (memberId) => interactions.selectMember(memberId),
    selectGroup: (group) => interactions.selectGroup(group),
    closeActivityForMember: (memberId) => {
      if (currentRoomId.value && currentChannelId.value) {
        memberActivityStore.closeForMember(currentRoomId.value, currentChannelId.value, memberId);
      }
    },
    defaultNewChannelName: () =>
      t(isDirectCurrentRoom.value ? "assistant.newChatName" : "channel.newChannelName"),
    onChannelCreated: () => {
      if (
        !mobile.value &&
        currentRoomId.value &&
        desktopWorkspaceActivatedRoomId.value === currentRoomId.value
      ) {
        void workspaceStore.loadRoots(true);
        workspaceStore.notifyGitGraphChanged();
      }
    },
  });

  const messageDelete = useMessageDelete({
    currentRoomId,
    currentChannelId,
    isArchivedChannel,
    replyTo,
    getDraftReplyMessageId: () =>
      requestScope.value ? drafts.value[requestScope.value]?.replyToMessageId : undefined,
    cancelReply: () => interactions.cancelReply(),
    roomPanel,
    messageQueue,
  });

  const skeletonVisible = useDelayedSkeleton(
    () => active.value && dataSync.loading.value && !dataSync.messagesCurrent.value,
    () => dataSync.currentQueryKey.value || "initial",
  );

  const { interruptingMemberIds, interruptMember } = useMemberInterrupt(
    () => (active.value ? currentRoomId.value : undefined),
    () => currentChannelId.value,
    async (roomId, channelId) => {
      const metadata = await dataSync.loadChannelMetadata(roomId, channelId, undefined, true);
      roomsStore.syncMetadata(metadata, channelId);
    },
  );
  const { resumingMemberIds, batchResuming, resumeMember, resumeMembers } = useMemberResume(
    () => (active.value ? currentRoomId.value : undefined),
    () => currentChannelId.value,
    async (roomId, channelId, resumed) => {
      if (resumed) {
        dataSync.applyResourceChange(resumed.metadata, channelId);
        return;
      }
      const metadata = await dataSync.loadChannelMetadata(roomId, channelId, undefined, false);
      roomsStore.syncMetadata(metadata, channelId);
    },
  );
  const { closingSessionMemberIds, batchClosingSessions, closeMemberSession, closeMemberSessions } =
    useMemberSessionClose(
      () => (active.value ? currentRoomId.value : undefined),
      () => currentChannelId.value,
      async (roomId, channelId, closed) => {
        if (closed) {
          dataSync.applyResourceChange(closed.metadata, channelId);
          return;
        }
        const metadata = await dataSync.loadChannelMetadata(roomId, channelId, undefined, false);
        roomsStore.syncMetadata(metadata, channelId);
      },
    );

  const interactions = useRoomInteractions({
    routeChannelId: () => props.channelId,
    active,
    mobile,
    currentRoomId,
    currentChannelId,
    snapshot,
    isArchivedChannel,
    composerScope,
    requestScope,
    activeAgents,
    activeMembers,
    visibleMessages,
    queueMessages,
    drafts,
    sending,
    replyTo,
    composer,
    timeline: activeTimeline,
    currentRoomName: () => (currentRoom.value ? displayRoomName(currentRoom.value, t) : undefined),
    currentChannelMeta: () =>
      currentChannel.value
        ? { name: currentChannel.value.name, isDefault: currentChannel.value.isDefault }
        : undefined,
    composerFocus,
    roomPanel,
    search,
    dataSync,
    mutations,
    publication,
    withoutMainTabPersist,
    isMainTabPersistSuspended: () => suspendMainTabPersist,
    saveMainTab: (roomId, tab) => mainTabStorage.save(roomId, tab),
    openDetails: openDetailsPanel,
  });
  const {
    selectChannelFromMobile,
    selectMember,
    messageMember,
    viewMemberDetails,
    openMemberActivity,
    toggleMemberActivity,
    selectChatMember,
    selectGroup,
    messageGroup,
    selectMessage,
    selectQueueMessage,
    openSourceMessage,
    quoteMessage,
    cancelReply,
    sendMessage,
  } = interactions;

  const activeActivityMemberId = computed(() => {
    if (isDirectCurrentRoom.value) {
      return undefined;
    }
    const activeTarget = memberActivityStore.target;
    if (
      !activeTarget ||
      activeTarget.roomId !== currentRoomId.value ||
      activeTarget.channelId !== currentChannelId.value
    ) {
      return undefined;
    }
    return activeTarget.member.id;
  });

  watch(
    [active, currentRoomId, currentChannelId],
    ([isActive, roomId, channelId]) => {
      memberActivityStore.setActiveScope(
        isActive && roomId && channelId ? { roomId, channelId } : null,
      );
    },
    { immediate: true },
  );

  watch(
    [currentRoomId, currentChannelId, snapshot, currentRoom, currentChannel],
    ([roomId, channelId, snap, room, channel]) => {
      if (!roomId || !channelId || !snap) {
        return;
      }
      memberActivityStore.syncFromRoom({
        roomId,
        roomName: room?.name,
        channelId,
        channelName: channel?.name,
        isDefaultChannel: channel?.isDefault,
        snapshot: snap,
      });
    },
  );

  watch(
    [
      active,
      currentRoomId,
      currentChannelId,
      () => Boolean(snapshot.value),
      () => memberActivityStore.pendingMessageRequest,
    ],
    ([isActive, roomId, channelId, hasSnapshot, request]) => {
      if (!isActive || !roomId || !channelId || !hasSnapshot || !request) {
        return;
      }
      if (request.roomId !== roomId || request.channelId !== channelId) {
        return;
      }
      const memberId = memberActivityStore.consumePendingMessage(roomId, channelId);
      if (memberId) {
        void composerFocus.focusInChat({ kind: "member", id: memberId });
      }
    },
    { flush: "post" },
  );

  function selectTimelineMessage(messageId: string): void {
    if (search.timelineFilterActive.value) {
      const matched = search.filteredMessages.value.find((item) => item.id === messageId);
      if (matched) {
        roomPanel.selectMessage(matched);
        composer.value?.selectSenderIfEmpty(matched.senderId);
        return;
      }
    }
    selectMessage(messageId);
  }

  function viewTimelineMessageDetails(message: RoomMessage): void {
    roomPanel.selectMessage(message);
    composer.value?.selectSenderIfEmpty(message.senderId);
    openDetailsPanel();
  }

  function viewChannelDetails(channel: Channel): void {
    roomPanel.selectChannel(channel.id);
    openDetailsPanel();
  }

  function viewGroupDetails(group: MemberGroup | null): void {
    void selectGroup(group);
    openDetailsPanel();
  }

  async function handleTimelineLoadOlder(): Promise<void> {
    if (!search.timelineFilterActive.value) {
      await dataSync.loadOlder();
      return;
    }
    activeTimeline.value?.rememberScroll();
    await search.loadMoreResults();
    await nextTick();
    activeTimeline.value?.restoreScroll();
  }

  async function filterMemberMessages(member: Member): Promise<void> {
    const query = buildSenderSearchQuery(displayMemberName(member, member.id));
    if (!query) {
      return;
    }
    sidebarView.value = "channels";
    drawerOpen.value = false;
    await search.filterByQuery(query);
  }

  function selectDetailChannel(targetChannelId: string): void {
    drawerOpen.value = false;
    if (mobile.value) {
      void selectChannelFromMobile(targetChannelId);
      return;
    }
    void dataSync.selectChannel(targetChannelId);
  }

  const { channelBarProps, memberPanelProps, bindChannelBarEvents, bindMemberPanelEvents } =
    useRoomSidebarBindings({
      currentRoomId,
      currentChannelId,
      defaultChannel,
      archivedChannels,
      archivedTotal,
      isArchivedChannel,
      activeAgents,
      orderedGroups,
      treeOrder,
      snapshot,
      sending,
      selectedMemberId: sidebarSelectedMemberId,
      selectedGroupId,
      selectedDirectoryId,
      interruptingMemberIds,
      resumingMemberIds,
      closingSessionMemberIds,
      batchResuming,
      batchClosingSessions,
      sessionNameMaxLength,
      mutations,
      moveChannel,
      selectChannelDesktop: (channelId) => dataSync.selectChannel(channelId),
      selectChannelFromMobile,
      viewChannelDetails,
      exportChannel: (channel) => interactions.exportChannelMarkdown(channel),
      interruptMember,
      resumeMember,
      closeMemberSession,
      closeMemberSessions,
      resumeMembers,
      openMemberActivity,
      viewMemberDetails,
      viewGroupDetails,
      selectMember,
      selectGroup,
      messageMember,
      filterMemberMessages,
      messageGroup,
    });

  function handleDirectOpenActivity(payload: {
    sessionId: string;
    memberId?: string | null;
  }): void {
    const member =
      (payload.memberId
        ? orderedMembers.value.find((item) => item.id === payload.memberId)
        : undefined) ?? orderedMembers.value.find((item) => item.sessionId === payload.sessionId);
    if (member) {
      openMemberActivity(member);
    }
  }

  function handleDirectMessageSent(response: SendDirectMessageResponse): void {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    if (!roomId || !channelId) {
      return;
    }
    const incoming = [response.noticeMessage, response.message].filter(
      (item): item is RoomMessage => Boolean(item),
    );
    if (incoming.length) {
      roomsStore.applyMessages(roomId, incoming, search.filters(), channelId);
      directChatStore.reconcileMessages(channelId, incoming);
    }
  }

  function handleDirectFinishDraft(scope: string, snapshotStr: string): void {
    if (
      finishDraft(scope, { content: "", mentionedMemberIds: [] }, snapshotStr) &&
      scope === requestScope.value
    ) {
      replyTo.value = undefined;
    }
  }

  function handleDirectSelectionChanged(response: UpdateDirectSelectionResponse): void {
    const roomId = currentRoomId.value;
    const channelId = currentChannelId.value;
    if (!roomId || !channelId || !response.noticeMessage) {
      return;
    }
    roomsStore.applyMessages(roomId, [response.noticeMessage], search.filters(), channelId);
  }

  function navigateToAgentSettings(): void {
    void router.push({ name: "preferences", hash: "#settings-agents" });
  }

  const { workbenchShortcutsEnabled } = useRoomWorkbenchShortcuts({
    active: () => active.value,
    mobile: () => mobile.value,
    hasRoomContext: () => hasRoomContext.value,
    isArchivedChannel: () => isArchivedChannel.value,
    tasksEnabled: () => !isDirectCurrentRoom.value,
    detailsEnabled: () => !isDirectCurrentRoom.value,
    drawerOpen: () => drawerOpen.value,
    orderedActiveChannels: () => orderedActiveChannels.value,
    currentChannelId: () => currentChannelId.value,
    sidebarView,
    activeMainTab,
    selectChannel: (channelId) => dataSync.selectChannel(channelId),
    focusEditorInChat: () => composerFocus.focusEditorInChat(),
    openSearch: () => search.openSearch(),
    toggleNavigation: () => workbench.value?.toggleNavigation(),
    toggleDetails: () => workbench.value?.toggleDetails(),
  });

  function resolveChannelWorkspaceRootId(): string {
    const channelId = currentChannelId.value;
    if (!channelId) {
      return "main";
    }
    const candidate = `channel:${channelId}`;
    if (workspaceStore.rootById.value.has(candidate)) {
      return candidate;
    }
    const channel = currentChannel.value;
    if (
      channel?.status === "active" &&
      channel.workspaceKind === "worktree" &&
      channel.id === channelId
    ) {
      return candidate;
    }
    return "main";
  }

  function resolveMobileWorkspaceRootId(): string {
    const channel = currentChannel.value;
    if (channel?.status === "active" && channel.workspaceKind === "worktree" && channel.id) {
      return `channel:${channel.id}`;
    }
    return "main";
  }

  function openMobileViewer(entry: MobileViewerEntry): void {
    const roomId = currentRoomId.value;
    if (!roomId) {
      return;
    }
    mobileWorkspaceActivatedRoomId.value = roomId;
    mobileViewerEntry.value = entry;
    mobileViewerOpen.value = true;
  }

  function handleMobileOpenFile(payload: { rootId: string; path: string }): void {
    openMobileViewer({
      rootId: payload.rootId,
      path: payload.path,
      viewKind: isPreviewablePath(payload.path) ? "preview" : "source",
      source: "browser",
    });
  }

  function handleMobileOpenDiff(payload: { rootId: string; path: string }): void {
    openMobileViewer({
      rootId: payload.rootId,
      path: payload.path,
      viewKind: "diff",
      source: "browser",
    });
  }

  function handleMobileOpenCommitDiff(payload: MobileOpenCommitDiffPayload): void {
    openMobileViewer({
      rootId: payload.rootId,
      path: payload.path,
      viewKind: "commit-diff",
      source: "browser",
      commitSha: payload.commitSha,
      commitShortSha: payload.commitShortSha,
      parentSha: payload.parentSha,
      parentIndex: payload.parentIndex,
      oldPath: payload.oldPath,
    });
  }

  async function handleOpenWorkspaceFile(payload: {
    path: string;
    line?: number;
    column?: number;
  }): Promise<void> {
    const roomId = currentRoomId.value;
    if (!roomId) {
      return;
    }

    cancelPendingWorkspaceLinkJump();
    const controller = new AbortController();
    workspaceLinkJumpController = controller;
    const seq = workspaceLinkJumpSeq;
    const preferredRootId = mobile.value
      ? resolveMobileWorkspaceRootId()
      : resolveChannelWorkspaceRootId();

    try {
      const result = await resolveWorkspaceFileLink({
        roomId,
        preferredRootId,
        path: payload.path,
        signal: controller.signal,
      });
      if (
        seq !== workspaceLinkJumpSeq ||
        currentRoomId.value !== roomId ||
        controller.signal.aborted
      ) {
        return;
      }

      if (result.kind === "resolved") {
        const viewKind =
          payload.line !== undefined
            ? "source"
            : isPreviewablePath(result.path)
              ? "preview"
              : "source";
        if (mobile.value) {
          openMobileViewer({
            rootId: result.rootId,
            path: result.path,
            viewKind,
            ...(payload.line !== undefined ? { line: payload.line } : {}),
            ...(payload.column !== undefined ? { column: payload.column } : {}),
            source: "chat",
            initialFileData: result.fileData,
          });
          return;
        }
        const needsDesktopActivation = desktopWorkspaceActivatedRoomId.value !== roomId;
        desktopWorkspaceActivatedRoomId.value = roomId;
        sidebarView.value = "files";
        if (needsDesktopActivation) {
          await nextTick();
          if (
            seq !== workspaceLinkJumpSeq ||
            currentRoomId.value !== roomId ||
            controller.signal.aborted
          ) {
            return;
          }
        }
        workspaceStore.openFile(result.rootId, result.path, {
          line: payload.line,
          column: payload.column,
          viewKind,
          initialFileData: result.fileData,
        });
        return;
      }

      if (result.kind === "ambiguous") {
        if (mobile.value) {
          mobileWorkspaceActivatedRoomId.value = roomId;
          activeMainTab.value = "files";
          await nextTick();
          if (
            seq !== workspaceLinkJumpSeq ||
            currentRoomId.value !== roomId ||
            controller.signal.aborted
          ) {
            return;
          }
          workspaceStore.applySearchResults(result.query, result.matches, false);
          mobileWorkspaceBrowserRef.value?.showSearchResults(result.query);
          toasts.info({ key: "workspace.link.multipleMatches" });
          return;
        }
        workbench.value?.expandNavigation();
        const needsDesktopActivation = desktopWorkspaceActivatedRoomId.value !== roomId;
        desktopWorkspaceActivatedRoomId.value = roomId;
        sidebarView.value = "files";
        if (needsDesktopActivation) {
          await nextTick();
          if (
            seq !== workspaceLinkJumpSeq ||
            currentRoomId.value !== roomId ||
            controller.signal.aborted
          ) {
            return;
          }
        }
        workspaceStore.applySearchResults(result.query, result.matches, false);
        void nextTick(() => {
          void workspaceSidebarRef.value?.focusSearch();
        });
        toasts.info({ key: "workspace.link.multipleMatches" });
        return;
      }

      if (result.kind === "not_found") {
        toasts.info({
          key: "workspace.link.notFound",
          params: { path: result.path || payload.path },
        });
        return;
      }

      toasts.error({
        key: "workspace.link.openFailed",
        params: { path: result.path || payload.path },
      });
    } catch (error) {
      if (controller.signal.aborted || isWorkspaceRequestCanceledError(error)) {
        return;
      }
      toasts.error({
        key: "workspace.link.openFailed",
        params: { path: payload.path },
      });
    } finally {
      if (workspaceLinkJumpController === controller) {
        workspaceLinkJumpController = null;
      }
    }
  }

  const workspaceLightboxImage = ref<LightboxImage | null>(null);
  const workspaceLightboxOpen = computed(() => workspaceLightboxImage.value !== null);
  const workspaceLightboxImages = computed<LightboxImage[]>(() =>
    workspaceLightboxImage.value ? [workspaceLightboxImage.value] : [],
  );

  function handlePreviewWorkspaceImage(payload: { src: string; alt: string }): void {
    const src = payload.src.trim();
    if (!src) {
      return;
    }
    workspaceLightboxImage.value = { src, alt: payload.alt };
  }

  function closeWorkspaceLightbox(): void {
    workspaceLightboxImage.value = null;
  }

  async function openExternalEditorTarget(payload: {
    rootId: string;
    channelId: string | null;
    relativePath: string | null;
    line?: number | null;
    column?: number | null;
  }): Promise<void> {
    const roomId = currentRoomId.value;
    if (!roomId || !canOpenLocalDesktopWorkspace.value) {
      return;
    }
    try {
      const result = await openWorkspaceInEditor({
        roomId,
        channelId: payload.channelId,
        rootId: payload.rootId,
        relativePath: payload.relativePath,
        line: payload.line ?? null,
        column: payload.column ?? null,
      });
      if (result.status !== "ok") {
        toasts.error({ key: resolveDesktopOpenErrorKey(result) });
      }
    } catch {
      toasts.error({ key: "desktopShell.openFailed" });
    }
  }

  async function handleOpenWorkspaceFileExternal(payload: {
    path: string;
    line?: number;
    column?: number;
  }): Promise<void> {
    const roomId = currentRoomId.value;
    if (!roomId || !canOpenLocalDesktopWorkspace.value) {
      return;
    }
    try {
      const result = await resolveWorkspaceFileLink({
        roomId,
        preferredRootId: resolveChannelWorkspaceRootId(),
        path: payload.path,
      });
      if (currentRoomId.value !== roomId) {
        return;
      }
      if (result.kind === "resolved") {
        await openExternalEditorTarget({
          rootId: result.rootId,
          channelId: currentChannelId.value ?? null,
          relativePath: result.path,
          line: payload.line ?? null,
          column: payload.column ?? null,
        });
        return;
      }
      if (result.kind === "ambiguous") {
        toasts.info({ key: "workspace.link.multipleMatches" });
        return;
      }
      if (result.kind === "not_found") {
        toasts.info({
          key: "workspace.link.notFound",
          params: { path: result.path || payload.path },
        });
        return;
      }
      toasts.error({
        key: "workspace.link.openFailed",
        params: { path: result.path || payload.path },
      });
    } catch (error) {
      if (isWorkspaceRequestCanceledError(error)) {
        return;
      }
      toasts.error({
        key: "workspace.link.openFailed",
        params: { path: payload.path },
      });
    }
  }

  async function handleOpenWorkspaceExternal(payload: WorkspaceExternalOpenPayload): Promise<void> {
    await openExternalEditorTarget({
      rootId: payload.rootId,
      channelId: payload.channelId,
      relativePath: payload.path || null,
      line: payload.line ?? null,
      column: payload.column ?? null,
    });
  }

  async function handleOpenWorkspaceExternalRoot(payload: {
    rootId: string;
    channelId: string | null;
  }): Promise<void> {
    await openExternalEditorTarget({
      rootId: payload.rootId,
      channelId: payload.channelId,
      relativePath: null,
    });
  }

  async function handleOpenWorkspaceExplorer(payload: WorkspaceLocalTargetPayload): Promise<void> {
    const roomId = currentRoomId.value;
    if (!roomId || !canOpenLocalDesktopWorkspace.value) {
      return;
    }
    try {
      const result = await openWorkspaceInExplorer(roomId, payload.channelId, {
        rootId: payload.rootId,
        relativePath: payload.relativePath ?? null,
      });
      if (result.status !== "ok") {
        toasts.error({ key: resolveDesktopOpenErrorKey(result) });
      }
    } catch {
      toasts.error({ key: "desktopShell.openFailed" });
    }
  }

  async function handleOpenWorkspaceTerminal(payload: WorkspaceLocalTargetPayload): Promise<void> {
    const roomId = currentRoomId.value;
    if (!roomId || !canOpenLocalDesktopWorkspace.value) {
      return;
    }
    try {
      const result = await openWorkspaceInTerminal(roomId, payload.channelId, {
        rootId: payload.rootId,
        relativePath: payload.relativePath ?? null,
      });
      if (result.status !== "ok") {
        toasts.error({ key: resolveDesktopOpenErrorKey(result) });
      }
    } catch {
      toasts.error({ key: "desktopShell.openFailed" });
    }
  }

  function handleQuoteWorkspacePath(path: string): void {
    if (isArchivedChannel.value) {
      return;
    }
    const formatted = formatWorkspacePathReference(path);
    if (!formatted) {
      return;
    }
    sidebarView.value = "channels";
    void composerFocus.focusInChat({ kind: "insertText", text: formatted });
  }

  function handleQuoteWorkspaceCommit(text: string): void {
    if (isArchivedChannel.value) {
      return;
    }
    const trimmed = text.trim();
    if (!trimmed) {
      return;
    }
    sidebarView.value = "channels";
    void composerFocus.focusInChat({ kind: "insertText", text: trimmed });
  }

  function handleSwitchChannelFromGitGraph(channelId: string): void {
    const trimmed = channelId.trim();
    if (!trimmed) {
      return;
    }
    sidebarView.value = "channels";
    void dataSync.selectChannel(trimmed);
  }

  function handleCreateWorktreeChannelFromGitGraph(payload: { baseBranch: string }): void {
    if (isDirectCurrentRoom.value) {
      return;
    }
    const baseBranch = payload.baseBranch.trim();
    mutations.openChannelCreate({
      useWorktree: true,
      ...(baseBranch ? { baseBranch } : {}),
    });
  }

  async function handleOpenGitGraphFromHeader(): Promise<void> {
    const roomId = currentRoomId.value;
    if (mobile.value || isDirectCurrentRoom.value || !roomId) {
      return;
    }
    const needsDesktopActivation = desktopWorkspaceActivatedRoomId.value !== roomId;
    desktopWorkspaceActivatedRoomId.value = roomId;
    sidebarView.value = "files";
    if (needsDesktopActivation) {
      await nextTick();
      if (currentRoomId.value !== roomId || mobile.value) {
        return;
      }
    }
    workspaceStore.openGitGraph();
  }

  function handleWorkspaceShortcuts(event: KeyboardEvent): void {
    if (
      !workbenchShortcutsEnabled() ||
      isShortcutRecording() ||
      hasBlockingModalOpen() ||
      event.isComposing ||
      event.repeat
    ) {
      return;
    }
    const isMac = isMacPlatform();
    const modPressed = isMac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
    if (
      modPressed &&
      !event.altKey &&
      !event.shiftKey &&
      (event.code === "KeyP" || event.key.toLowerCase() === "p")
    ) {
      event.preventDefault();
      event.stopPropagation();
      workbench.value?.expandNavigation();
      sidebarView.value = "files";
      void nextTick(() => {
        void workspaceSidebarRef.value?.focusSearch();
      });
      return;
    }
    if (
      event.altKey &&
      !event.ctrlKey &&
      !event.metaKey &&
      !event.shiftKey &&
      (event.code === "Digit3" || event.key === "3")
    ) {
      event.preventDefault();
      event.stopPropagation();
      sidebarView.value = "files";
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

  function pullRefreshLabel(phase: PullToRefreshPhase): string {
    return t(pullRefreshLabelKey(phase));
  }

  const { channelsPullRef, chatPullRef, tasksPullRef, channelsPull, chatPull, tasksPull } =
    useRoomPullRefresh({
      mobile: () => mobile.value,
      activeMainTab: () => activeMainTab.value,
      roomLoading: () => dataSync.loading.value,
      taskLoading: () => tasks.taskLoading.value,
      searchResultsOpen: () => search.resultsOpen.value,
      refreshRoom: async () => {
        await dataSync.loadRoom();
      },
      refreshTasks: async () => {
        await tasks.refreshTasks();
      },
    });

  const androidShare = useRoomAndroidShare({
    active: () => active.value,
    mobile: () => mobile.value,
    activeMainTab,
    currentRoomId: () => currentRoomId.value,
    currentChannelId: () => currentChannelId.value,
    hasSnapshot: () => Boolean(snapshot.value),
    isArchivedChannel: () => isArchivedChannel.value,
    closeMobileViewer,
    getComposer: () => composer.value,
    toasts,
  });

  onMounted(() => {
    mobileQuery.addEventListener("change", syncMobileViewport);
    window.addEventListener("keydown", handleWorkspaceShortcuts);
    void loadAppConfig();
    void dataSync.initialize();
    markWorkspaceFrameMounted();
    androidShare.start();
  });

  onActivated(() => {
    markWorkspaceFrameMounted();
  });

  onDeactivated(() => {
    cancelPendingWorkspaceLinkJump();
    closeWorkspaceLightbox();
    memberActivityStore.setActiveScope(null);
  });

  onBeforeUnmount(() => {
    cancelPendingWorkspaceLinkJump();
    closeWorkspaceLightbox();
    memberActivityStore.setActiveScope(null);
    mobileQuery.removeEventListener("change", syncMobileViewport);
    window.removeEventListener("keydown", handleWorkspaceShortcuts);
    androidShare.stop();
  });

  watch(currentRoomId, () => {
    closeWorkspaceLightbox();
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
    messageDelete.reset();
  });
</script>

<style scoped>
  .room-sidebar-shell {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  .room-sidebar-shell > .room-sidebar {
    flex: 1 1 0;
  }
  .archived-banner {
    flex-shrink: 0;
    min-width: 0;
    border-top: 1px solid hsl(var(--border));
    padding: 12px 20px 16px;
    background: hsl(var(--muted) / 0.25);
  }
  .archived-banner-inner {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    min-height: 40px;
    padding: 8px 12px;
    border: 1px solid hsl(var(--border));
    border-radius: 8px;
    background: hsl(var(--muted));
    color: hsl(var(--muted-foreground));
  }
  .archived-banner-icon {
    flex-shrink: 0;
    width: 16px;
    height: 16px;
  }
  .archived-banner-text {
    min-width: 0;
  }
  @container conversation (max-width: 600px) {
    .archived-banner {
      padding: 6px 12px;
    }
    .archived-banner-inner {
      border-radius: 6px;
    }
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
  .room-pull-refresh-indicator {
    display: flex;
    flex-shrink: 0;
    align-items: center;
    justify-content: center;
    gap: 6px;
    overflow: hidden;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    user-select: none;
  }
  .room-pull-refresh-icon {
    width: 14px;
    height: 14px;
    transition: transform 150ms ease;
  }
  .room-pull-refresh-icon.is-ready {
    transform: rotate(180deg);
  }
  .room-pull-refresh-icon.is-spinning {
    animation: room-pull-spin 0.9s linear infinite;
  }
  @keyframes room-pull-spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
