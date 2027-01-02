<template>
  <div ref="workbenchRoot" class="room-workbench">
    <SplitterGroup
      v-if="!mobile"
      :key="compact ? 'compact' : 'wide'"
      direction="horizontal"
      class="room-splitter"
    >
      <SplitterPanel
        id="room-navigation-panel"
        ref="navigationPanel"
        v-slot="{ isCollapsed }"
        class="room-sidebar-panel"
        size-unit="px"
        :order="0"
        :default-size="panelPreferences.collapsed.navigation ? 40 : initialNavigationWidth"
        :min-size="220"
        :max-size="420"
        :collapsed-size="40"
        collapsible
      >
        <div v-if="isCollapsed" class="room-panel-rail">
          <slot name="rail-switcher" />
          <DesktopPeerSwitcher v-if="desktopPeerAvailable" rail @mousedown.stop @touchstart.stop />
          <RemoteInstanceButton
            v-else-if="showRemoteHostButton"
            rail
            @mousedown.stop
            @touchstart.stop
          />
          <AppTooltip :text="t('sidebar.openNavigation')" :shortcut="leftSidebarShortcutKeys">
            <button
              type="button"
              class="icon-button room-panel-restore"
              :aria-label="t('sidebar.openLeft')"
              :aria-keyshortcuts="leftSidebarAriaKeyshortcuts"
              aria-controls="room-navigation-panel"
              :aria-expanded="false"
              @click="restoreNavigation"
            >
              <AppIcon name="panel-left-open" />
            </button>
          </AppTooltip>
        </div>
        <template v-else>
          <slot name="sidebar" :close-navigation="closeNavigation" />
          <div class="room-panel-footer">
            <DesktopPeerSwitcher v-if="desktopPeerAvailable" @mousedown.stop @touchstart.stop />
            <RemoteInstanceButton
              v-else-if="showRemoteHostButton"
              @mousedown.stop
              @touchstart.stop
            />
            <AppTooltip :text="t('sidebar.collapseLeft')" :shortcut="leftSidebarShortcutKeys">
              <button
                type="button"
                class="icon-button room-panel-collapse"
                :aria-label="t('sidebar.collapseLeft')"
                :aria-keyshortcuts="leftSidebarAriaKeyshortcuts"
                aria-controls="room-navigation-panel"
                :aria-expanded="true"
                @mousedown.stop
                @touchstart.stop
                @click="navigationPanel?.collapse()"
              >
                <AppIcon name="panel-left-close" />
              </button>
            </AppTooltip>
          </div>
        </template>
      </SplitterPanel>
      <SplitterResizeHandle
        class="room-resize-handle"
        :aria-label="t('sidebar.resizeLeft')"
        @keydown.capture="guardCollapsedResize($event, navigationPanel?.isCollapsed)"
      />
      <SplitterPanel :order="1" :min-size="30" class="room-main-panel">
        <slot />
      </SplitterPanel>
      <SplitterResizeHandle
        v-if="!compact && !detailsDisabled"
        class="room-resize-handle room-details-resize-handle"
        :class="{ 'is-hidden': detailsHandleHidden }"
        :disabled="detailsHandleHidden"
        :tabindex="detailsHandleHidden ? -1 : 0"
        :aria-label="t('sidebar.resizeRight')"
        @dragging="detailsDragging = $event"
        @keydown.capture="handleDetailsResizeKeydown"
      />
      <SplitterPanel
        v-if="!compact && !detailsDisabled"
        id="room-details-panel"
        ref="detailsPanel"
        v-slot="{ isCollapsed }"
        class="room-details-panel"
        size-unit="px"
        :order="2"
        :default-size="panelPreferences.collapsed.details ? 0 : initialDetailsWidth"
        :min-size="minDetailsWidth"
        :max-size="maxDetailsWidth"
        :collapsed-size="0"
        collapsible
        @resize="recordDetailsSize"
      >
        <div v-if="!isCollapsed" class="room-context-panel">
          <slot name="details" :collapse="collapseDetails" :drawer="false" />
        </div>
      </SplitterPanel>
    </SplitterGroup>
    <template v-else>
      <slot />
    </template>
    <DialogRoot
      v-if="compact && !detailsDisabled"
      :open="detailsOpen"
      @update:open="updateDetailsOpen"
    >
      <DialogPortal>
        <DialogOverlay class="room-drawer-overlay" />
        <DialogContent
          v-if="!mobile"
          class="room-details-drawer-host"
          :aria-describedby="undefined"
          @close-auto-focus="restoreDetailsFocus"
          @escape-key-down="handleDetailsEscapeKeyDown"
          @interact-outside="handleDetailsInteractOutside"
        >
          <DialogTitle class="sr-only">{{ t("sidebar.details") }}</DialogTitle>
          <AppResizableDrawer
            :resizable="true"
            storage-key="detailsDrawer"
            :default-width="360"
            :min-width="260"
            :max-width="640"
            :resize-label="t('sidebar.resizeRight')"
            position="fixed"
            :z-index="31"
          >
            <div class="room-context-panel room-details-drawer is-in-resizable-host">
              <slot name="details" :collapse="collapseDetails" :drawer="true" />
            </div>
          </AppResizableDrawer>
        </DialogContent>
        <DialogContent
          v-else
          class="room-context-panel room-details-drawer"
          :aria-describedby="undefined"
          @close-auto-focus="restoreDetailsFocus"
          @escape-key-down="handleDetailsEscapeKeyDown"
          @interact-outside="handleDetailsInteractOutside"
        >
          <DialogTitle class="sr-only">{{ t("sidebar.details") }}</DialogTitle>
          <slot name="details" :collapse="collapseDetails" :drawer="true" />
        </DialogContent>
      </DialogPortal>
    </DialogRoot>
  </div>
