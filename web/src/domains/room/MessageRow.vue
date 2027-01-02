<template>
  <div v-if="showDateDivider" class="timeline-date">
    <span>{{ dateLabel }}</span>
  </div>
  <div v-if="showMinuteDivider" class="timeline-time">
    <time :datetime="message.createdAt">{{ minuteLabel }}</time>
  </div>
  <div
    v-if="message.messageKind === 'system_notice'"
    class="direct-system-notice"
    data-testid="direct-system-notice"
    role="note"
  >
    <span class="direct-system-notice-line" aria-hidden="true" />
    <span class="direct-system-notice-text">
      {{ formatDirectSwitchNotice(message.directMeta, message.content, t) }}
    </span>
    <span class="direct-system-notice-line" aria-hidden="true" />
  </div>
  <article
    v-else
    class="message"
    :data-message-id="message.id"
    :class="{
      'is-selected': isSelected,
      'is-speaking': isSpeaking,
      'is-menu-open': isMenuOpen,
      'is-collapsed': isCollapsed,
      'is-user': isUser,
      'is-jump-target': isJumpTarget,
      'is-optimistic': isOptimistic,
    }"
    :tabindex="isOptimistic ? undefined : 0"
    :aria-label="t('timeline.authorMessage', { name: authorName })"
    @click="!isOptimistic && emit('select', message.id)"
    @keydown.enter.self.prevent="!isOptimistic && emit('select', message.id)"
    @keydown.space.self.prevent="!isOptimistic && emit('select', message.id)"
  >
    <div class="message-body">
      <div class="message-main">
        <div class="message-heading">
          <div class="message-heading-main">
            <MemberActionMenuButton
              :member="authorMember"
              :action-member="authorActionMember"
              :session-name="authorSessionName"
              :runtime="authorRuntime"
              appearance="author"
              :show-external-badge="false"
              :readonly="readonly"
              :direct-mode="directMode"
              :show-filter-messages="showDirectFilterAction"
              :busy="busy"
              :interrupting-member-ids="interruptingMemberIds"
              :resuming-member-ids="resumingMemberIds"
              :closing-session-member-ids="closingSessionMemberIds"
              @message-member="emit('messageMember', $event)"
              @filter-member-messages="emit('filterMemberMessages', $event)"
              @view-member-details="emit('viewMemberDetails', $event)"
              @open-activity="emit('openActivity', $event)"
              @interrupt-member="emit('interruptMember', $event)"
              @resume-member="emit('resumeMember', $event)"
              @toggle-hosting-mode="emit('toggleHostingMode', $event)"
              @edit-member="emit('editMember', $event)"
              @close-member-session="emit('closeMemberSession', $event)"
              @delete-member="emit('deleteMember', $event)"
            />
            <template v-if="!directMode && hasSteps">
              <button
                v-if="canOpenStepsActivity"
                type="button"
                class="message-activity-chip is-drawer-trigger"
                data-testid="message-steps-open-activity"
                :aria-expanded="isActivityOpen"
                :title="t('direct.openActivity')"
                :aria-label="t('direct.openActivity')"
                @click.stop="handleToggleAuthorActivity"
              >
                <AppIcon name="brain" class="message-activity-chip-icon" />
                <span class="message-activity-chip-count">
                  {{ t("direct.stepsSummary", { count: messageSteps.length }) }}
                </span>
                <span v-if="formattedDuration" class="message-activity-chip-duration">
                  · {{ formattedDuration }}
                </span>
              </button>
              <span
                v-else
                class="message-activity-chip is-static"
                data-testid="message-activity-summary"
              >
                <AppIcon name="brain" class="message-activity-chip-icon" />
                <span class="message-activity-chip-count">
                  {{ t("direct.stepsSummary", { count: messageSteps.length }) }}
                </span>
                <span v-if="formattedDuration" class="message-activity-chip-duration">
                  · {{ formattedDuration }}
                </span>
              </span>
            </template>
            <button
              v-if="sourceChannel && sourceChannel.navigable"
              type="button"
              class="message-source-channel is-link"
              :title="t('channel.switch', { name: sourceChannel.label })"
              :aria-label="t('channel.switch', { name: sourceChannel.label })"
              @click.stop="emit('selectChannel', sourceChannel.id)"
            >
              {{ t("timeline.fromChannel", { name: sourceChannel.label }) }}
            </button>
            <span v-else-if="sourceChannel" class="message-source-channel">
              {{ t("timeline.fromChannel", { name: sourceChannel.label }) }}
            </span>
            <button
              v-if="directMode && hasSteps"
              type="button"
              class="message-activity-chip"
              data-testid="direct-steps-toggle"
              :aria-expanded="activityExpanded"
              :aria-label="t(activityExpanded ? 'direct.stepsCollapse' : 'direct.stepsExpand')"
              @click.stop="activityExpanded = !activityExpanded"
            >
              <AppIcon name="brain" class="message-activity-chip-icon" />
              <span class="message-activity-chip-count">
                {{ t("direct.stepsSummary", { count: messageSteps.length }) }}
              </span>
              <span v-if="formattedDuration" class="message-activity-chip-duration">
                · {{ formattedDuration }}
              </span>
              <AppIcon
                :name="activityExpanded ? 'chevron-down' : 'chevron'"
                class="message-activity-chip-chevron"
              />
            </button>
            <div
              v-if="!directMode && recipients.length"
              class="message-mentions"
              :aria-label="t('timeline.mentions')"
            >
              <AppIcon name="arrow" class="message-route-arrow" />
              <span
                v-for="recipient in recipients"
                :key="recipient.id"
                class="message-recipient-entry"
              >
                <MemberActionMenuButton
                  class="mention-chip"
                  :member="recipient.member"
                  :action-member="recipient.actionMember"
                  :session-name="recipient.sessionName"
                  :runtime="recipient.runtime"
                  appearance="text"
                  :show-external-badge="false"
                  :readonly="readonly"
                  :busy="busy"
                  :interrupting-member-ids="interruptingMemberIds"
                  :resuming-member-ids="resumingMemberIds"
                  :closing-session-member-ids="closingSessionMemberIds"
                  @message-member="emit('messageMember', $event)"
                  @filter-member-messages="emit('filterMemberMessages', $event)"
                  @view-member-details="emit('viewMemberDetails', $event)"
                  @open-activity="emit('openActivity', $event)"
                  @interrupt-member="emit('interruptMember', $event)"
                  @resume-member="emit('resumeMember', $event)"
                  @toggle-hosting-mode="emit('toggleHostingMode', $event)"
                  @edit-member="emit('editMember', $event)"
                  @close-member-session="emit('closeMemberSession', $event)"
                  @delete-member="emit('deleteMember', $event)"
                />
                <button
                  v-if="recipient.liveActivity && recipient.actionMember"
                  type="button"
                  class="message-activity-chip is-streaming is-drawer-trigger"
                  :data-testid="`recipient-live-activity-${recipient.id}`"
                  :aria-expanded="Boolean(recipient.isActivityOpen)"
                  :title="t('direct.openActivity')"
                  :aria-label="t('direct.openActivity')"
                  @click.stop="emit('toggleActivity', recipient.actionMember)"
                >
                  <AppSpinner class="message-activity-chip-spinner" />
                  <span class="message-activity-chip-count">
                    {{
                      recipient.liveActivity.stepCount > 0
                        ? t("direct.stepsSummary", { count: recipient.liveActivity.stepCount })
                        : t("direct.thinking")
                    }}
                  </span>
                  <span
                    v-if="recipientElapsedLabel(recipient.liveActivity.startedAt)"
                    class="message-activity-chip-duration"
                  >
                    · {{ recipientElapsedLabel(recipient.liveActivity.startedAt) }}
                  </span>
                </button>
              </span>
            </div>
          </div>
          <div class="message-heading-meta">
            <div
              v-if="isOptimistic"
              class="message-delivery-summary message-sending-indicator"
              role="status"
              :aria-label="t('delivery.sending')"
            >
              <AppIcon name="loader" class="message-sending-spinner" aria-hidden="true" />
              <span class="message-delivery-status" data-tone="muted">
                {{ t("delivery.sending") }}
              </span>
            </div>
            <div
              v-else-if="status"
              class="message-delivery-summary"
              :aria-label="t('timeline.delivery')"
            >
              <span class="message-delivery-status" :data-tone="status.tone">
                {{ t(`delivery.${status.stage}`) }}
              </span>
            </div>
            <div v-if="!isOptimistic" class="message-actions">
              <button
                type="button"
                class="message-copy icon-button"
                :aria-label="t('timeline.copyMessage', { seq: message.seq })"
                :title="t('timeline.copy')"
                @click.stop="emit('copy', message)"
              >
                <AppIcon name="copy" />
              </button>
              <button
                v-if="!readonly"
                type="button"
                class="message-reply icon-button"
                :aria-label="t('timeline.replyMessage', { seq: message.seq })"
                :title="t('timeline.reply')"
                @click.stop="emit('reply', message)"
              >
                <AppIcon name="reply" />
              </button>
              <button
                v-if="speechSupported"
                type="button"
                class="message-speak icon-button"
                :class="{ 'is-active': isSpeaking }"
                :aria-label="
                  t(isSpeaking ? 'timeline.stopSpeakMessage' : 'timeline.speakMessage', {
                    seq: message.seq,
                  })
                "
                :aria-pressed="isSpeaking"
                :title="t(isSpeaking ? 'timeline.stopSpeak' : 'timeline.speak')"
                @click.stop="emit('toggleSpeak', message)"
              >
                <AppIcon :name="isSpeaking ? 'stop' : 'volume'" />
              </button>
              <DropdownMenuRoot
                v-if="moreMenuMounted"
                :modal="false"
                :open="isMenuOpen"
                @update:open="emit('menuOpenChange', message.id, $event)"
              >
                <DropdownMenuTrigger as-child>
                  <button
                    type="button"
                    class="message-more icon-button"
                    :aria-label="t('details.manageMessage', { seq: message.seq })"
                    :title="t('details.manageMessage', { seq: message.seq })"
                    @click.stop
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
                    @close-auto-focus="handleMenuCloseAutoFocus"
                  >
                    <DropdownMenuItem
                      v-if="showDetailsAction"
                      class="room-menu-action"
                      @select="handleViewMessageDetails"
                    >
                      <AppIcon name="info" />{{ t("timeline.view") }}
                    </DropdownMenuItem>
                    <DropdownMenuItem class="room-menu-action" @select="emit('copyLink', message)">
                      <AppIcon name="link" />{{ t("timeline.copyLink") }}
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      class="room-menu-action"
                      :disabled="busy"
                      @select="emit('exportMessage', message)"
                    >
                      <AppIcon name="download" />{{ t("channel.exportMarkdown") }}
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      v-if="!readonly && showDeleteAction"
                      class="room-menu-action room-menu-danger"
                      :disabled="busy"
                      @select="emit('deleteMessage', message)"
                    >
                      <AppIcon name="trash" />{{ t("common.delete") }}
                    </DropdownMenuItem>
                  </DropdownMenuContent>
                </DropdownMenuPortal>
              </DropdownMenuRoot>
              <button
                v-else
                type="button"
                class="message-more icon-button"
                aria-haspopup="menu"
                aria-expanded="false"
                :aria-label="t('details.manageMessage', { seq: message.seq })"
                :title="t('details.manageMessage', { seq: message.seq })"
                @click.stop="openLazyMoreMenu"
                @keydown.enter.stop.prevent="openLazyMoreMenu"
                @keydown.space.stop.prevent="openLazyMoreMenu"
                @keydown.arrow-down.stop.prevent="openLazyMoreMenu"
              >
                <AppIcon name="more" />
              </button>
            </div>
          </div>
        </div>
        <button
          v-if="message.replyToMessageId"
          type="button"
          class="message-reference"
          @click.stop="emit('reference', message.replyToMessageId)"
        >
          <AppIcon name="reply" />
          <span>{{ t("timeline.reference", { reference: referenceLabel }) }}</span>
        </button>
        <CapabilityTags
          :capabilities="remainingCapabilities"
          :skill-descriptions="skillDescriptions"
        />
        <InlineActivityPanel
          v-if="directMode && hasSteps && activityExpanded"
          :steps="messageSteps"
          :turn-id="message.directMeta?.turnId"
        />
        <div class="message-content-shell" :class="{ 'is-collapsed': isCollapsed }">
          <!-- eslint-disable vue/no-v-html -->
          <div
            class="message-content markdown-surface"
            @click="emit('contentClick', $event)"
            @keydown.enter="emit('contentKeydown', $event)"
            @keydown.space="emit('contentKeydown', $event)"
            v-html="renderedContent"
          ></div>
          <!-- eslint-enable vue/no-v-html -->
        </div>
        <div v-if="showCollapseToggle" class="message-footer" data-testid="message-footer">
          <div class="message-footer-bar">
            <button
              type="button"
              class="message-collapse-toggle"
              :aria-expanded="!isCollapsed"
              @click.stop="emit('toggleCollapse', message.id)"
            >
              {{ isCollapsed ? t("timeline.expandMessage") : t("timeline.collapseMessage") }}
            </button>
          </div>
        </div>
      </div>
    </div>
  </article>
