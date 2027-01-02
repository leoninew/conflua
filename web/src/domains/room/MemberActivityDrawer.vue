<template>
  <AppResizableDrawer
    v-if="open"
    :resizable="!isFullscreen && !isMobile"
    storage-key="memberActivity"
    :default-width="880"
    :min-width="360"
    :max-width="1400"
    :min-backdrop-percent="0"
    :resize-label="t('terminal.resize')"
    left-inset="var(--member-activity-left-inset, 0px)"
    position="absolute"
    :z-index="20"
    @dragging="handleDrawerDragging"
    @resize="handleDrawerResize"
  >
    <aside
      ref="drawerEl"
      role="complementary"
      tabindex="-1"
      class="member-activity-drawer"
      :class="{
        'is-fullscreen': isFullscreen,
        'is-in-resizable-host': !isFullscreen && !isMobile,
        'is-resizing': isResizingDrawer,
      }"
      :aria-label="t('terminal.title', { name: member?.name ?? '' })"
      @keydown.esc.stop="emit('close')"
    >
      <header class="member-activity-header">
        <div class="member-activity-heading">
          <h2 class="member-activity-title">
            <MemberIdentity
              v-if="member"
              :member="member"
              :session-name="sessionName"
              :runtime="resolvedRuntime"
            />
            <span class="sr-only">
              {{ t("terminal.title", { name: member?.name ?? "" }) }}
            </span>
          </h2>
          <span
            v-if="member?.kind === 'agent'"
            class="status-badge detail-presence member-activity-presence"
            :data-presence="member.presence"
          >
            {{ t(`sidebar.${member.presence}`) }}
          </span>
        </div>

        <div v-if="protocol === 'events'" class="member-activity-activity-controls">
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

            <div class="member-activity-bulk-actions">
              <button
                type="button"
                class="icon-button member-activity-action-button"
                :class="{ 'is-active': bulkExpandState === 'expanded' }"
                :aria-label="t('terminal.activity.expandAll')"
                :title="t('terminal.activity.expandAll')"
                @click="expandAll"
              >
                <AppIcon name="chevrons-up-down" />
              </button>
              <button
                type="button"
                class="icon-button member-activity-action-button"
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
          class="member-activity-actions-divider"
          aria-hidden="true"
        />

        <div class="member-activity-actions">
          <button
            v-if="member && member.kind === 'agent' && !member.deletedAt"
            type="button"
            class="icon-button member-activity-action-button"
            :aria-label="t('terminal.message')"
            :title="t('terminal.message')"
            @click="handleMessageMember"
          >
            <AppIcon name="chat" />
          </button>
          <button
            v-if="member && member.presence === 'busy'"
            type="button"
            class="icon-button member-activity-action-button member-activity-interrupt-button"
            :disabled="interrupting"
            :aria-label="t('sidebar.interruptMember', { name: member.name })"
            :title="t('sidebar.interruptMember', { name: member.name })"
            @click="$emit('interrupt', member)"
          >
            <AppIcon name="stop" />
          </button>
          <button
            type="button"
            class="icon-button member-activity-action-button"
            :aria-label="t('terminal.clear')"
            :title="t('terminal.clear')"
            @click="handleClear"
          >
            <AppIcon name="eraser" />
          </button>
          <button
            type="button"
            class="icon-button member-activity-action-button member-activity-expand-button"
            :aria-label="t(isFullscreen ? 'terminal.restore' : 'terminal.expand')"
            :title="t(isFullscreen ? 'terminal.restore' : 'terminal.expand')"
            @click="handleToggleFullscreen"
          >
            <AppIcon :name="isFullscreen ? 'minimize' : 'maximize'" />
          </button>
          <button
            type="button"
            class="icon-button member-activity-action-button"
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

      <div class="member-activity-body" :class="{ 'is-activity-mode': protocol === 'events' }">
        <template v-if="protocol === 'events'">
          <div
            ref="scrollViewport"
            class="activity-scroll-viewport"
            @scroll="handleViewportScroll"
            @contextmenu="handleActivityContextMenu"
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

        <div
          v-else
          ref="terminalHost"
          class="member-activity-canvas"
          @contextmenu="handleTerminalContextMenu"
        />

        <div
          v-if="status === 'connecting'"
          class="member-activity-status-overlay"
          role="status"
          aria-live="polite"
        >
          <AppSpinner />
          <span>{{ t("terminal.connecting") }}</span>
        </div>
        <div
          v-else-if="status === 'waiting'"
          class="member-activity-waiting-banner"
          role="status"
          aria-live="polite"
        >
          <span>{{ t("terminal.waiting") }}</span>
        </div>
        <div
          v-else-if="status === 'error' || status === 'disconnected'"
          class="member-activity-notice"
          :class="{ 'is-centered': !hasOutput, 'is-error': status === 'error' }"
          :role="status === 'error' ? 'alert' : 'status'"
        >
          <span class="member-activity-notice-text">{{ t(errorKey) }}</span>
          <button type="button" class="member-activity-retry-button" @click="reconnect">
            {{ t("terminal.reconnect") }}
          </button>
        </div>
      </div>
    </aside>
  </AppResizableDrawer>
