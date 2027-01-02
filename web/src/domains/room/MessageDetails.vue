<template>
  <aside class="message-details" :aria-label="panelLabel">
    <header class="room-panel-heading message-details-heading">
      <div
        v-if="!readonly && !directMode"
        class="detail-mode-tabs"
        role="tablist"
        :aria-label="t('sidebar.details')"
      >
        <button
          :id="detailsTabId"
          ref="detailsTabButton"
          type="button"
          role="tab"
          class="detail-mode-tab"
          :tabindex="effectiveDetailsTab === 'details' ? 0 : -1"
          :aria-selected="effectiveDetailsTab === 'details'"
          :aria-controls="detailsPanelId"
          :data-state="effectiveDetailsTab === 'details' ? 'active' : 'inactive'"
          @click="$emit('selectDetailsTab', 'details')"
          @keydown="onTabKeydown('details', $event)"
        >
          {{ t("room.details") }}
        </button>
        <button
          :id="queueTabId"
          ref="queueTabButton"
          type="button"
          role="tab"
          class="detail-mode-tab"
          :tabindex="effectiveDetailsTab === 'queue' ? 0 : -1"
          :aria-selected="effectiveDetailsTab === 'queue'"
          :aria-controls="detailsPanelId"
          :data-state="effectiveDetailsTab === 'queue' ? 'active' : 'inactive'"
          @click="$emit('selectDetailsTab', 'queue')"
          @keydown="onTabKeydown('queue', $event)"
        >
          {{ t("queue.title") }}
        </button>
      </div>
      <h2 v-else class="room-panel-title">{{ detailLabel }}</h2>
      <div class="detail-panel-actions">
        <AppTooltip :text="closeButtonLabel" :shortcut="collapseShortcutKeys">
          <button
            type="button"
            class="icon-button detail-panel-close"
            :aria-label="closeButtonLabel"
            :aria-keyshortcuts="collapseAriaKeyshortcuts"
            @click="$emit('collapse')"
          >
            <AppIcon name="close" />
          </button>
        </AppTooltip>
      </div>
    </header>
    <div
      :id="readonly || directMode ? undefined : detailsPanelId"
      :role="readonly || directMode ? undefined : 'tabpanel'"
      :aria-labelledby="
        readonly || directMode
          ? undefined
          : effectiveDetailsTab === 'queue'
            ? queueTabId
            : detailsTabId
      "
      class="message-details-content"
    >
      <slot v-if="effectiveDetailsTab === 'queue'" name="queue" />
      <template v-else-if="channel">
        <section
          class="message-detail-section detail-object-summary"
          :class="{ 'is-heading-deduped': readonly }"
        >
          <div v-if="!readonly || !channel.isDefault" class="detail-section-header">
            <h3 v-if="!readonly">{{ detailLabel }}</h3>
            <DropdownMenuRoot v-if="!readonly || !channel.isDefault" :modal="false">
              <DropdownMenuTrigger as-child>
                <button
                  type="button"
                  class="icon-button detail-more-button"
                  :disabled="busy"
                  :aria-label="
                    t('channel.manage', {
                      name: channel.isDefault ? t('channel.default') : channel.name,
                    })
                  "
                  :title="
                    t('channel.manage', {
                      name: channel.isDefault ? t('channel.default') : channel.name,
                    })
                  "
                >
                  <AppIcon name="more" />
                </button>
              </DropdownMenuTrigger>
              <DropdownMenuPortal>
                <DropdownMenuContent
                  class="room-switcher-menu"
                  :aria-label="
                    t('channel.manage', {
                      name: channel.isDefault ? t('channel.default') : channel.name,
                    })
                  "
                  side="bottom"
                  align="end"
                  :side-offset="4"
                  :collision-padding="12"
                >
                  <template v-if="channel.isDefault">
                    <DropdownMenuItem
                      class="room-menu-action"
                      :disabled="busy"
                      @select="$emit('exportChannel', channel)"
                    >
                      <AppIcon name="download" />{{ t("channel.exportMarkdown") }}
                    </DropdownMenuItem>
                    <template v-if="canOpenChannelWorkspace(channel)">
                      <DropdownMenuItem
                        class="room-menu-action"
                        :disabled="busy"
                        @select="handleOpenChannelExplorer(channel)"
                      >
                        <AppIcon name="folder-open" />{{ t("desktopShell.openInExplorer") }}
                      </DropdownMenuItem>
                      <DropdownMenuItem
                        class="room-menu-action"
                        :disabled="busy"
                        @select="handleOpenChannelTerminal(channel)"
                      >
                        <AppIcon name="terminal" />{{ t("desktopShell.openInTerminal") }}
                      </DropdownMenuItem>
                      <DropdownMenuItem
                        class="room-menu-action"
                        :disabled="busy"
                        @select="handleOpenChannelEditor(channel)"
                      >
                        <AppIcon name="external-link" />{{ t("externalEditor.openAction") }}
                      </DropdownMenuItem>
                    </template>
                    <DropdownMenuItem
                      class="room-menu-action room-menu-danger"
                      :disabled="busy"
                      @select="$emit('clearChannel', channel)"
                    >
                      <AppIcon name="eraser" />{{ t("channel.clear") }}
                    </DropdownMenuItem>
                  </template>
                  <template v-else-if="readonly || channel.status === 'archived'">
                    <DropdownMenuItem
                      class="room-menu-action"
                      :disabled="busy"
                      @select="$emit('editChannel', channel)"
                    >
                      <AppIcon name="edit" />{{ t("common.edit") }}
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      class="room-menu-action"
                      :disabled="busy"
                      @select="$emit('exportChannel', channel)"
                    >
                      <AppIcon name="download" />{{ t("channel.exportMarkdown") }}
                    </DropdownMenuItem>
                    <template v-if="canOpenChannelWorkspace(channel)">
                      <DropdownMenuItem
                        class="room-menu-action"
                        :disabled="busy"
                        @select="handleOpenChannelExplorer(channel)"
                      >
                        <AppIcon name="folder-open" />{{ t("desktopShell.openInExplorer") }}
                      </DropdownMenuItem>
                      <DropdownMenuItem
                        class="room-menu-action"
                        :disabled="busy"
                        @select="handleOpenChannelTerminal(channel)"
                      >
                        <AppIcon name="terminal" />{{ t("desktopShell.openInTerminal") }}
                      </DropdownMenuItem>
                      <DropdownMenuItem
                        class="room-menu-action"
                        :disabled="busy"
                        @select="handleOpenChannelEditor(channel)"
                      >
                        <AppIcon name="external-link" />{{ t("externalEditor.openAction") }}
                      </DropdownMenuItem>
                    </template>
                    <DropdownMenuItem
                      class="room-menu-action"
                      :disabled="busy"
                      @select="$emit('unarchiveChannel', channel)"
                    >
                      <AppIcon name="refresh" />{{ t("channel.restoreAction") }}
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      class="room-menu-action room-menu-danger"
                      :disabled="busy"
                      @select="$emit('deleteChannel', channel)"
                    >
                      <AppIcon name="trash" />{{ t("common.delete") }}
                    </DropdownMenuItem>
                  </template>
                  <template v-else>
                    <DropdownMenuItem
                      class="room-menu-action"
                      :disabled="busy"
                      @select="$emit('editChannel', channel)"
                    >
                      <AppIcon name="edit" />{{ t("common.edit") }}
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      class="room-menu-action"
                      :disabled="busy"
                      @select="$emit('exportChannel', channel)"
                    >
                      <AppIcon name="download" />{{ t("channel.exportMarkdown") }}
                    </DropdownMenuItem>
                    <template v-if="canOpenChannelWorkspace(channel)">
                      <DropdownMenuItem
                        class="room-menu-action"
                        :disabled="busy"
                        @select="handleOpenChannelExplorer(channel)"
                      >
                        <AppIcon name="folder-open" />{{ t("desktopShell.openInExplorer") }}
                      </DropdownMenuItem>
                      <DropdownMenuItem
                        class="room-menu-action"
                        :disabled="busy"
                        @select="handleOpenChannelTerminal(channel)"
                      >
                        <AppIcon name="terminal" />{{ t("desktopShell.openInTerminal") }}
                      </DropdownMenuItem>
                      <DropdownMenuItem
                        class="room-menu-action"
                        :disabled="busy"
                        @select="handleOpenChannelEditor(channel)"
                      >
                        <AppIcon name="external-link" />{{ t("externalEditor.openAction") }}
                      </DropdownMenuItem>
                    </template>
                    <DropdownMenuItem
                      v-if="canArchiveChannel(channel, channelId)"
                      class="room-menu-action"
                      :disabled="busy"
                      @select="$emit('archiveChannel', channel)"
                    >
                      <AppIcon name="archive" />{{ t("channel.archive") }}
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      class="room-menu-action"
                      :disabled="busy"
                      @select="$emit('clearChannel', channel)"
                    >
                      <AppIcon name="eraser" />{{ t("channel.clear") }}
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      class="room-menu-action room-menu-danger"
                      :disabled="busy"
                      @select="$emit('deleteChannel', channel)"
                    >
                      <AppIcon name="trash" />{{ t("common.delete") }}
                    </DropdownMenuItem>
                  </template>
                </DropdownMenuContent>
              </DropdownMenuPortal>
            </DropdownMenuRoot>
          </div>
          <dl class="detail-message-meta">
            <dt>{{ t("details.name") }}</dt>
            <dd class="detail-channel-name">
              <span>{{ channel.isDefault ? t("channel.default") : channel.name }}</span>
              <AppTooltip v-if="isWorktreeChannel(channel)" :text="channelWorktreeTooltip(channel)">
                <span
                  class="detail-channel-worktree"
                  :tabindex="channelWorktreeTooltip(channel) ? 0 : undefined"
                >
                  <AppIcon :name="channelIconName(channel)" />
                </span>
              </AppTooltip>
            </dd>
            <dt>{{ t("details.description") }}</dt>
            <dd>{{ channel.description }}</dd>
            <template v-if="readonly || channel.status === 'archived'">
              <dt>{{ t("channel.archived") }}</dt>
              <dd>
                <time v-if="channel.archivedAt" :datetime="channel.archivedAt">{{
                  formatDateTime(channel.archivedAt)
                }}</time
                ><span v-else>{{ t("channel.readonly") }}</span>
              </dd>
            </template>
            <template v-if="isWorktreeChannel(channel)">
              <dt>{{ t("details.workingPath") }}</dt>
              <dd class="detail-channel-working-path">
                <AppTooltip :text="channelWorktreeTooltip(channel)">
                  <span :tabindex="channelWorktreeTooltip(channel) ? 0 : undefined">{{
                    channel.workingPath
                  }}</span>
                </AppTooltip>
              </dd>
              <template v-if="channel.branch?.trim()">
                <dt>{{ t("details.branch") }}</dt>
                <dd class="detail-channel-working-path">
                  <AppTooltip :text="channel.branch">
                    <span tabindex="0">{{ channel.branch }}</span>
                  </AppTooltip>
                </dd>
              </template>
              <template v-if="channel.baseBranch?.trim()">
                <dt>{{ t("details.baseBranch") }}</dt>
                <dd class="detail-channel-working-path">
                  <AppTooltip :text="channel.baseBranch">
                    <span tabindex="0">{{ channel.baseBranch }}</span>
                  </AppTooltip>
                </dd>
              </template>
            </template>
          </dl>
        </section>
      </template>
      <template v-else-if="member">
        <section
          class="message-detail-section detail-object-summary"
          :class="{ 'is-heading-deduped': readonly }"
        >
          <div v-if="!readonly || !member.deletedAt" class="detail-section-header">
            <h3 v-if="!readonly">{{ detailLabel }}</h3>
            <DropdownMenuRoot
              v-if="!member.deletedAt"
              :modal="false"
              @update:open="handleMemberMenuOpenChange"
            >
              <DropdownMenuTrigger as-child>
                <button
                  type="button"
                  class="icon-button detail-more-button"
                  :disabled="busy"
                  :aria-label="
                    t('sidebar.manageMember', { name: displayMemberName(member, member.id) })
                  "
                  :title="t('sidebar.manageMember', { name: displayMemberName(member, member.id) })"
                >
                  <AppIcon name="more" />
                </button>
              </DropdownMenuTrigger>
              <DropdownMenuPortal>
                <DropdownMenuContent
                  class="room-switcher-menu"
                  :aria-label="
                    t('sidebar.manageMember', { name: displayMemberName(member, member.id) })
                  "
                  side="bottom"
                  align="end"
                  :side-offset="4"
                  :collision-padding="12"
                  @close-auto-focus="handleMemberMenuCloseAutoFocus"
                >
                  <DropdownMenuItem
                    v-if="!readonly && member.kind === 'agent'"
                    class="room-menu-action"
                    @select="handleMessageMember(member)"
                  >
                    <AppIcon name="chat" />{{ t("sidebar.sendMessage") }}
                  </DropdownMenuItem>
                  <template v-if="!readonly && member.kind === 'agent'">
                    <DropdownMenuItem
                      v-for="action in primaryMemberActions"
                      :key="action.key"
                      class="room-menu-action"
                      :class="{ 'room-menu-danger': action.tone === 'destructive' }"
                      :disabled="action.disabled"
                      @select="action.onClick"
                    >
                      <AppSpinner v-if="action.loading" />
                      <AppIcon v-else :name="action.icon" />
                      <span>{{ action.label }}</span>
                    </DropdownMenuItem>
                  </template>
                  <DropdownMenuItem
                    class="room-menu-action"
                    @select="handleFilterMemberMessages(member)"
                  >
                    <AppIcon name="search" />{{ t("sidebar.filterMessages") }}
                  </DropdownMenuItem>
                  <template v-if="!readonly && member.kind === 'agent'">
                    <DropdownMenuItem
                      v-for="action in secondaryMemberActions"
                      :key="action.key"
                      class="room-menu-action"
                      :class="{ 'room-menu-danger': action.tone === 'destructive' }"
                      :disabled="action.disabled"
                      @select="action.onClick"
                    >
                      <AppSpinner v-if="action.loading" />
                      <AppIcon v-else :name="action.icon" />
                      <span>{{ action.label }}</span>
                    </DropdownMenuItem>
                  </template>
                </DropdownMenuContent>
              </DropdownMenuPortal>
            </DropdownMenuRoot>
          </div>
          <dl class="detail-message-meta">
            <dt>{{ t("details.name") }}</dt>
            <dd>
              <MemberRecipientButton
                :member="member"
                :session-name="sessionName(member)"
                :runtime="sessionRuntime(member)"
                :disabled="busy"
                @select="$emit('selectMember', $event)"
              />
            </dd>
            <template v-if="!readonly && member.kind === 'agent'">
              <dt>{{ t("queue.status") }}</dt>
              <dd>
                <span
                  class="detail-presence"
                  :data-presence="memberStatusView.presence"
                  :aria-busy="memberStatusView.pending || undefined"
                >
                  <AppSpinner v-if="memberStatusView.pending" class="detail-presence-spinner" />
                  {{ t(memberStatusView.labelKey) }}
                </span>
                <p
                  v-if="memberStatusHint"
                  class="detail-presence-hint"
                  :class="{ 'is-external': isExternalMember(member) }"
                >
                  {{ memberStatusHint }}
                </p>
              </dd>
              <template v-if="isExternalMember(member)">
                <dt>{{ t("details.hostingMode") }}</dt>
                <dd>{{ t("member.hostingMode.external") }}</dd>
                <dt>{{ t("details.lastExternalSeenAt") }}</dt>
                <dd :class="{ 'detail-meta-muted': !member.lastExternalSeenAt }">
                  <time v-if="member.lastExternalSeenAt" :datetime="member.lastExternalSeenAt">
                    {{ formatDateTime(member.lastExternalSeenAt) }}
                  </time>
                  <span v-else>{{ t("member.externalLastSeenNever") }}</span>
                </dd>
              </template>
            </template>
          </dl>
        </section>
        <section v-if="member.kind === 'agent'" class="message-detail-section">
          <h3>{{ memberRuntimeHeading(member) }}</h3>
          <dl class="detail-message-meta">
            <dt>{{ t("details.codex") }}</dt>
            <dd
              class="detail-session-name"
              :title="sessionName(member) ?? t('member.sessionUnavailable')"
            >
              {{ sessionName(member) ?? t("member.sessionUnavailable") }}
            </dd>
            <template v-if="member.sessionId">
              <dt>{{ t("models.label") }}</dt>
              <dd
                :class="{ 'detail-meta-muted': memberModelSummary.model.state !== 'value' }"
                :title="memberModelSummary.model.title"
              >
                {{ memberModelText }}
              </dd>
              <dt>{{ t("models.reasoningEffort") }}</dt>
              <dd
                :class="{
                  'detail-meta-muted': memberModelSummary.reasoningEffort.state !== 'value',
                }"
                :title="memberModelSummary.reasoningEffort.title"
              >
                {{ memberReasoningEffortText }}
              </dd>
              <dt>{{ t("details.codexSessionId") }}</dt>
              <dd class="detail-copyable-id">
                <AppTooltip :text="member.sessionId">
                  <span tabindex="0">{{ member.sessionId }}</span>
                </AppTooltip>
                <button
                  type="button"
                  class="icon-button"
                  :aria-label="t('details.copyCodexId')"
                  :title="t('details.copyCodexId')"
                  @click="copyCodexId(member.sessionId)"
                >
                  <AppIcon name="copy" />
                </button>
              </dd>
              <template
                v-if="!readonly && !isExternalMember(member) && canOpenMemberActivity(member)"
              >
                <dt>{{ t("terminal.label") }}</dt>
                <dd>
                  <button
                    type="button"
                    class="text-link text-link-caption"
                    :aria-label="t('terminal.openMember', { name: member.name })"
                    :title="t('terminal.openMember', { name: member.name })"
                    @click="$emit('openActivity', member)"
                  >
                    {{ t("terminal.view") }}
                  </button>
                </dd>
              </template>
            </template>
          </dl>
        </section>
        <section v-if="member.kind === 'agent' && member.sessionId" class="message-detail-section">
          <h3>{{ t("details.joinedChannels") }}</h3>
          <ul
            v-if="memberBoundChannels.length"
            class="detail-channel-list"
            :aria-label="t('details.joinedChannels')"
          >
            <li v-for="bound in memberBoundChannels" :key="bound.id" class="detail-channel-item">
              <AppIcon :name="channelIconName(bound)" class="detail-channel-item-icon" />
              <template v-if="bound.id === channelId">
                <AppTooltip :text="boundChannelLabel(bound)">
                  <span class="detail-channel-item-name" tabindex="0">
                    {{ boundChannelLabel(bound) }}
                  </span>
                </AppTooltip>
                <span class="detail-channel-current">{{ t("details.currentChannel") }}</span>
              </template>
              <AppTooltip v-else :text="t('channel.switch', { name: boundChannelLabel(bound) })">
                <button
                  type="button"
                  class="text-link text-link-caption detail-channel-item-link"
                  :disabled="busy"
                  :aria-label="t('channel.switch', { name: boundChannelLabel(bound) })"
                  @click="$emit('selectChannel', bound.id)"
                >
                  {{ boundChannelLabel(bound) }}
                </button>
              </AppTooltip>
            </li>
          </ul>
          <p v-else class="detail-empty">{{ t("details.noJoinedChannels") }}</p>
        </section>
      </template>
      <template v-else-if="group || rootGroup">
        <section
          class="message-detail-section detail-object-summary"
          :class="{ 'is-heading-deduped': readonly }"
        >
          <div v-if="!readonly" class="detail-section-header">
            <h3>{{ detailLabel }}</h3>
            <DropdownMenuRoot
              v-if="!readonly"
              :modal="false"
              @update:open="handleMemberMenuOpenChange"
            >
              <DropdownMenuTrigger as-child>
                <button
                  type="button"
                  class="icon-button detail-more-button"
                  :disabled="busy"
                  :aria-label="t('sidebar.manageGroup', { name: folderDisplayName })"
                  :title="t('sidebar.manageGroup', { name: folderDisplayName })"
                >
                  <AppIcon name="more" />
                </button>
              </DropdownMenuTrigger>
              <DropdownMenuPortal>
                <DropdownMenuContent
                  class="room-switcher-menu"
                  :aria-label="t('sidebar.manageGroup', { name: folderDisplayName })"
                  side="bottom"
                  align="end"
                  :side-offset="4"
                  :collision-padding="12"
                  @close-auto-focus="handleMemberMenuCloseAutoFocus"
                >
                  <DropdownMenuItem
                    v-if="group"
                    class="room-menu-action"
                    :disabled="busy"
                    @select="handleMessageGroup(group)"
                  >
                    <AppIcon name="chat" />{{ t("sidebar.sendMessage") }}
                  </DropdownMenuItem>
                  <DropdownMenuItem
                    class="room-menu-action"
                    :disabled="busy"
                    @select="$emit('addMemberToGroup', group ?? null)"
                  >
                    <AppIcon name="plus" />{{ t("sidebar.addMember") }}
                  </DropdownMenuItem>
                  <DropdownMenuItem
                    class="room-menu-action"
                    :disabled="
                      busy || batchClosingSessions || folderClosableSessionMembers.length === 0
                    "
                    @select="handleCloseFolderSessions"
                  >
                    <AppSpinner v-if="batchClosingSessions" />
                    <AppIcon v-else name="power" />
                    <span>{{ folderCloseSessionsLabel }}</span>
                  </DropdownMenuItem>
                  <DropdownMenuItem
                    class="room-menu-action"
                    :disabled="busy || batchResuming || folderResumableMembers.length === 0"
                    @select="handleResumeFolderMembers"
                  >
                    <AppSpinner v-if="batchResuming" />
                    <AppIcon v-else name="refresh" />
                    <span>{{ folderResumeLabel }}</span>
                  </DropdownMenuItem>
                  <template v-if="group">
                    <DropdownMenuItem
                      class="room-menu-action"
                      :disabled="busy"
                      @select="$emit('editGroup', group)"
                    >
                      <AppIcon name="edit" />{{ t("groups.edit") }}
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      class="room-menu-action room-menu-danger"
                      :disabled="busy"
                      @select="$emit('deleteGroup', group)"
                    >
                      <AppIcon name="trash" />{{ t("common.delete") }}
                    </DropdownMenuItem>
                  </template>
                </DropdownMenuContent>
              </DropdownMenuPortal>
            </DropdownMenuRoot>
          </div>
          <dl class="detail-message-meta">
            <dt>{{ t("details.name") }}</dt>
            <dd>{{ folderDisplayName }}</dd>
          </dl>
        </section>
      </template>
      <template v-else-if="message">
        <section v-if="sender || isSystemNotice" class="message-detail-section">
          <div class="detail-section-header">
            <h3>{{ t("queue.message") }}</h3>
            <DropdownMenuRoot :modal="false">
              <DropdownMenuTrigger as-child>
                <button
                  type="button"
                  class="icon-button detail-more-button"
                  :disabled="busy"
                  :aria-label="t('details.manageMessage', { seq: message.seq })"
                  :title="t('details.manageMessage', { seq: message.seq })"
                >
                  <AppIcon name="more" />
                </button>
              </DropdownMenuTrigger>
              <DropdownMenuPortal>
                <DropdownMenuContent
                  class="room-switcher-menu"
                  :aria-label="t('details.manageMessage', { seq: message.seq })"
                  side="bottom"
                  align="end"
                  :side-offset="4"
                  :collision-padding="12"
                >
                  <DropdownMenuItem
                    class="room-menu-action"
                    :disabled="busy"
                    @select="$emit('exportMessage', message)"
                  >
                    <AppIcon name="download" />{{ t("channel.exportMarkdown") }}
                  </DropdownMenuItem>
                  <DropdownMenuItem
                    v-if="!readonly"
                    class="room-menu-action room-menu-danger"
                    :disabled="busy"
                    @select="$emit('deleteMessage', message)"
                  >
                    <AppIcon name="trash" />{{ t("common.delete") }}
                  </DropdownMenuItem>
                </DropdownMenuContent>
              </DropdownMenuPortal>
            </DropdownMenuRoot>
          </div>
          <dl class="detail-message-meta">
            <dt>{{ t("details.sequence") }}</dt>
            <dd>#{{ message.seq }}</dd>
            <template v-if="isSystemNotice">
              <dt>{{ t("details.systemNotice") }}</dt>
              <dd>{{ systemNoticeText }}</dd>
            </template>
            <template v-else-if="sender">
              <dt>{{ t("details.sender") }}</dt>
              <dd>
                <MemberIdentity
                  v-if="directMode"
                  :member="sender"
                  :session-name="sessionName(sender)"
                  :runtime="sessionRuntime(sender)"
                  :show-external-badge="false"
                />
                <MemberRecipientButton
                  v-else
                  :member="sender"
                  :session-name="sessionName(sender)"
                  :runtime="sessionRuntime(sender)"
                  :disabled="busy"
                  @select="$emit('selectMember', $event)"
                />
              </dd>
            </template>
            <template v-if="sourceChannel">
              <dt>{{ t("details.sourceChannel") }}</dt>
              <dd>
                <button
                  v-if="sourceChannel.navigable"
                  type="button"
                  class="text-link text-link-caption detail-channel-item-link"
                  :disabled="busy"
                  :aria-label="t('channel.switch', { name: sourceChannel.label })"
                  @click="$emit('selectChannel', sourceChannel.id)"
                >
                  {{ sourceChannel.label }}
                </button>
                <span v-else>{{ sourceChannel.label }}</span>
              </dd>
            </template>
            <dt>{{ t("details.sentAt") }}</dt>
            <dd>
              <time :datetime="message.createdAt">{{ formatDateTime(message.createdAt) }}</time>
            </dd>
          </dl>
        </section>
        <section v-if="!directMode && dispatchRows.length" class="message-detail-section">
          <h3>{{ t("sidebar.members") }}</h3>
          <table class="dispatch-table" :aria-label="t('sidebar.members')">
            <thead>
              <tr>
                <th scope="col">{{ t("details.name") }}</th>
                <th scope="col">{{ t("queue.status") }}</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="{ member: recipient, stage, error } in dispatchRows" :key="recipient.id">
                <td>
                  <MemberRecipientButton
                    :member="recipient"
                    :session-name="sessionName(recipient)"
                    :runtime="sessionRuntime(recipient)"
                    :disabled="busy"
                    @select="$emit('selectMember', $event)"
                  />
                </td>
                <td>
                  <AppTooltip v-if="error" :text="t('delivery.diagnostic', { error })">
                    <span class="delivery-stage dispatch-diagnostic" tabindex="0">
                      {{ stage ? t(`delivery.${stage}`) : "-" }}
                    </span>
                  </AppTooltip>
                  <span v-else class="delivery-stage">{{
                    stage ? t(`delivery.${stage}`) : "-"
                  }}</span>
                </td>
              </tr>
            </tbody>
          </table>
        </section>
      </template>
      <p v-else class="detail-empty">{{ t("details.empty") }}</p>
    </div>
  </aside>
