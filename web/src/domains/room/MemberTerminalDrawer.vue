<template>
  <DialogRoot :open="open" @update:open="handleOpenChange">
    <DialogPortal>
      <DialogOverlay class="member-terminal-overlay" />
      <DialogContent
        class="member-terminal-drawer"
        :class="{ 'is-fullscreen': isFullscreen }"
        :aria-describedby="undefined"
        @open-auto-focus="focusDrawer"
        @close-auto-focus="restoreFocus"
      >
        <header class="member-terminal-header">
          <div class="member-terminal-heading">
            <DialogTitle class="member-terminal-title">
              <MemberIdentity
                v-if="member"
                :member="member"
                :session-name="sessionName"
                :runtime="resolvedRuntime"
              />
              <span class="sr-only">
                {{ t("terminal.title", { name: member?.name ?? "" }) }}
              </span>
            </DialogTitle>
            <span
              v-if="member?.kind === 'agent'"
              class="detail-presence member-terminal-presence"
              :data-presence="member.presence"
            >
              {{ t(`sidebar.${member.presence}`) }}
            </span>
          </div>

          <div v-if="protocol === 'events'" class="member-terminal-activity-controls">
            <div
              class="activity-segmented"
              role="group"
              :aria-label="t('terminal.activity.viewLabel')"
            >
              <button
                type="button"
                class="activity-segment-btn"
                :class="{ 'is-active': viewMode === 'activity' }"
                :aria-pressed="viewMode === 'activity'"
                @click="setViewMode('activity')"
              >
                {{ t("terminal.activity.viewActivity") }}
              </button>
              <button
                type="button"
                class="activity-segment-btn"
                :class="{ 'is-active': viewMode === 'raw' }"
                :aria-pressed="viewMode === 'raw'"
                @click="setViewMode('raw')"
              >
                {{ t("terminal.activity.viewRaw") }}
              </button>
            </div>

            <template v-if="viewMode === 'activity'">
              <div
                class="activity-segmented"
                role="group"
                :aria-label="t('terminal.activity.filterLabel')"
              >
                <button
                  type="button"
                  class="activity-segment-btn"
                  :class="{ 'is-active': filterMode === 'all' }"
                  :aria-pressed="filterMode === 'all'"
                  @click="setFilterMode('all')"
                >
                  {{ t("terminal.activity.filterAll") }}
                </button>
                <button
                  type="button"
                  class="activity-segment-btn"
                  :class="{ 'is-active': filterMode === 'concise' }"
                  :aria-pressed="filterMode === 'concise'"
                  @click="setFilterMode('concise')"
                >
                  {{ t("terminal.activity.filterConcise") }}
                </button>
              </div>

              <div class="member-terminal-bulk-actions">
                <button
                  type="button"
                  class="icon-button member-terminal-action-button"
                  :class="{ 'is-active': bulkExpandState === 'expanded' }"
                  :aria-label="t('terminal.activity.expandAll')"
                  :title="t('terminal.activity.expandAll')"
                  @click="expandAll"
                >
                  <AppIcon name="chevrons-up-down" />
                </button>
                <button
                  type="button"
                  class="icon-button member-terminal-action-button"
                  :class="{ 'is-active': bulkExpandState === 'collapsed' }"
                  :aria-label="t('terminal.activity.collapseAll')"
                  :title="t('terminal.activity.collapseAll')"
                  @click="collapseAll"
                >
                  <AppIcon name="chevrons-down-up" />
                </button>
              </div>
            </template>
          </div>

          <span
            v-if="protocol === 'events'"
            class="member-terminal-actions-divider"
            aria-hidden="true"
          />

          <div class="member-terminal-actions">
            <button
              v-if="member && member.kind === 'agent' && !member.deletedAt"
              type="button"
              class="icon-button member-terminal-action-button"
              :aria-label="t('terminal.message')"
              :title="t('terminal.message')"
              @click="handleMessageMember"
            >
              <AppIcon name="chat" />
            </button>
            <button
              v-if="member && member.presence === 'busy'"
              type="button"
              class="icon-button member-terminal-action-button member-terminal-interrupt-button"
              :disabled="interrupting"
              :aria-label="t('sidebar.interruptMember', { name: member.name })"
              :title="t('sidebar.interruptMember', { name: member.name })"
              @click="$emit('interrupt', member)"
            >
              <AppIcon name="stop" />
            </button>
            <button
              type="button"
              class="icon-button member-terminal-action-button"
              :aria-label="t('terminal.clear')"
              :title="t('terminal.clear')"
              @click="handleClear"
            >
              <AppIcon name="eraser" />
            </button>
            <button
              type="button"
              class="icon-button member-terminal-action-button member-terminal-expand-button"
              :aria-label="t(isFullscreen ? 'terminal.restore' : 'terminal.expand')"
              :title="t(isFullscreen ? 'terminal.restore' : 'terminal.expand')"
              @click="handleToggleFullscreen"
            >
              <AppIcon :name="isFullscreen ? 'minimize' : 'maximize'" />
            </button>
            <button
              type="button"
              class="icon-button member-terminal-action-button"
              :aria-label="t('terminal.close')"
              :title="t('terminal.close')"
              @click="$emit('close')"
            >
              <AppIcon name="close" />
            </button>
          </div>
        </header>

        <div v-if="showActiveBar" class="activity-active-bar" role="status" aria-live="polite">
          <span class="activity-pulse-dot" aria-hidden="true" />
          <span class="activity-active-text" :title="activeOperationLabel">
            {{ activeOperationLabel }}
          </span>
          <span class="activity-active-elapsed">
            {{ t("terminal.activity.elapsedSeconds", { seconds: elapsedSeconds }) }}
          </span>
        </div>

        <div class="member-terminal-body" :class="{ 'is-activity-mode': protocol === 'events' }">
          <template v-if="protocol === 'events'">
            <div
              ref="scrollViewport"
              class="activity-scroll-viewport"
              @scroll="handleViewportScroll"
            >
              <div v-if="viewMode === 'activity'" class="activity-stream-list">
                <ActivityTurnBlock
                  v-for="turn in turns"
                  :key="turn.turnId"
                  :turn="turn"
                  :runtime="resolvedRuntime"
                  :filter-mode="filterMode"
                  :is-item-expanded="isItemExpanded"
                  @toggle-item="toggleItemExpanded"
                />
                <p v-if="showConciseEmptyHint" class="activity-empty-hint">
                  {{ t("terminal.activity.emptyConcise") }}
                </p>
              </div>
              <ActivityRawLogView v-else :raw-log-text="rawLogText" />
            </div>

            <button
              v-if="showScrollToBottomButton"
              type="button"
              class="activity-scroll-bottom-btn"
              :class="{ 'has-new': hasUnreadOutput }"
              @click="jumpToBottom"
            >
              <span v-if="hasUnreadOutput" class="activity-scroll-bottom-dot" aria-hidden="true" />
              <AppIcon name="arrow-down" />
              <span>{{
                hasUnreadOutput
                  ? t("terminal.activity.scrollToBottomNew")
                  : t("terminal.activity.scrollToBottom")
              }}</span>
            </button>
          </template>

          <div v-else ref="terminalHost" class="member-terminal-canvas" />

          <div
            v-if="status === 'connecting'"
            class="member-terminal-status-overlay"
            role="status"
            aria-live="polite"
          >
            <AppSpinner />
            <span>{{ t("terminal.connecting") }}</span>
          </div>
          <div
            v-else-if="status === 'waiting'"
            class="member-terminal-waiting-banner"
            role="status"
            aria-live="polite"
          >
            <span>{{ t("terminal.waiting") }}</span>
          </div>
          <div
            v-else-if="status === 'error' || status === 'disconnected'"
            class="member-terminal-notice"
            :class="{ 'is-centered': !hasOutput, 'is-error': status === 'error' }"
            :role="status === 'error' ? 'alert' : 'status'"
          >
            <span class="member-terminal-notice-text">{{ t(errorKey) }}</span>
            <button type="button" class="member-terminal-retry-button" @click="reconnect">
              {{ t("terminal.reconnect") }}
            </button>
          </div>
        </div>
      </DialogContent>
    </DialogPortal>
  </DialogRoot>