</template>

<script lang="ts">
  import {
    CONTEXT_MENU_HOST_SELECTOR,
    isContextMenuDismissEvent,
    isContextMenuOpen,
  } from "@/services/contextMenu";

  const OUTSIDE_DISMISS_IGNORE_SELECTOR = `.app-navigation, .sidebar-member-activity-button, .message-activity-chip, [data-resize-handle], [data-drawer-resize-handle], [role="dialog"], [role="alertdialog"], ${CONTEXT_MENU_HOST_SELECTOR}`;

  export function shouldDismissActivityDrawerOnPointerDown(
    event: Pick<PointerEvent, "pointerType" | "button" | "target">,
    drawer: Pick<HTMLElement, "contains"> | null,
  ): boolean {
    if (!drawer) {
      return false;
    }
    if (isContextMenuOpen() || isContextMenuDismissEvent(event as unknown as Event)) {
      return false;
    }
    if (event.pointerType === "mouse" && event.button !== 0) {
      return false;
    }
    const target = event.target;
    if (!target || typeof target !== "object") {
      return false;
    }
    if (drawer.contains(target as Node)) {
      return false;
    }
    const closest = (target as { closest?: (selector: string) => unknown }).closest;
    if (typeof closest === "function" && closest.call(target, OUTSIDE_DISMISS_IGNORE_SELECTOR)) {
      return false;
    }
    return true;
  }
</script>