</template>

<script setup lang="ts">
  import { copyText } from "@/utils/clipboard";
  import {
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed, onBeforeUnmount, onMounted, ref, useId } from "vue";

  import AppIcon from "@/components/AppIcon.vue";
  import { formatDirectSwitchNotice } from "@/domains/direct/directModelSelection";
  import MemberIdentity from "@/domains/room/MemberIdentity.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import {
    channelIconName,
    channelWorktreeTooltip,
    isWorktreeChannel,
  } from "@/domains/channel/channelDisplay";
  import { canArchiveChannel } from "@/domains/channel/useChannelArchive";
  import MemberRecipientButton from "@/domains/room/MemberRecipientButton.vue";
  import { deliveryStage } from "@/domains/room/deliveryStage";
  import { useI18n } from "vue-i18n";
  import { useMemberDisplayName } from "@/domains/room/memberDisplayName";
  import {
    memberSessionJoinedChannels,
    memberSessionName,
    memberSessionRuntime,
  } from "@/domains/room/memberSessionName";
  import {
    buildMemberRowActions,
    resolveMemberStatusView,
    type MemberRowActionKey,
  } from "@/domains/room/memberSidebarAction";
  import { isExternalMember, resolveMemberStatusHint } from "@/domains/room/memberStatusHint";
  import {
    buildPanelTree,
    collectFolderMembers,
    findPanelTreeNode,
    groupNodeKey,
  } from "@/domains/room/memberTree";
  import { orderResourceIds } from "@/domains/room/orderResourceIds";
  import { isResumableMember } from "@/domains/room/useMemberResume";
  import { isClosableSessionMember } from "@/domains/room/useMemberSessionClose";
  import {
    describeMemberModel,
    isModelEligibleMember,
    useSessionModels,
  } from "@/domains/room/useSessionModels";
  import { isAndroidShell } from "@/services/capacitorShell";
  import type { Channel } from "@/services/channelApi";
  import {
    canOpenLocalDesktopWorkspace,
    openWorkspaceInEditor,
    openWorkspaceInExplorer,
    openWorkspaceInTerminal,
    type DesktopWorkspaceOpenResult,
  } from "@/services/desktopShellUx";
  import { formatAriaKeyshortcuts, formatShortcutKeys } from "@/services/keyboardShortcuts";
  import { canOpenMemberActivity } from "@/services/memberTerminal";
  import type {
    Member,
    MemberGroup,
    RoomMessage,
    Session,
    SessionChannel,
  } from "@/services/roomApi";
  import { RUNTIME_REGISTRY } from "@/services/runtimeRegistry";
  import { useToastsStore } from "@/stores/toasts";
  import { formatDateTime } from "@/utils/time";

  const props = withDefaults(
    defineProps<{
      readonly?: boolean;
      directMode?: boolean;
      drawer?: boolean;
      detailsTab?: "details" | "queue";
      roomId: string;
      channelId: string;
      message?: RoomMessage;
      channel?: Channel;
      member?: Member;
      group?: MemberGroup;
      rootGroup?: boolean;
      channels?: Channel[];
      members: Member[];
      groups?: MemberGroup[];
      treeOrder?: string[];
      sessions: Session[];
      interruptingMemberIds?: string[];
      resumingMemberIds?: string[];
      closingSessionMemberIds?: string[];
      batchResuming?: boolean;
      batchClosingSessions?: boolean;
      busy?: boolean;
    }>(),
    {
      drawer: false,
      directMode: false,
      detailsTab: "details",
      message: undefined,
      channel: undefined,
      member: undefined,
      group: undefined,
      channels: () => [],
      groups: () => [],
      treeOrder: () => [],
      interruptingMemberIds: () => [],
      resumingMemberIds: () => [],
      closingSessionMemberIds: () => [],
      batchResuming: false,
      batchClosingSessions: false,
      busy: false,
    },
  );
  const { t } = useI18n();
  const displayMemberName = useMemberDisplayName();
  const effectiveDetailsTab = computed(() =>
    props.readonly || props.directMode ? "details" : props.detailsTab,
  );
  const toasts = useToastsStore();
  const mobileQuery =
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia("(max-width: 720px)")
      : undefined;
  const mobile = ref(mobileQuery?.matches ?? false);
  const closeButtonLabel = computed(() =>
    props.drawer || mobile.value ? t("common.close") : t("sidebar.collapseRight"),
  );
  const desktopShortcutsEnabled = computed(() => !mobile.value && !isAndroidShell());
  const collapseShortcutKeys = computed(() =>
    desktopShortcutsEnabled.value ? formatShortcutKeys("toggle-right-panel") : [],
  );
  const collapseAriaKeyshortcuts = computed(() =>
    desktopShortcutsEnabled.value ? formatAriaKeyshortcuts("toggle-right-panel") : undefined,
  );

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

  function canOpenChannelWorkspace(channel: Channel): boolean {
    const roomId = channel.roomId || props.roomId;
    return (
      canOpenLocalDesktopWorkspace.value &&
      !mobile.value &&
      Boolean(roomId) &&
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
    const roomId = channel.roomId || props.roomId;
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

  function handleOpenChannelEditor(channel: Channel): void {
    void openChannelWorkspace(channel, (roomId, channelId) =>
      openWorkspaceInEditor({ roomId, channelId: channelId ?? null }),
    );
  }
  const memberStatusHint = computed(() =>
    props.member ? resolveMemberStatusHint(props.member, t) : undefined,
  );
  const modelMember = computed(() =>
    isModelEligibleMember(props.member) ? props.member : undefined,
  );
  const { catalog: memberModelCatalog, loading: memberModelLoading } = useSessionModels(
    () => props.roomId,
    () => props.channelId,
    () => (props.readonly ? undefined : modelMember.value),
    { notifyOnReadError: false },
  );
  const memberModelSummary = computed(() =>
    describeMemberModel({
      eligible: Boolean(modelMember.value),
      loading: memberModelLoading.value,
      catalog: memberModelCatalog.value,
    }),
  );
  const memberModelText = computed(() => {
    const model = memberModelSummary.value.model;
    if (model.state === "loading") {
      return t("common.loading");
    }
    return model.state === "value" && model.value ? model.value : t("models.unknown");
  });
  const memberReasoningEffortText = computed(() => {
    const effort = memberModelSummary.value.reasoningEffort;
    if (effort.state === "loading") {
      return t("common.loading");
    }
    if (effort.state === "none") {
      return "-";
    }
    if (effort.state === "value" && effort.value) {
      return effort.value;
    }
    return t("models.unknown");
  });
  const emit = defineEmits<{
    selectDetailsTab: [tab: "details" | "queue"];
    collapse: [];
    deleteChannel: [channel: Channel];
    editChannel: [channel: Channel];
    exportChannel: [channel: Channel];
    archiveChannel: [channel: Channel];
    clearChannel: [channel: Channel];
    unarchiveChannel: [channel: Channel];
    toggleHostingMode: [member: Member];
    editMember: [member: Member];
    openActivity: [member: Member];
    messageMember: [member: Member];
    filterMemberMessages: [member: Member];
    interruptMember: [member: Member];
    resumeMember: [member: Member];
    closeMemberSession: [member: Member];
    messageGroup: [group: MemberGroup];
    addMemberToGroup: [group: MemberGroup | null];
    closeMemberSessions: [members: Member[]];
    resumeMembers: [members: Member[]];
    editGroup: [group: MemberGroup];
    deleteGroup: [group: MemberGroup];
    selectChannel: [channelId: string];
    selectMember: [memberId: string];
    deleteMember: [member: Member];
    exportMessage: [message: RoomMessage];
    deleteMessage: [message: RoomMessage];
  }>();

  let skipMemberMenuCloseAutoFocus = false;

  function handleMemberMenuOpenChange(open: boolean): void {
    if (open) {
      skipMemberMenuCloseAutoFocus = false;
    }
  }

  function handleMemberMenuCloseAutoFocus(event: Event): void {
    if (!skipMemberMenuCloseAutoFocus) {
      return;
    }
    skipMemberMenuCloseAutoFocus = false;
    event.preventDefault();
  }

  function handleMessageMember(target: Member): void {
    skipMemberMenuCloseAutoFocus = true;
    emit("messageMember", target);
  }

  function handleFilterMemberMessages(target: Member): void {
    skipMemberMenuCloseAutoFocus = true;
    emit("filterMemberMessages", target);
  }

  function handleMessageGroup(target: MemberGroup): void {
    skipMemberMenuCloseAutoFocus = true;
    emit("messageGroup", target);
  }

  const folderDisplayName = computed(() =>
    props.group ? props.group.name : t("sidebar.allMembers"),
  );
  const activeAgents = computed(() =>
    props.members.filter((item) => item.kind === "agent" && !item.deletedAt),
  );
  const folderMembers = computed(() => {
    if (!props.group && !props.rootGroup) {
      return [];
    }
    const tree = buildPanelTree(props.groups, activeAgents.value, props.treeOrder);
    const key = props.group ? groupNodeKey(props.group.id) : "root";
    const node = findPanelTreeNode(tree, key);
    if (!node || node.kind === "member") {
      return [];
    }
    return collectFolderMembers(node);
  });
  const folderClosableSessionMembers = computed(() =>
    folderMembers.value.filter(isClosableSessionMember),
  );
  const folderCloseSessionsLabel = computed(() =>
    props.batchClosingSessions ? t("sidebar.closingSessions") : t("sidebar.closeAllSessions"),
  );

  function handleCloseFolderSessions(): void {
    if (!folderClosableSessionMembers.value.length) {
      return;
    }
    emit("closeMemberSessions", folderClosableSessionMembers.value);
  }

  const folderResumableMembers = computed(() => folderMembers.value.filter(isResumableMember));
  const folderResumeLabel = computed(() =>
    props.batchResuming ? t("sidebar.resumingMembers") : t("sidebar.resumeOfflineMembers"),
  );

  function handleResumeFolderMembers(): void {
    if (!folderResumableMembers.value.length) {
      return;
    }
    emit("resumeMembers", folderResumableMembers.value);
  }

  const memberStatusView = computed(() =>
    props.member
      ? resolveMemberStatusView(
          props.member,
          props.resumingMemberIds,
          props.interruptingMemberIds,
          props.closingSessionMemberIds,
        )
      : { presence: "unknown" as const, pending: false, labelKey: "sidebar.unknown" },
  );

  function triggerMemberAction(key: MemberRowActionKey, target: Member): void {
    switch (key) {
      case "activity":
        emit("openActivity", target);
        return;
      case "interrupt":
        emit("interruptMember", target);
        return;
      case "toggleHostingMode":
        emit("toggleHostingMode", target);
        return;
      case "edit":
        emit("editMember", target);
        return;
      case "resume":
        emit("resumeMember", target);
        return;
      case "closeSession":
        emit("closeMemberSession", target);
        return;
      case "delete":
        emit("deleteMember", target);
    }
  }

  const memberActions = computed(() => {
    const target = props.member;
    if (!target) {
      return [];
    }
    return buildMemberRowActions(target, {
      busy: props.busy,
      resumingMemberIds: props.resumingMemberIds,
      interruptingMemberIds: props.interruptingMemberIds,
      closingSessionMemberIds: props.closingSessionMemberIds,
    }).map((action) => ({
      ...action,
      label: t(action.labelKey),
      onClick: () => triggerMemberAction(action.key, target),
    }));
  });
  const primaryMemberActions = computed(() =>
    memberActions.value.filter((action) => action.key === "activity"),
  );
  const secondaryMemberActions = computed(() =>
    memberActions.value.filter((action) => action.key !== "activity"),
  );
  const tabIdPrefix = useId();
  const detailsTabId = `${tabIdPrefix}-details-tab`;
  const queueTabId = `${tabIdPrefix}-queue-tab`;
  const detailsPanelId = `${tabIdPrefix}-panel`;
  const detailsTabButton = ref<HTMLButtonElement>();
  const queueTabButton = ref<HTMLButtonElement>();

  function onTabKeydown(current: "details" | "queue", event: KeyboardEvent): void {
    if (props.readonly || props.directMode) {
      return;
    }
    let next: "details" | "queue" | undefined;
    if (event.key === "ArrowRight" || event.key === "ArrowLeft") {
      next = current === "details" ? "queue" : "details";
    } else if (event.key === "Home") {
      next = "details";
    } else if (event.key === "End") {
      next = "queue";
    }
    if (!next || next === current) {
      return;
    }
    event.preventDefault();
    emit("selectDetailsTab", next);
    (next === "details" ? detailsTabButton : queueTabButton).value?.focus();
  }

  function sessionName(member: Pick<Member, "id">): string | undefined {
    return memberSessionName(member, props.members, props.sessions);
  }

  function sessionRuntime(member: Pick<Member, "id">) {
    return memberSessionRuntime(member, props.members, props.sessions);
  }

  function memberRuntimeHeading(member: Member): string {
    const session = props.sessions.find((item) => item.id === member.sessionId);
    return t(session?.runtime ? RUNTIME_REGISTRY[session.runtime].labelKey : "details.codex");
  }

  const memberBoundChannels = computed(() =>
    props.member
      ? memberSessionJoinedChannels(props.member, props.members, props.sessions, props.channels)
      : [],
  );

  function boundChannelLabel(bound: SessionChannel): string {
    return bound.isDefault ? t("channel.default") : bound.name;
  }

  async function copyCodexId(sessionId: string): Promise<void> {
    try {
      await copyText(sessionId);
      toasts.success({ key: "notice.codexIdCopied" });
    } catch {
      toasts.error({ key: "notice.codexIdCopyFailed" });
    }
  }

  const detailLabel = computed(() =>
    t(
      props.channel
        ? "details.channel"
        : props.member
          ? "details.member"
          : props.group || props.rootGroup
            ? "details.group"
            : "details.message",
    ),
  );
  const panelLabel = computed(() =>
    effectiveDetailsTab.value === "queue" ? t("queue.title") : detailLabel.value,
  );

  const isSystemNotice = computed(() => props.message?.messageKind === "system_notice");
  const systemNoticeText = computed(() => {
    const message = props.message;
    if (!message || !isSystemNotice.value) {
      return "";
    }
    return formatDirectSwitchNotice(message.directMeta, message.content, t);
  });

  const sender = computed(() => {
    const message = props.message;
    if (!message || isSystemNotice.value) {
      return undefined;
    }
    return (
      props.members.find((member) => member.id === message.senderId) ?? {
        id: message.senderId,
        name: message.senderName || message.senderId,
      }
    );
  });

  const sourceChannel = computed(() => {
    const srcId = props.message?.senderChannelId?.trim();
    if (!srcId || (props.channelId && srcId === props.channelId)) {
      return undefined;
    }
    const live = props.channels.find((channel) => channel.id === srcId);
    const label = live
      ? live.isDefault
        ? t("channel.default")
        : live.name
      : props.message?.senderChannelName?.trim() || srcId;
    return { id: srcId, label, navigable: Boolean(live) };
  });

  function resolveMember(memberId: string) {
    return (
      props.members.find((member) => member.id === memberId) ?? { id: memberId, name: memberId }
    );
  }

  const recipients = computed(() =>
    orderResourceIds(props.message?.recipientIds ?? [], props.members)
      .filter((id) => !props.members.some((member) => member.id === id && member.kind === "human"))
      .map(resolveMember),
  );
  const dispatchRows = computed(() =>
    recipients.value.map((member) => {
      const delivery = props.message?.deliveries.find(
        (delivery) => delivery.targetMemberId === member.id,
      );
      const status = delivery?.status;
      return {
        member,
        stage: delivery ? deliveryStage([delivery]) : undefined,
        error: status === "rejected" || status === "unknown" ? delivery?.error : null,
      };
    }),
  );
</script>