</template>

<script setup lang="ts">
  import type { FitAddon } from "@xterm/addon-fit";
  import type { Terminal } from "@xterm/xterm";
  import { DialogContent, DialogOverlay, DialogPortal, DialogRoot, DialogTitle } from "reka-ui";
  import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import MemberIdentity from "@/domains/room/MemberIdentity.vue";
  import ActivityRawLogView from "@/domains/room/terminal/ActivityRawLogView.vue";
  import ActivityTurnBlock from "@/domains/room/terminal/ActivityTurnBlock.vue";
  import { isTimelineAtEnd, useTimelineStickyBottom } from "@/domains/room/useTimelineStickyBottom";
  import {
    createReadonlyTerminalViewport,
    filterTurnItems,
    renderConfluaMcpSummary,
    useMemberTerminalDrawer,
  } from "@/services/memberTerminal";
  import type { AgentRuntime, Member } from "@/services/roomApi";

  import "./member-terminal.css";

  let xtermModulesPromise: Promise<{
    Terminal: typeof Terminal;
    FitAddon: typeof FitAddon;
  }> | null = null;

  function loadXtermModules() {
    if (!xtermModulesPromise) {
      xtermModulesPromise = Promise.all([
        import("@xterm/xterm"),
        import("@xterm/addon-fit"),
        import("@xterm/xterm/css/xterm.css"),
      ]).then(([xtermMod, fitMod]) => ({
        Terminal: xtermMod.Terminal,
        FitAddon: fitMod.FitAddon,
      }));
    }
    return xtermModulesPromise;
  }

  const SCROLL_BOTTOM_THRESHOLD_PX = 24;

  const props = withDefaults(
    defineProps<{
      open: boolean;
      roomId: string;
      channelId: string;
      member?: Member;
      sessionName?: string;
      runtime?: AgentRuntime;
      interrupting?: boolean;
    }>(),
    {
      member: undefined,
      sessionName: undefined,
      runtime: undefined,
      interrupting: false,
    },
  );

  const emit = defineEmits<{
    close: [];
    interrupt: [member: Member];
    message: [member: Member];
  }>();

  const { t } = useI18n();
  const terminalHost = ref<HTMLElement | null>(null);
  const scrollViewport = ref<HTMLElement | null>(null);
  const isAtBottom = ref(true);
  const hasUnreadOutput = ref(false);

  let previousFocus: HTMLElement | null = null;
  let skipRestoreFocus = false;
  let pendingScrollRaf: number | undefined;

  const {
    status,
    protocol,
    viewMode,
    filterMode,
    errorKey,
    hasOutput,
    resolvedRuntime,
    isFullscreen,
    turns,
    activeOperation,
    elapsedSeconds,
    rawLogText,
    bulkExpandState,
    isItemExpanded,
    toggleItemExpanded,
    expandAll,
    collapseAll,
    setViewMode,
    setFilterMode,
    clear,
    reconnect,
    toggleFullscreen,
    fit,
  } = useMemberTerminalDrawer(
    {
      open: () => props.open,
      roomId: () => props.roomId,
      channelId: () => props.channelId,
      member: () => props.member,
      runtime: () => props.runtime,
      hostElement: terminalHost,
    },
    {
      createViewport: async (initialTheme) => {
        const { Terminal, FitAddon } = await loadXtermModules();
        return createReadonlyTerminalViewport({
          createTerminal: (options) => new Terminal(options),
          createFitAddon: () => new FitAddon(),
          initialTheme,
        });
      },
    },
  );

  function scrollViewportToEnd(): void {
    const element = scrollViewport.value;
    if (!element) {
      return;
    }
    element.scrollTop = element.scrollHeight;
  }

  const stickyBottom = useTimelineStickyBottom(
    () => scrollViewport.value ?? undefined,
    scrollViewportToEnd,
  );

  function cancelPendingScroll(): void {
    if (pendingScrollRaf !== undefined && typeof cancelAnimationFrame === "function") {
      cancelAnimationFrame(pendingScrollRaf);
    }
    pendingScrollRaf = undefined;
  }

  function scheduleScrollToBottom(): void {
    if (pendingScrollRaf !== undefined) {
      return;
    }
    const run = () => {
      pendingScrollRaf = undefined;
      scrollViewportToEnd();
      stickyBottom.markPinned(true);
      isAtBottom.value = true;
      hasUnreadOutput.value = false;
    };
    if (typeof requestAnimationFrame === "function") {
      pendingScrollRaf = requestAnimationFrame(run);
    } else {
      void nextTick(run);
    }
  }

  function handleViewportScroll(): void {
    const element = scrollViewport.value;
    if (!element) {
      return;
    }
    stickyBottom.syncPinned();
    const atEnd = isTimelineAtEnd(element, SCROLL_BOTTOM_THRESHOLD_PX);
    stickyBottom.markPinned(atEnd);
    isAtBottom.value = atEnd;
    if (atEnd) {
      hasUnreadOutput.value = false;
    }
  }

  function jumpToBottom(): void {
    cancelPendingScroll();
    scrollViewportToEnd();
    stickyBottom.markPinned(true);
    isAtBottom.value = true;
    hasUnreadOutput.value = false;
  }

  const showActiveBar = computed(
    () =>
      protocol.value === "events" &&
      Boolean(activeOperation.value) &&
      (props.member?.presence === "busy" || status.value === "streaming"),
  );

  const activeOperationLabel = computed(() => {
    const op = activeOperation.value;
    if (!op) {
      return "";
    }
    if (op.confluaSummary) {
      return renderConfluaMcpSummary(op.confluaSummary, (key, params) =>
        params ? t(key, params) : t(key),
      ).summaryText;
    }
    switch (op.kind) {
      case "reasoning":
        return t("terminal.activity.activeReasoning");
      case "command":
        return t("terminal.activity.activeCommand", { label: op.label });
      case "file_change":
        return t("terminal.activity.activeFileChange", { label: op.label });
      case "mcp":
        return t("terminal.activity.activeMcp", { label: op.label });
      case "web_search":
        return t("terminal.activity.activeWebSearch", { label: op.label });
      default:
        return t("terminal.activity.activeTool", { label: op.label });
    }
  });

  const showConciseEmptyHint = computed(() => {
    if (filterMode.value !== "concise" || turns.value.length === 0) {
      return false;
    }
    return turns.value.every((turn) => filterTurnItems(turn, "concise").length === 0);
  });

  const showScrollToBottomButton = computed(
    () => protocol.value === "events" && hasOutput.value && !isAtBottom.value,
  );

  const streamScrollSignature = computed(() => {
    const list = turns.value;
    if (list.length === 0) {
      return "";
    }
    const lastTurn = list[list.length - 1];
    const lastItem = lastTurn.items[lastTurn.items.length - 1];
    if (!lastItem) {
      return `${list.length}:${lastTurn.turnId}:${lastTurn.updatedAt}`;
    }
    const tailSize =
      lastItem.kind === "assistant" || lastItem.kind === "reasoning"
        ? lastItem.text.length
        : lastItem.kind === "step"
          ? lastItem.output.length + lastItem.progressLines.length
          : lastItem.kind === "plan"
            ? lastItem.entries.length
            : lastItem.message.length;
    const timestamp = lastItem.kind === "error" ? lastItem.ts : lastItem.updatedAt;
    return `${list.length}:${lastTurn.items.length}:${lastItem.id}:${timestamp}:${tailSize}`;
  });

  watch(
    () => [props.open, protocol.value, scrollViewport.value] as const,
    ([open, activeProtocol, viewport]) => {
      if (open && activeProtocol === "events" && viewport) {
        stickyBottom.observe();
        stickyBottom.markPinned(true);
        isAtBottom.value = true;
        hasUnreadOutput.value = false;
        scheduleScrollToBottom();
      } else {
        cancelPendingScroll();
        stickyBottom.disconnect();
      }
    },
    { flush: "post" },
  );

  watch(
    () => [props.member?.id ?? "", props.member?.sessionId ?? ""] as const,
    () => {
      stickyBottom.markPinned(true);
      isAtBottom.value = true;
      hasUnreadOutput.value = false;
    },
  );

  watch(streamScrollSignature, (signature) => {
    if (!props.open || protocol.value !== "events" || !signature) {
      return;
    }
    if (stickyBottom.isPinned()) {
      scheduleScrollToBottom();
    } else {
      hasUnreadOutput.value = true;
    }
  });

  watch([viewMode, filterMode], () => {
    if (!props.open || protocol.value !== "events") {
      return;
    }
    if (stickyBottom.isPinned()) {
      void nextTick(() => {
        scheduleScrollToBottom();
      });
    }
  });

  watch(
    () => props.open,
    (open) => {
      if (open) {
        skipRestoreFocus = false;
        const active = document.activeElement;
        previousFocus =
          active instanceof HTMLElement &&
          (!active.matches(".sidebar-member-more-button") || active.matches(":focus-visible"))
            ? active
            : null;
      } else {
        cancelPendingScroll();
        stickyBottom.disconnect();
        isAtBottom.value = true;
        hasUnreadOutput.value = false;
      }
    },
  );

  onBeforeUnmount(() => {
    cancelPendingScroll();
    stickyBottom.disconnect();
  });

  function handleClear(): void {
    clear();
    stickyBottom.markPinned(true);
    isAtBottom.value = true;
    hasUnreadOutput.value = false;
  }

  function handleMessageMember(): void {
    if (!props.member || props.member.kind !== "agent" || props.member.deletedAt) {
      return;
    }
    skipRestoreFocus = true;
    emit("message", props.member);
  }

  function handleOpenChange(nextOpen: boolean): void {
    if (!nextOpen) {
      emit("close");
    }
  }

  function handleToggleFullscreen(): void {
    toggleFullscreen();
    void nextTick(() => {
      if (protocol.value === "ansi") {
        fit();
      } else if (stickyBottom.isPinned()) {
        scheduleScrollToBottom();
      }
    });
  }

  function focusDrawer(event: Event): void {
    if (!(event.target instanceof HTMLElement)) {
      return;
    }
    event.preventDefault();
    event.target.focus({ preventScroll: true });
  }

  function restoreFocus(event: Event): void {
    event.preventDefault();
    if (skipRestoreFocus) {
      skipRestoreFocus = false;
      return;
    }
    if (previousFocus?.isConnected) {
      previousFocus.focus({ preventScroll: true });
    }
  }
</script>