<script setup lang="ts">
  import type { FitAddon } from "@xterm/addon-fit";
  import type { Terminal } from "@xterm/xterm";
  import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import AppResizableDrawer from "@/components/AppResizableDrawer.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import {
    buildActivityStreamContextMenuItems,
    buildRawLogContextMenuItems,
    buildTerminalCanvasContextMenuItems,
    resolveTerminalSelectionText,
    safeCopyText,
    snapshotSelectionWithinContainer,
  } from "@/domains/room/activityDrawerContextMenu";
  import MemberIdentity from "@/domains/room/MemberIdentity.vue";
  import ActivityRawLogView from "@/domains/room/terminal/ActivityRawLogView.vue";
  import ActivityTurnBlock from "@/domains/room/terminal/ActivityTurnBlock.vue";
  import { isTimelineAtEnd, useTimelineStickyBottom } from "@/domains/room/useTimelineStickyBottom";
  import { openContextMenuFromEvent } from "@/services/contextMenu";
  import {
    createReadonlyTerminalViewport,
    filterTurnItems,
    renderConfluaMcpSummary,
    useMemberActivityDrawer,
  } from "@/services/memberTerminal";
  import type { AgentRuntime, Member } from "@/services/roomApi";
  import { useToastsStore } from "@/stores/toasts";

  import "./member-activity.css";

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
  const toasts = useToastsStore();
  const drawerEl = ref<HTMLElement | null>(null);
  const terminalHost = ref<HTMLElement | null>(null);
  const scrollViewport = ref<HTMLElement | null>(null);
  const isAtBottom = ref(true);
  const hasUnreadOutput = ref(false);
  const isResizingDrawer = ref(false);
  const mobileQuery =
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia("(max-width: 720px)")
      : undefined;
  const isMobile = ref(mobileQuery?.matches ?? false);

  function syncMobileViewport(): void {
    isMobile.value = mobileQuery?.matches ?? false;
  }

  function handleDrawerDragging(dragging: boolean): void {
    isResizingDrawer.value = dragging;
    if (protocol.value === "ansi") {
      void nextTick(() => {
        fit();
      });
    }
  }

  function handleDrawerResize(): void {
    if (protocol.value === "ansi") {
      void nextTick(() => {
        fit();
      });
    }
  }

  let previousFocus: HTMLElement | null = null;
  let skipRestoreFocus = false;
  let pendingScrollRaf: number | undefined;
  let listeningOutsidePointerDown = false;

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
    getTerminalSelection,
  } = useMemberActivityDrawer(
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
    () =>
      [
        props.roomId,
        props.channelId,
        props.member?.id ?? "",
        props.member?.sessionId ?? "",
      ] as const,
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

  function capturePreviousFocus(): void {
    const active = typeof document !== "undefined" ? document.activeElement : null;
    previousFocus =
      active instanceof HTMLElement &&
      (!active.matches(".sidebar-member-more-button") || active.matches(":focus-visible"))
        ? active
        : null;
  }

  function restorePreviousFocus(): void {
    if (skipRestoreFocus) {
      skipRestoreFocus = false;
      return;
    }
    const active = typeof document !== "undefined" ? document.activeElement : null;
    const focusInsideDrawer = Boolean(drawerEl.value && active && drawerEl.value.contains(active));
    if (focusInsideDrawer && previousFocus?.isConnected) {
      previousFocus.focus({ preventScroll: true });
    }
  }

  function handleOutsidePointerDown(event: PointerEvent): void {
    if (!props.open) {
      return;
    }
    if (shouldDismissActivityDrawerOnPointerDown(event, drawerEl.value)) {
      emit("close");
    }
  }

  function syncOutsidePointerListener(active: boolean): void {
    if (typeof document === "undefined") {
      return;
    }
    if (active && !listeningOutsidePointerDown) {
      document.addEventListener("pointerdown", handleOutsidePointerDown, true);
      listeningOutsidePointerDown = true;
    } else if (!active && listeningOutsidePointerDown) {
      document.removeEventListener("pointerdown", handleOutsidePointerDown, true);
      listeningOutsidePointerDown = false;
    }
  }

  onMounted(() => {
    syncMobileViewport();
    mobileQuery?.addEventListener?.("change", syncMobileViewport);
    if (props.open) {
      skipRestoreFocus = false;
      capturePreviousFocus();
      drawerEl.value?.focus({ preventScroll: true });
      syncOutsidePointerListener(true);
    }
  });

  watch(
    () => props.open,
    (open) => {
      syncOutsidePointerListener(open);
      if (open) {
        skipRestoreFocus = false;
        capturePreviousFocus();
        void nextTick(() => {
          drawerEl.value?.focus({ preventScroll: true });
        });
      } else {
        cancelPendingScroll();
        stickyBottom.disconnect();
        restorePreviousFocus();
        isAtBottom.value = true;
        hasUnreadOutput.value = false;
      }
    },
  );

  onBeforeUnmount(() => {
    mobileQuery?.removeEventListener?.("change", syncMobileViewport);
    syncOutsidePointerListener(false);
    cancelPendingScroll();
    stickyBottom.disconnect();
    restorePreviousFocus();
  });

  function handleClear(): void {
    clear();
    stickyBottom.markPinned(true);
    isAtBottom.value = true;
    hasUnreadOutput.value = false;
  }

  async function copyWithToast(text: string): Promise<void> {
    await safeCopyText(text, {
      onSuccess: () => {
        toasts.success({ key: "terminal.activity.copied" });
      },
      onError: () => {
        toasts.error({ key: "notice.copyFailed" });
      },
    });
  }

  function getWindowSelection(): Selection | null {
    if (typeof window === "undefined" || typeof window.getSelection !== "function") {
      return null;
    }
    return window.getSelection();
  }

  function handleActivityContextMenu(event: MouseEvent): void {
    const selectionText = snapshotSelectionWithinContainer(
      getWindowSelection(),
      scrollViewport.value,
    );
    const items =
      viewMode.value === "activity"
        ? buildActivityStreamContextMenuItems({
            selectionText,
            t,
            onCopySelection: (text) => copyWithToast(text),
            onExpandAll: expandAll,
            onCollapseAll: collapseAll,
            onSwitchToRaw: () => setViewMode("raw"),
            onClearView: handleClear,
          })
        : buildRawLogContextMenuItems({
            selectionText,
            hasRawLog: Boolean(rawLogText.value),
            t,
            onCopySelection: (text) => copyWithToast(text),
            onCopyAllLogs: () => copyWithToast(rawLogText.value),
            onSwitchToActivity: () => setViewMode("activity"),
            onClearView: handleClear,
          });
    openContextMenuFromEvent(event, {
      targetEl: null,
      ariaLabel: t("terminal.title", { name: props.member?.name ?? "" }),
      items,
    });
  }

  function handleTerminalContextMenu(event: MouseEvent): void {
    const selectionText = resolveTerminalSelectionText({
      getTerminalSelection,
      getWindowSelection,
      container: terminalHost.value,
    });
    const items = buildTerminalCanvasContextMenuItems({
      selectionText,
      t,
      onCopySelection: (text) => copyWithToast(text),
      onClearTerminal: handleClear,
    });
    openContextMenuFromEvent(event, {
      targetEl: null,
      ariaLabel: t("terminal.title", { name: props.member?.name ?? "" }),
      items,
    });
  }

  function handleMessageMember(): void {
    if (!props.member || props.member.kind !== "agent" || props.member.deletedAt) {
      return;
    }
    skipRestoreFocus = true;
    emit("message", props.member);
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
</script>