</template>

<script setup lang="ts">
  import {
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import { formatDirectSwitchNotice } from "@/domains/direct/directModelSelection";
  import CapabilityTags from "@/domains/room/CapabilityTags.vue";
  import MemberActionMenuButton from "@/domains/room/MemberActionMenuButton.vue";
  import type { deliveryStage } from "@/domains/room/deliveryStage";
  import { isExternalMember } from "@/domains/room/memberStatusHint";
  import type { RecipientLiveActivity } from "@/domains/room/recipientLiveActivity";
  import InlineActivityPanel from "@/domains/room/terminal/InlineActivityPanel.vue";
  import { formatStepDuration } from "@/domains/room/terminal/directStepsToActivityItems";
  import { canOpenMemberActivity } from "@/services/memberTerminal";
  import type { AgentRuntime, CapabilityReference, Member, RoomMessage } from "@/services/roomApi";

  export type MessageRowIdentity = Pick<Member, "id" | "name"> &
    Partial<Pick<Member, "kind" | "deletedAt" | "hostingMode" | "lastExternalSeenAt">>;

  export type MessageRowRecipient = {
    id: string;
    member: MessageRowIdentity;
    actionMember?: Member;
    sessionName?: string;
    runtime?: AgentRuntime;
    liveActivity?: RecipientLiveActivity;
    isActivityOpen?: boolean;
  };

  export type MessageRowSourceChannel = {
    id: string;
    label: string;
    navigable: boolean;
  };

  export type MessageRowDeliveryStatus = {
    stage: Exclude<NonNullable<ReturnType<typeof deliveryStage>>, "received">;
    tone: "info" | "error" | "warning";
  };

  const props = withDefaults(
    defineProps<{
      message: RoomMessage;
      isOptimistic: boolean;
      showDateDivider: boolean;
      dateLabel: string;
      showMinuteDivider: boolean;
      minuteLabel: string;
      isSelected: boolean;
      isActivityOpen?: boolean;
      isSpeaking: boolean;
      isMenuOpen: boolean;
      isCollapsed: boolean;
      showCollapseToggle: boolean;
      isJumpTarget: boolean;
      isUser: boolean;
      authorName: string;
      authorMember: MessageRowIdentity;
      authorActionMember?: Member;
      authorSessionName?: string;
      authorRuntime?: AgentRuntime;
      sourceChannel?: MessageRowSourceChannel;
      recipients: readonly MessageRowRecipient[];
      status?: MessageRowDeliveryStatus;
      renderedContent: string;
      remainingCapabilities: CapabilityReference[];
      skillDescriptions: ReadonlyMap<string, string>;
      referenceLabel: string;
      readonly: boolean;
      directMode?: boolean;
      showDirectFilterAction?: boolean;
      showDetailsAction?: boolean;
      showDeleteAction?: boolean;
      busy: boolean;
      speechSupported: boolean;
      interruptingMemberIds: readonly string[];
      resumingMemberIds: readonly string[];
      closingSessionMemberIds: readonly string[];
    }>(),
    {
      authorActionMember: undefined,
      authorSessionName: undefined,
      authorRuntime: undefined,
      sourceChannel: undefined,
      status: undefined,
      isActivityOpen: false,
      showDetailsAction: true,
      showDeleteAction: true,
    },
  );

  const emit = defineEmits<{
    select: [messageId: string];
    copy: [message: RoomMessage];
    reply: [message: RoomMessage];
    toggleSpeak: [message: RoomMessage];
    menuOpenChange: [messageId: string, open: boolean];
    viewMessageDetails: [message: RoomMessage];
    copyLink: [message: RoomMessage];
    exportMessage: [message: RoomMessage];
    deleteMessage: [message: RoomMessage];
    reference: [messageId: string];
    toggleCollapse: [messageId: string];
    contentClick: [event: MouseEvent];
    contentKeydown: [event: KeyboardEvent];
    messageMember: [member: Member];
    filterMemberMessages: [member: Member];
    viewMemberDetails: [member: Member];
    openActivity: [member: Member];
    toggleActivity: [member: Member];
    interruptMember: [member: Member];
    resumeMember: [member: Member];
    toggleHostingMode: [member: Member];
    editMember: [member: Member];
    closeMemberSession: [member: Member];
    deleteMember: [member: Member];
    selectChannel: [channelId: string];
  }>();

  const { t } = useI18n();
  const moreMenuMounted = ref(false);
  const activityExpanded = ref(false);
  const nowMs = ref(Date.now());
  const mounted = ref(false);
  let skipCloseAutoFocus = false;
  let recipientElapsedTimer: ReturnType<typeof setInterval> | undefined;

  const messageSteps = computed(() => props.message.directMeta?.steps ?? []);
  const hasSteps = computed(() => messageSteps.value.length > 0);
  const formattedDuration = computed(() =>
    formatStepDuration(props.message.directMeta?.durationMs),
  );
  const hasLiveRecipient = computed(
    () =>
      !props.directMode && props.recipients.some((recipient) => Boolean(recipient.liveActivity)),
  );

  function stopRecipientElapsedTimer(): void {
    if (recipientElapsedTimer !== undefined) {
      clearInterval(recipientElapsedTimer);
      recipientElapsedTimer = undefined;
    }
  }

  function syncRecipientElapsedTimer(): void {
    stopRecipientElapsedTimer();
    if (!mounted.value || !hasLiveRecipient.value) {
      return;
    }
    nowMs.value = Date.now();
    recipientElapsedTimer = setInterval(() => {
      nowMs.value = Date.now();
    }, 1000);
  }

  function recipientElapsedLabel(startedAt: string): string {
    const startedMs = Date.parse(startedAt);
    if (!Number.isFinite(startedMs)) {
      return "";
    }
    const seconds = Math.floor((nowMs.value - startedMs) / 1000);
    if (seconds <= 0) {
      return "";
    }
    return `${seconds}s`;
  }

  onMounted(() => {
    mounted.value = true;
    syncRecipientElapsedTimer();
  });

  onBeforeUnmount(() => {
    mounted.value = false;
    stopRecipientElapsedTimer();
  });

  watch(hasLiveRecipient, () => {
    syncRecipientElapsedTimer();
  });

  watch(
    () => props.message.id,
    () => {
      activityExpanded.value = false;
    },
  );

  const canOpenStepsActivity = computed(
    () =>
      !props.directMode &&
      Boolean(
        props.authorActionMember &&
        !isExternalMember(props.authorActionMember) &&
        canOpenMemberActivity(props.authorActionMember),
      ),
  );

  function handleToggleAuthorActivity(): void {
    if (props.authorActionMember) {
      emit("toggleActivity", props.authorActionMember);
    }
  }

  watch(
    () => props.isMenuOpen,
    (open) => {
      if (open) {
        moreMenuMounted.value = true;
        skipCloseAutoFocus = false;
      }
    },
    { immediate: true },
  );

  function openLazyMoreMenu(): void {
    skipCloseAutoFocus = false;
    moreMenuMounted.value = true;
    emit("menuOpenChange", props.message.id, true);
  }

  function handleViewMessageDetails(): void {
    skipCloseAutoFocus = true;
    emit("viewMessageDetails", props.message);
  }

  function handleMenuCloseAutoFocus(event: Event): void {
    if (!skipCloseAutoFocus) {
      return;
    }
    skipCloseAutoFocus = false;
    event.preventDefault();
  }

  defineExpose({
    activityExpanded,
  });
</script>

<style>
  .direct-system-notice {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 10px 20px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .direct-system-notice-line {
    flex: 1 1 0;
    height: 1px;
    background: hsl(var(--border));
  }
  .direct-system-notice-text {
    flex: 0 1 auto;
    text-align: center;
  }
</style>