</template>

<script setup lang="ts">
  import {
    DialogContent,
    DialogOverlay,
    DialogPortal,
    DialogRoot,
    DialogTitle,
    SplitterGroup,
    SplitterPanel,
    SplitterResizeHandle,
  } from "reka-ui";
  import { computed, nextTick, onActivated, onBeforeUnmount, onDeactivated, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import AppResizableDrawer, { clampDrawerWidth } from "@/components/AppResizableDrawer.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import DesktopPeerSwitcher from "@/domains/remote/DesktopPeerSwitcher.vue";
  import { useDesktopPeerSwitcher } from "@/domains/remote/desktopPeerSwitcher";
  import RemoteInstanceButton from "@/domains/remote/RemoteInstanceButton.vue";
  import {
    setDesktopNavigationInset,
    setDesktopSidebarMounted,
  } from "@/domains/room/desktopSidebarState";
  import { isAndroidShell } from "@/services/capacitorShell";
  import {
    isContextMenuDismissEvent,
    isContextMenuOpen,
    isInteractionInContextMenuHost,
  } from "@/services/contextMenu";
  import { formatAriaKeyshortcuts, formatShortcutKeys } from "@/services/keyboardShortcuts";
  import { useBackHandler } from "@/services/mobileBack";
  import { useRemoteContext } from "@/services/remoteContext";
  import { usePanelPreferencesStore } from "@/stores/panelPreferences";

  const { t } = useI18n();
  const remote = useRemoteContext();
  const { available: desktopPeerAvailable } = useDesktopPeerSwitcher();
  const props = withDefaults(
    defineProps<{
      detailsOpen: boolean;
      filesMode?: boolean;
      hideDetails?: boolean;
      trackDesktopSidebar?: boolean;
    }>(),
    {
      filesMode: false,
      hideDetails: false,
      trackDesktopSidebar: true,
    },
  );
  const emit = defineEmits<{
    openDetails: [];
    collapseDetails: [];
    toggleDetails: [];
    detailsVisibilityChange: [visible: boolean];
  }>();
  const initialNavigationWidth = 280;
  const minDetailsWidth = 220;
  const maxDetailsWidth = 640;
  const defaultDetailsWidth = 300;
  const panelPreferences = usePanelPreferencesStore();
  const initialDetailsWidth = computed(() =>
    clampDrawerWidth(
      panelPreferences.widths.detailsPanel ?? defaultDetailsWidth,
      minDetailsWidth,
      maxDetailsWidth,
    ),
  );
  const navigationPanel = ref<InstanceType<typeof SplitterPanel>>();
  const detailsPanel = ref<InstanceType<typeof SplitterPanel>>();
  const mobileQuery = window.matchMedia("(max-width: 720px)");
  const compactQuery = window.matchMedia("(max-width: 1024px)");
  const mobile = ref(mobileQuery.matches);
  const workbenchRoot = ref<HTMLElement | null>(null);
  const compact = ref(compactQuery.matches);
  const detailsDragging = ref(false);
  let detailsKeyboardResizing = false;
  let lastExpandedDetailsWidth = initialDetailsWidth.value;
  const showRemoteHostButton = computed(
    () => remote.accessMode.value !== "local" || isAndroidShell(),
  );
  const desktopShortcutsEnabled = computed(() => !mobile.value && !isAndroidShell());
  const leftSidebarShortcutKeys = computed(() =>
    desktopShortcutsEnabled.value ? formatShortcutKeys("toggle-left-sidebar") : [],
  );
  const leftSidebarAriaKeyshortcuts = computed(() =>
    desktopShortcutsEnabled.value ? formatAriaKeyshortcuts("toggle-left-sidebar") : undefined,
  );
  const detailsCollapsed = computed(
    () => detailsPanel.value?.isCollapsed ?? panelPreferences.collapsed.details,
  );
  const detailsHandleHidden = computed(() => detailsCollapsed.value && !detailsDragging.value);
  const detailsDisabled = computed(() => props.filesMode || props.hideDetails);
  const detailsVisible = computed(() =>
    detailsDisabled.value ? false : compact.value ? props.detailsOpen : !detailsCollapsed.value,
  );
  let previousDetailsFocus: HTMLElement | null = null;
  let changingViewport = false;

  watch(
    detailsVisible,
    (visible) => {
      emit("detailsVisibilityChange", visible);
    },
    { immediate: true },
  );

  function syncViewport(): void {
    if (mobile.value === mobileQuery.matches && compact.value === compactQuery.matches) {
      return;
    }
    changingViewport = true;
    detailsDragging.value = false;
    mobile.value = mobileQuery.matches;
    compact.value = compactQuery.matches;
    void nextTick(() => {
      changingViewport = false;
    });
  }

  function savePanelState(panel: "navigation" | "details", collapsed: boolean): void {
    if (!changingViewport) {
      panelPreferences.setCollapsed(panel, collapsed);
    }
  }

  function collapseDetails(): void {
    if (!compact.value) {
      detailsPanel.value?.collapse();
    } else {
      emit("collapseDetails");
    }
  }

  function closeNavigation(): void {}

  function updateDetailsOpen(open: boolean): void {
    if (!open) {
      emit("collapseDetails");
    }
  }

  function restoreDetailsFocus(event: Event): void {
    if (previousDetailsFocus?.isConnected) {
      event.preventDefault();
      previousDetailsFocus.focus({ preventScroll: true });
    }
  }

  function shouldBlockDetailsDismiss(event: Event): boolean {
    return (
      isContextMenuOpen() ||
      isContextMenuDismissEvent(event) ||
      isInteractionInContextMenuHost(event)
    );
  }

  function handleDetailsEscapeKeyDown(event: Event): void {
    if (shouldBlockDetailsDismiss(event)) {
      event.preventDefault();
    }
  }

  function handleDetailsInteractOutside(event: Event): void {
    if (shouldBlockDetailsDismiss(event)) {
      event.preventDefault();
    }
  }

  function guardCollapsedResize(event: KeyboardEvent, collapsed: boolean | undefined): void {
    if (
      event.key === "Enter" ||
      (collapsed &&
        ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End"].includes(event.key))
    ) {
      event.preventDefault();
    }
  }

  function handleDetailsResizeKeydown(event: KeyboardEvent): void {
    guardCollapsedResize(event, detailsPanel.value?.isCollapsed);
    if (
      !event.defaultPrevented &&
      ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End"].includes(event.key)
    ) {
      detailsKeyboardResizing = true;
      queueMicrotask(() => {
        detailsKeyboardResizing = false;
      });
    }
  }

  function recordDetailsSize(size: number): void {
    if (size >= minDetailsWidth) {
      const clamped = clampDrawerWidth(size, minDetailsWidth, maxDetailsWidth);
      lastExpandedDetailsWidth = clamped;
      if (!changingViewport && (detailsDragging.value || detailsKeyboardResizing)) {
        panelPreferences.setWidth("detailsPanel", clamped);
      }
    }
  }

  function restoreNavigation(): void {
    navigationPanel.value?.resize(initialNavigationWidth);
  }

  function restoreDetails(): void {
    detailsPanel.value?.resize(lastExpandedDetailsWidth);
  }

  function toggleNavigation(): void {
    if (mobile.value) {
      return;
    }
    if (navigationPanel.value?.isCollapsed) {
      restoreNavigation();
    } else {
      navigationPanel.value?.collapse();
    }
  }

  function expandNavigation(): void {
    if (mobile.value) {
      return;
    }
    if (navigationPanel.value?.isCollapsed) {
      restoreNavigation();
    }
  }

  function expandDetails(): void {
    if (detailsDisabled.value) {
      return;
    }
    if (compact.value) {
      emit("openDetails");
      return;
    }
    if (detailsPanel.value?.isCollapsed) {
      restoreDetails();
    }
  }

  function toggleDetails(): void {
    if (mobile.value || detailsDisabled.value) {
      return;
    }
    if (compact.value) {
      emit("toggleDetails");
      return;
    }
    if (detailsPanel.value?.isCollapsed) {
      restoreDetails();
    } else {
      detailsPanel.value?.collapse();
    }
  }

  defineExpose({
    expandNavigation,
    toggleNavigation,
    expandDetails,
    toggleDetails,
  });

  watch(
    () => props.detailsOpen,
    (open) => {
      if (!open) {
        return;
      }
      if (!compact.value) {
        emit("collapseDetails");
        return;
      }
      previousDetailsFocus =
        document.activeElement instanceof HTMLElement ? document.activeElement : null;
    },
  );

  watch(
    () => navigationPanel.value?.isCollapsed,
    (collapsed, previous) => {
      if (typeof collapsed === "boolean" && typeof previous === "boolean") {
        savePanelState("navigation", collapsed);
      }
    },
    { flush: "sync" },
  );

  watch(
    () => detailsPanel.value?.isCollapsed,
    (collapsed, previous) => {
      if (typeof collapsed === "boolean" && typeof previous === "boolean") {
        savePanelState("details", collapsed);
      }
    },
    { flush: "sync" },
  );

  watch(
    () => detailsPanel.value?.isCollapsed,
    (collapsed) => {
      if (collapsed) {
        emit("collapseDetails");
      }
    },
  );

  const workbenchActive = ref(true);
  let navigationResizeObserver: ResizeObserver | undefined;

  function syncNavigationInset(): void {
    if (!props.trackDesktopSidebar) {
      return;
    }
    if (!workbenchActive.value || mobile.value) {
      setDesktopNavigationInset(0);
      return;
    }
    const navEl = (navigationPanel.value as { $el?: HTMLElement } | undefined)?.$el;
    const rootEl = workbenchRoot.value;
    if (!navEl || !rootEl) {
      setDesktopNavigationInset(0);
      return;
    }
    setDesktopNavigationInset(
      navEl.getBoundingClientRect().right - rootEl.getBoundingClientRect().left,
    );
  }

  function disconnectNavigationObserver(): void {
    navigationResizeObserver?.disconnect();
    navigationResizeObserver = undefined;
  }

  function observeNavigationPanel(): void {
    disconnectNavigationObserver();
    if (
      !props.trackDesktopSidebar ||
      !workbenchActive.value ||
      mobile.value ||
      typeof ResizeObserver === "undefined"
    ) {
      syncNavigationInset();
      return;
    }
    const navEl = (navigationPanel.value as { $el?: HTMLElement } | undefined)?.$el;
    if (!navEl) {
      syncNavigationInset();
      return;
    }
    navigationResizeObserver = new ResizeObserver(syncNavigationInset);
    navigationResizeObserver.observe(navEl);
    if (workbenchRoot.value) {
      navigationResizeObserver.observe(workbenchRoot.value);
    }
    syncNavigationInset();
  }

  watch(
    [workbenchActive, mobile, () => props.trackDesktopSidebar],
    ([isActive, isMobile, trackSidebar]) => {
      if (trackSidebar) {
        setDesktopSidebarMounted(isActive && !isMobile);
      }
      void nextTick(() => {
        observeNavigationPanel();
      });
    },
    { immediate: true },
  );

  watch(
    () => navigationPanel.value?.isCollapsed,
    () => {
      void nextTick(syncNavigationInset);
    },
  );

  mobileQuery.addEventListener("change", syncViewport);
  compactQuery.addEventListener("change", syncViewport);
  useBackHandler(
    () => compact.value && props.detailsOpen,
    () => emit("collapseDetails"),
  );
  onActivated(() => {
    workbenchActive.value = true;
  });
  onDeactivated(() => {
    workbenchActive.value = false;
    disconnectNavigationObserver();
    if (props.trackDesktopSidebar) {
      setDesktopNavigationInset(0);
    }
    emit("collapseDetails");
  });
  onBeforeUnmount(() => {
    workbenchActive.value = false;
    disconnectNavigationObserver();
    if (props.trackDesktopSidebar) {
      setDesktopSidebarMounted(false);
      setDesktopNavigationInset(0);
    }
    mobileQuery.removeEventListener("change", syncViewport);
    compactQuery.removeEventListener("change", syncViewport);
  });
</script>
