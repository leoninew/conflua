<template>
  <div class="room-workbench">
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
        v-if="!compact && !filesMode"
        class="room-resize-handle"
        :aria-label="t('sidebar.resizeRight')"
        @keydown.capture="guardCollapsedResize($event, detailsPanel?.isCollapsed)"
      />
      <SplitterPanel
        v-if="!compact && !filesMode"
        id="room-details-panel"
        ref="detailsPanel"
        v-slot="{ isCollapsed }"
        class="room-details-panel"
        size-unit="px"
        :order="2"
        :default-size="panelPreferences.collapsed.details ? 40 : initialDetailsWidth"
        :min-size="220"
        :max-size="420"
        :collapsed-size="40"
        collapsible
      >
        <div v-if="isCollapsed" class="room-panel-rail">
          <AppTooltip :text="t('sidebar.openDetails')" :shortcut="rightPanelShortcutKeys">
            <button
              type="button"
              class="icon-button room-panel-restore"
              :aria-label="t('sidebar.openRight')"
              :aria-keyshortcuts="rightPanelAriaKeyshortcuts"
              aria-controls="room-details-panel"
              :aria-expanded="false"
              @click="restoreDetails"
            >
              <AppIcon name="panel-right-open" />
            </button>
          </AppTooltip>
        </div>
        <template v-else>
          <div class="room-context-panel">
            <slot name="details" :collapse="collapseDetails" />
          </div>
          <div class="room-panel-footer">
            <AppTooltip :text="t('sidebar.collapseRight')" :shortcut="rightPanelShortcutKeys">
              <button
                type="button"
                class="icon-button room-panel-collapse"
                :aria-label="t('sidebar.collapseRight')"
                :aria-keyshortcuts="rightPanelAriaKeyshortcuts"
                aria-controls="room-details-panel"
                :aria-expanded="true"
                @mousedown.stop
                @touchstart.stop
                @click="collapseDetails"
              >
                <AppIcon name="panel-right-close" />
              </button>
            </AppTooltip>
          </div>
        </template>
      </SplitterPanel>
    </SplitterGroup>
    <template v-else>
      <slot />
    </template>
    <DialogRoot v-if="compact && !filesMode" :open="detailsOpen" @update:open="updateDetailsOpen">
      <DialogPortal>
        <DialogOverlay class="room-drawer-overlay" />
        <DialogContent
          class="room-context-panel room-details-drawer"
          :aria-describedby="undefined"
          @close-auto-focus="restoreDetailsFocus"
        >
          <DialogTitle class="sr-only">{{ t("sidebar.details") }}</DialogTitle>
          <slot name="details" :collapse="collapseDetails" />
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
  import AppTooltip from "@/components/AppTooltip.vue";
  import DesktopPeerSwitcher from "@/domains/remote/DesktopPeerSwitcher.vue";
  import { useDesktopPeerSwitcher } from "@/domains/remote/desktopPeerSwitcher";
  import RemoteInstanceButton from "@/domains/remote/RemoteInstanceButton.vue";
  import { setDesktopSidebarMounted } from "@/domains/room/desktopSidebarState";
  import { isAndroidShell } from "@/services/capacitorShell";
  import { formatAriaKeyshortcuts, formatShortcutKeys } from "@/services/keyboardShortcuts";
  import { useBackHandler } from "@/services/mobileBack";
  import { useRemoteContext } from "@/services/remoteContext";
  import { usePanelPreferencesStore } from "@/stores/panelPreferences";

  const { t } = useI18n();
  const remote = useRemoteContext();
  const { available: desktopPeerAvailable } = useDesktopPeerSwitcher();
  const props = defineProps<{
    detailsOpen: boolean;
    filesMode?: boolean;
  }>();
  const emit = defineEmits<{
    collapseDetails: [];
    toggleDetails: [];
    detailsVisibilityChange: [visible: boolean];
  }>();
  const initialNavigationWidth = 280;
  const initialDetailsWidth = 300;
  const panelPreferences = usePanelPreferencesStore();
  const navigationPanel = ref<InstanceType<typeof SplitterPanel>>();
  const detailsPanel = ref<InstanceType<typeof SplitterPanel>>();
  const mobileQuery = window.matchMedia("(max-width: 720px)");
  const compactQuery = window.matchMedia("(max-width: 1024px)");
  const mobile = ref(mobileQuery.matches);
  const compact = ref(compactQuery.matches);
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
  const rightPanelShortcutKeys = computed(() =>
    desktopShortcutsEnabled.value ? formatShortcutKeys("toggle-right-panel") : [],
  );
  const rightPanelAriaKeyshortcuts = computed(() =>
    desktopShortcutsEnabled.value ? formatAriaKeyshortcuts("toggle-right-panel") : undefined,
  );
  const detailsVisible = computed(() =>
    props.filesMode
      ? false
      : compact.value
        ? props.detailsOpen
        : !(detailsPanel.value?.isCollapsed ?? panelPreferences.collapsed.details),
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

  function guardCollapsedResize(event: KeyboardEvent, collapsed: boolean | undefined): void {
    if (
      event.key === "Enter" ||
      (collapsed &&
        ["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End"].includes(event.key))
    ) {
      event.preventDefault();
    }
  }

  function restoreNavigation(): void {
    navigationPanel.value?.resize(initialNavigationWidth);
  }

  function restoreDetails(): void {
    detailsPanel.value?.resize(initialDetailsWidth);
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

  function toggleDetails(): void {
    if (mobile.value) {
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
    toggleDetails,
  });

  watch(
    () => props.detailsOpen,
    (open) => {
      if (open) {
        previousDetailsFocus =
          document.activeElement instanceof HTMLElement ? document.activeElement : null;
      }
      if (open && !compact.value && detailsPanel.value?.isCollapsed) {
        restoreDetails();
      }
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
  watch(
    [workbenchActive, mobile],
    ([isActive, isMobile]) => {
      setDesktopSidebarMounted(isActive && !isMobile);
    },
    { immediate: true },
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
    emit("collapseDetails");
  });
  onBeforeUnmount(() => {
    workbenchActive.value = false;
    setDesktopSidebarMounted(false);
    mobileQuery.removeEventListener("change", syncViewport);
    compactQuery.removeEventListener("change", syncViewport);
  });
</script>
