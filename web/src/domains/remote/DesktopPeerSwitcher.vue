<template>
  <AppTooltip v-if="headerIcon" :text="t('peers.connectionsTitle')">
    <button
      type="button"
      class="icon-button desktop-peer-rail-trigger desktop-peer-header-trigger"
      :class="{ 'is-remote': Boolean(activePeer) }"
      :aria-label="t('peers.connectionsTitle')"
      @click="openConnectionsPage"
    >
      <AppIcon name="monitor-cloud" />
    </button>
  </AppTooltip>
  <div v-else class="desktop-peer-menubar" :class="{ 'is-rail': rail }">
    <DropdownMenuRoot :modal="false" :open="menuOpen" @update:open="handleMenuOpenChange">
      <DropdownMenuTrigger
        v-if="rail"
        class="icon-button room-panel-restore desktop-peer-rail-trigger"
        :class="{ 'is-remote': Boolean(activePeer) }"
        :disabled="connecting"
        :title="triggerTitle"
        :aria-label="`${t('peers.switcher')} · ${activeDisplayName}`"
        :aria-keyshortcuts="switchDeviceAriaKeyshortcuts"
      >
        <AppIcon :name="activeIcon" />
      </DropdownMenuTrigger>
      <DropdownMenuTrigger
        v-else
        class="remote-instance-button"
        :class="{ 'is-remote': Boolean(activePeer) }"
        :disabled="connecting"
        :title="triggerTitle"
        :aria-label="`${t('peers.switcher')} · ${activeDisplayName}`"
        :aria-keyshortcuts="switchDeviceAriaKeyshortcuts"
      >
        <ArrowLeftRight
          class="remote-instance-icon"
          :size="15"
          :stroke-width="1.8"
          aria-hidden="true"
        />
        <span class="remote-instance-id">{{ activeDisplayName }}</span>
        <span v-if="inDrawer || switchDeviceShortcutKeys.length > 0" class="remote-instance-action">
          <span v-if="inDrawer" class="remote-instance-action-label">{{
            t("peers.switcher")
          }}</span>
          <span v-else class="remote-instance-shortcut-keys" aria-hidden="true">
            <kbd
              v-for="(key, index) in switchDeviceShortcutKeys"
              :key="`${index}:${key}`"
              class="remote-instance-shortcut-kbd"
            >
              {{ key }}
            </kbd>
          </span>
        </span>
      </DropdownMenuTrigger>
      <DropdownMenuPortal :disabled="inDrawer">
        <DropdownMenuContent
          class="room-switcher-menu desktop-peer-menu"
          :class="{ 'is-keyboard-nav': keyboardNavActive }"
          :side="rail ? 'right' : 'top'"
          :align="rail ? 'end' : 'start'"
          :side-offset="8"
          :collision-padding="12"
          :aria-label="t('peers.switcher')"
          loop
          @keydown="handleMenuKeydown"
          @pointermove="handleMenuPointerMove"
          @open-auto-focus="handleOpenAutoFocus"
          @close-auto-focus="handleCloseAutoFocus"
        >
          <div class="peer-menu-list">
            <div class="peer-menu-card peer-menu-local-card" :class="{ 'is-active': !activePeer }">
              <div class="peer-menu-local-row">
                <DropdownMenuItem
                  class="peer-menu-item peer-menu-local"
                  :class="{ 'is-active': !activePeer }"
                  :aria-current="!activePeer ? 'true' : undefined"
                  :title="`${localDisplayName} · ${t('peers.localTag')}`"
                  @select="chooseLocal"
                >
                  <AppIcon name="monitor" class="peer-menu-icon" />
                  <span class="peer-menu-label">{{ localDisplayName }}</span>
                </DropdownMenuItem>
                <DropdownMenuItem
                  v-if="remoteAccess.available.value"
                  class="peer-menu-local-action"
                  :aria-label="t('remoteAccess.localAddressesAction')"
                  :title="t('remoteAccess.localAddressesAction')"
                  @select="openAddresses"
                >
                  <AppIcon name="link" class="peer-menu-local-action-icon" />
                </DropdownMenuItem>
              </div>
            </div>
            <template v-for="group in deviceGroups" :key="group.id">
              <div
                v-if="group.endpoints.length === 1"
                class="peer-menu-card"
                :class="{ 'is-active': group.hasActiveEndpoint }"
              >
                <DropdownMenuItem
                  class="peer-menu-item peer-menu-single"
                  :class="{
                    'is-active': group.endpoints[0].isActive,
                    'is-offline':
                      !group.endpoints[0].isActive && group.endpoints[0].liveStatus === 'offline',
                  }"
                  :aria-current="group.endpoints[0].isActive ? 'true' : undefined"
                  :aria-label="formatEndpointAriaLabel(group.label, group.endpoints[0])"
                  :title="formatEndpointTooltip(group.endpoints[0])"
                  @select="connect(group.endpoints[0].target)"
                >
                  <span class="peer-menu-name-row">
                    <AppIcon name="monitor-cloud" class="peer-menu-icon" />
                    <span class="peer-menu-label">{{ group.label }}</span>
                    <template v-if="!group.endpoints[0].address">
                      <span
                        v-if="group.endpoints[0].statusBadge"
                        class="status-badge"
                        :data-tone="peerStatusTone(group.endpoints[0].statusBadge)"
                      >
                        {{ t(`peers.${group.endpoints[0].statusBadge}`) }}
                      </span>
                      <span
                        v-if="group.endpoints[0].liveStatus === 'checking'"
                        class="device-live-status peer-live-status"
                        data-status="checking"
                        aria-busy="true"
                        aria-hidden="true"
                      >
                        <AppSpinner class="device-status-spinner" />
                      </span>
                      <span
                        v-else-if="group.endpoints[0].liveStatus === 'offline'"
                        class="device-live-status peer-live-status"
                        data-status="offline"
                        :title="t('peers.liveStatus.offline')"
                        aria-hidden="true"
                      >
                        <span class="device-live-status-label">
                          {{ t("peers.liveStatus.offline") }}
                        </span>
                      </span>
                    </template>
                  </span>
                  <span v-if="group.endpoints[0].address" class="peer-menu-address-row">
                    <AppIcon
                      :name="group.endpoints[0].icon"
                      class="peer-menu-icon is-endpoint peer-menu-address-icon"
                    />
                    <span class="peer-menu-endpoint-main">
                      <span class="peer-menu-address">{{ group.endpoints[0].address }}</span>
                      <span
                        v-if="group.endpoints[0].statusBadge"
                        class="status-badge"
                        :data-tone="peerStatusTone(group.endpoints[0].statusBadge)"
                      >
                        {{ t(`peers.${group.endpoints[0].statusBadge}`) }}
                      </span>
                    </span>
                    <span
                      v-if="group.endpoints[0].liveStatus === 'checking'"
                      class="device-live-status peer-live-status"
                      data-status="checking"
                      aria-busy="true"
                      aria-hidden="true"
                    >
                      <AppSpinner class="device-status-spinner" />
                    </span>
                    <span
                      v-else-if="group.endpoints[0].liveStatus === 'offline'"
                      class="device-live-status peer-live-status"
                      data-status="offline"
                      :title="t('peers.liveStatus.offline')"
                      aria-hidden="true"
                    >
                      <span class="device-live-status-label">
                        {{ t("peers.liveStatus.offline") }}
                      </span>
                    </span>
                  </span>
                </DropdownMenuItem>
              </div>
              <DropdownMenuGroup
                v-else
                class="peer-menu-card peer-device-group"
                :class="{ 'is-active': group.hasActiveEndpoint }"
                :aria-label="group.label"
              >
                <DropdownMenuLabel class="peer-device-group-header" :title="group.label">
                  <AppIcon name="monitor-cloud" class="peer-menu-icon" />
                  <span class="peer-menu-label">{{ group.label }}</span>
                </DropdownMenuLabel>
                <div class="peer-device-endpoints">
                  <DropdownMenuItem
                    v-for="ep in group.endpoints"
                    :key="ep.id"
                    class="peer-menu-item peer-menu-endpoint"
                    :class="{
                      'is-active': ep.isActive,
                      'is-offline': !ep.isActive && ep.liveStatus === 'offline',
                    }"
                    :aria-current="ep.isActive ? 'true' : undefined"
                    :aria-label="formatEndpointAriaLabel(group.label, ep)"
                    :title="formatEndpointTooltip(ep)"
                    @select="connect(ep.target)"
                  >
                    <AppIcon :name="ep.icon" class="peer-menu-icon is-endpoint" />
                    <span class="peer-menu-endpoint-main">
                      <span class="peer-menu-endpoint-address">{{ ep.address }}</span>
                      <span
                        v-if="ep.statusBadge"
                        class="status-badge"
                        :data-tone="peerStatusTone(ep.statusBadge)"
                      >
                        {{ t(`peers.${ep.statusBadge}`) }}
                      </span>
                    </span>
                    <span
                      v-if="ep.liveStatus === 'checking'"
                      class="device-live-status peer-live-status"
                      data-status="checking"
                      aria-busy="true"
                      aria-hidden="true"
                    >
                      <AppSpinner class="device-status-spinner" />
                    </span>
                    <span
                      v-else-if="ep.liveStatus === 'offline'"
                      class="device-live-status peer-live-status"
                      data-status="offline"
                      :title="t('peers.liveStatus.offline')"
                      aria-hidden="true"
                    >
                      <span class="device-live-status-label">
                        {{ t("peers.liveStatus.offline") }}
                      </span>
                    </span>
                  </DropdownMenuItem>
                </div>
              </DropdownMenuGroup>
            </template>
          </div>
          <DropdownMenuSeparator class="peer-menu-separator" aria-hidden="true" />
          <div class="peer-menu-footer">
            <DropdownMenuItem class="room-menu-action peer-menu-footer-action" @select="add">
              <AppIcon name="plus" />
              <span>{{ t("peers.add") }}</span>
            </DropdownMenuItem>
            <DropdownMenuItem
              class="room-menu-action peer-menu-footer-manage"
              :title="t('peers.manageHosts')"
              @select="openConnectionsPage"
            >
              <AppIcon name="settings" />
              <span>{{ t("peers.manageHostsShort") }}</span>
            </DropdownMenuItem>
          </div>
        </DropdownMenuContent>
      </DropdownMenuPortal>
    </DropdownMenuRoot>
  </div>
</template>

<script setup lang="ts">
  import { ArrowLeftRight } from "@lucide/vue";
  import {
    DropdownMenuContent,
    DropdownMenuGroup,
    DropdownMenuItem,
    DropdownMenuLabel,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed, onActivated, onDeactivated, onScopeDispose, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRouter } from "vue-router";

  import AppIcon from "@/components/AppIcon.vue";
  import AppSpinner from "@/components/AppSpinner.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import {
    buildUnreachableToastMessage,
    describePeerSwitchError,
  } from "@/domains/remote/connectionsError";
  import {
    buildPeerMenuGroups,
    peerModeIcon,
    type PeerMenuEndpoint,
  } from "@/domains/remote/peerMenuGroups";
  import { formatEndpointTitle, peerStatusTone } from "@/domains/settings/unifiedDeviceTypes";
  import { describeApiError } from "@/services/api";
  import {
    formatAriaKeyshortcuts,
    formatShortcutKeys,
    formatShortcutText,
    useKeyboardShortcut,
  } from "@/services/keyboardShortcuts";
  import { useRemoteAccessBridge } from "@/services/remoteAccessBridge";
  import { activePeer, syncActiveDesktopPeer } from "@/services/remoteContext";
  import {
    checkPeerAccess,
    listPeerDirectory,
    type RemotePeerTargetView,
  } from "@/services/remotePeersApi";
  import { useToastsStore } from "@/stores/toasts";
  import { useDesktopPeerSwitcher } from "./desktopPeerSwitcher";

  const props = defineProps<{ inDrawer?: boolean; rail?: boolean; headerIcon?: boolean }>();
  const emit = defineEmits<{ select: [] }>();
  const { t } = useI18n();
  const router = useRouter();
  const {
    available,
    localLabel,
    targets,
    liveStatuses,
    setLiveStatus,
    pruneLiveStatuses,
    probeTargetStatus,
    openAddDialog,
    openLocalAddresses,
    openPairing,
    select,
  } = useDesktopPeerSwitcher();
  const remoteAccess = useRemoteAccessBridge();
  const toasts = useToastsStore();
  const connecting = ref(false);
  const menuOpen = ref(false);
  const keyboardNavActive = ref(false);
  const keepAliveActive = ref(true);
  const KEYBOARD_NAV_KEYS = new Set(["ArrowUp", "ArrowDown", "Home", "End"]);
  let openedByShortcut = false;
  let suppressCloseAutoFocus = false;
  let previousFocus: HTMLElement | null = null;
  const localDisplayName = computed(() => localLabel.value || t("peers.local"));
  const activeDisplayName = computed(() => activePeer.value?.label ?? localDisplayName.value);
  const activeIcon = computed(() => peerModeIcon(activePeer.value?.mode));
  const switchDeviceShortcutKeys = computed(() => formatShortcutKeys("switch-device"));
  const switchDeviceShortcutText = computed(() => formatShortcutText("switch-device"));
  const switchDeviceAriaKeyshortcuts = computed(() => formatAriaKeyshortcuts("switch-device"));
  const baseTriggerTitle = computed(() => {
    if (activePeer.value) {
      return `${t("peers.switcher")} · ${activePeer.value.label} (${t(`peers.channel.${activePeer.value.mode}`)})`;
    }
    return localLabel.value
      ? `${t("peers.switcher")} · ${localLabel.value} (${t("peers.localTag")})`
      : t("peers.switcher");
  });
  const triggerTitle = computed(() =>
    switchDeviceShortcutText.value
      ? `${baseTriggerTitle.value} (${switchDeviceShortcutText.value})`
      : baseTriggerTitle.value,
  );

  const deviceGroups = computed(() =>
    buildPeerMenuGroups(targets.value, activePeer.value?.targetId, liveStatuses.value),
  );
  const controller = new AbortController();
  let listRequest: AbortController | undefined;
  let probeRequest: AbortController | undefined;
  onActivated(() => {
    keepAliveActive.value = true;
  });
  onDeactivated(() => {
    keepAliveActive.value = false;
    openedByShortcut = false;
    suppressCloseAutoFocus = false;
    previousFocus = null;
    keyboardNavActive.value = false;
    menuOpen.value = false;
  });
  watch(menuOpen, (open) => {
    if (!open) {
      keyboardNavActive.value = false;
    }
  });
  onScopeDispose(() => {
    controller.abort();
    listRequest?.abort();
    probeRequest?.abort();
  });

  function handleMenuOpenChange(open: boolean): void {
    keyboardNavActive.value = false;
    menuOpen.value = open;
    void refreshMenu(open);
  }

  function handleMenuKeydown(event: KeyboardEvent): void {
    if (event.altKey || event.ctrlKey || event.metaKey || event.isComposing) {
      return;
    }
    if (KEYBOARD_NAV_KEYS.has(event.key)) {
      keyboardNavActive.value = true;
    }
  }

  function handleMenuPointerMove(): void {
    if (keyboardNavActive.value) {
      keyboardNavActive.value = false;
    }
  }

  function toggleMenuByShortcut(): void {
    if (menuOpen.value) {
      handleMenuOpenChange(false);
      return;
    }
    openedByShortcut = true;
    suppressCloseAutoFocus = false;
    previousFocus =
      typeof document !== "undefined" && document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;
    handleMenuOpenChange(true);
  }

  function handleOpenAutoFocus(event: Event): void {
    if (!openedByShortcut) {
      return;
    }
    const contentEl =
      event.target instanceof HTMLElement
        ? event.target
        : event.currentTarget instanceof HTMLElement
          ? event.currentTarget
          : null;
    if (!contentEl) {
      return;
    }
    const targetItem =
      contentEl.querySelector<HTMLElement>(
        '[data-reka-collection-item][aria-current="true"]:not([data-disabled])',
      ) ?? contentEl.querySelector<HTMLElement>("[data-reka-collection-item]:not([data-disabled])");
    if (targetItem) {
      event.preventDefault();
      targetItem.focus();
    }
  }

  function handleCloseAutoFocus(event: Event): void {
    const wasShortcut = openedByShortcut;
    const restoreTarget = previousFocus;
    openedByShortcut = false;
    previousFocus = null;
    if (suppressCloseAutoFocus) {
      suppressCloseAutoFocus = false;
      event.preventDefault();
      return;
    }
    if (wasShortcut && restoreTarget?.isConnected) {
      event.preventDefault();
      restoreTarget.focus();
    }
  }

  useKeyboardShortcut("switch-device", toggleMenuByShortcut, {
    enabled: () =>
      !props.headerIcon && keepAliveActive.value && (available?.value ?? true) && !connecting.value,
    allowWhenModalOpen: () => menuOpen.value,
  });

  async function refreshMenu(open: boolean) {
    listRequest?.abort();
    probeRequest?.abort();
    if (!open) {
      return;
    }
    listRequest = new AbortController();
    const { signal } = listRequest;
    try {
      const directory = await listPeerDirectory(signal);
      if (!signal.aborted) {
        targets.value = directory.targets;
        localLabel.value = directory.localLabel;
        pruneLiveStatuses(directory.targets.map((item) => item.targetId));
        const active = directory.targets.find(
          (item) => item.targetId === activePeer.value?.targetId,
        );
        if (active) {
          syncActiveDesktopPeer(active);
        }
        probeRequest = new AbortController();
        const probeSignal = probeRequest.signal;
        for (const item of directory.targets) {
          if (item.status !== "revoked") {
            void probeTargetStatus(item.targetId, probeSignal);
          }
        }
      }
    } catch (error) {
      if (!signal.aborted) {
        targets.value = [];
        toasts.error(describeApiError(error, "peers.failed"));
      }
    }
  }

  function chooseLocal() {
    suppressCloseAutoFocus = true;
    menuOpen.value = false;
    emit("select");
    select();
  }

  function openAddresses() {
    suppressCloseAutoFocus = true;
    menuOpen.value = false;
    emit("select");
    openLocalAddresses();
  }

  function add() {
    suppressCloseAutoFocus = true;
    menuOpen.value = false;
    emit("select");
    openAddDialog({ navigateOnSuccess: true });
  }

  function openConnectionsPage() {
    suppressCloseAutoFocus = true;
    menuOpen.value = false;
    emit("select");
    void router.push({ name: "preferences", hash: "#settings-remote-hosts" });
  }

  function formatEndpointTooltip(endpoint: PeerMenuEndpoint): string {
    const modeLabel = t(`peers.channel.${endpoint.target.mode}`);
    const address = formatEndpointTitle(
      endpoint.target.baseUrl,
      endpoint.target.mode,
      endpoint.target.serverDeviceId,
    );
    const statusText =
      endpoint.liveStatus && endpoint.liveStatus !== "checking"
        ? ` · ${t(`peers.liveStatus.${endpoint.liveStatus}`)}`
        : "";
    return `${modeLabel} · ${address}${statusText}`;
  }

  function formatEndpointAriaLabel(label: string, endpoint: PeerMenuEndpoint): string {
    const parts = [label, t(`peers.channel.${endpoint.target.mode}`), endpoint.address];
    if (endpoint.liveStatus && endpoint.liveStatus !== "checking") {
      parts.push(t(`peers.liveStatus.${endpoint.liveStatus}`));
    }
    return parts.filter(Boolean).join(" · ");
  }

  async function connect(target: RemotePeerTargetView) {
    if (connecting.value) {
      return;
    }
    suppressCloseAutoFocus = true;
    connecting.value = true;
    const { signal } = controller;
    try {
      const { state, target: verified } = await checkPeerAccess(target.targetId, signal);
      if (signal.aborted) {
        return;
      }
      if (state === "offline") {
        setLiveStatus(target.targetId, "offline");
        toasts.error(buildUnreachableToastMessage(target.label));
        return;
      }
      setLiveStatus(target.targetId, "online");
      menuOpen.value = false;
      emit("select");
      if (state === "authorized") {
        select(verified);
      } else {
        openPairing(verified, false, { navigateOnSuccess: true });
      }
    } catch (caught) {
      if (!signal.aborted) {
        setLiveStatus(target.targetId, "offline");
        toasts.error(describePeerSwitchError(caught, target.label));
      }
    } finally {
      connecting.value = false;
    }
  }

  defineExpose({
    menuOpen,
    keyboardNavActive,
    handleMenuKeydown,
    handleMenuPointerMove,
    handleOpenAutoFocus,
    handleCloseAutoFocus,
    chooseLocal,
  });
</script>

<style scoped>
  .desktop-peer-header-trigger {
    flex: none;
    width: 32px;
    height: 32px;
  }
  .desktop-peer-header-trigger :deep(svg) {
    width: 20px;
    height: 20px;
  }
  .desktop-peer-rail-trigger.is-remote {
    color: hsl(var(--primary));
  }
  :global(.room-switcher-menu.desktop-peer-menu) {
    width: clamp(256px, calc(var(--reka-dropdown-menu-trigger-width, 224px) + 48px), 308px);
    min-width: min(256px, calc(100vw - 24px));
    max-width: calc(100vw - 24px);
    max-height: var(--reka-dropdown-menu-content-available-height);
    padding: 6px;
    border-radius: var(--radius-md);
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }
  :global(.desktop-peer-menu svg) {
    flex-shrink: 0;
  }
  :global(.desktop-peer-menu .peer-menu-list) {
    display: grid;
    gap: 6px;
    max-height: min(300px, 48vh);
    overflow-y: auto;
  }
  :global(.desktop-peer-menu .peer-menu-card) {
    display: grid;
    gap: 2px;
    min-width: 0;
    padding: 2px;
    border: 1px solid hsl(var(--border) / 0.65);
    border-radius: var(--radius-sm);
    background: hsl(var(--muted) / 0.24);
    transition: border-color 120ms ease;
  }
  :global(.desktop-peer-menu .peer-menu-card.is-active) {
    border-color: hsl(var(--primary) / 0.32);
  }
  :global(.desktop-peer-menu .peer-device-group-header) {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    padding: 5px 8px 3px;
    color: hsl(var(--foreground));
    font-weight: 400;
    user-select: none;
  }
  :global(.desktop-peer-menu .peer-device-endpoints) {
    display: grid;
    gap: 2px;
  }
  :global(.desktop-peer-menu .peer-menu-item) {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-width: 0;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--foreground));
    cursor: pointer;
    outline: none;
    text-align: left;
    transition:
      background-color 120ms ease,
      color 120ms ease,
      opacity 120ms ease;
  }
  :global(.desktop-peer-menu .peer-menu-local-row) {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
  }
  :global(.desktop-peer-menu .peer-menu-local) {
    flex: 1 1 auto;
    width: auto;
    min-height: 34px;
    padding: 6px 8px;
  }
  :global(.desktop-peer-menu .peer-menu-local-action) {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    width: 34px;
    height: 34px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-xs);
    background: transparent;
    color: hsl(var(--muted-foreground));
    cursor: pointer;
    outline: none;
    transition:
      background-color 120ms ease,
      color 120ms ease;
  }
  :global(.desktop-peer-menu .peer-menu-local-action:hover),
  :global(.desktop-peer-menu .peer-menu-local-action[data-highlighted]) {
    background: hsl(var(--foreground) / 0.06);
    color: hsl(var(--foreground));
  }
  :global(.desktop-peer-menu .peer-menu-local-action-icon) {
    width: 15px;
    height: 15px;
  }
  :global(.desktop-peer-menu .peer-menu-single) {
    flex-direction: column;
    align-items: stretch;
    gap: 4px;
    padding: 6px 8px;
  }
  :global(.desktop-peer-menu .peer-menu-endpoint) {
    min-height: 30px;
    padding: 4px 8px 4px 31px;
    gap: 6px;
  }
  :global(.desktop-peer-menu .peer-menu-item:hover:not(.is-active)),
  :global(.desktop-peer-menu .peer-menu-item[data-highlighted]:not(.is-active)) {
    background: hsl(var(--foreground) / 0.06);
  }
  :global(.desktop-peer-menu .peer-menu-item.is-active) {
    background: var(--selection-background);
    color: hsl(var(--primary));
    font-weight: 500;
  }
  :global(.desktop-peer-menu .peer-menu-item.is-active:hover),
  :global(.desktop-peer-menu .peer-menu-item[data-highlighted].is-active) {
    background: color-mix(in srgb, hsl(var(--primary)) 16%, hsl(var(--card)));
  }
  :global(.desktop-peer-menu.is-keyboard-nav [data-highlighted]) {
    outline: 1.5px dashed hsl(var(--primary));
    outline-offset: -2px;
  }
  :global(.desktop-peer-menu .peer-menu-item.is-offline) {
    opacity: 0.62;
  }
  :global(.desktop-peer-menu .peer-menu-item.is-offline:hover),
  :global(.desktop-peer-menu .peer-menu-item.is-offline[data-highlighted]) {
    opacity: 0.92;
  }
  :global(.desktop-peer-menu .peer-menu-icon) {
    width: 15px;
    height: 15px;
    color: hsl(var(--muted-foreground));
    transition: color 120ms ease;
  }
  :global(.desktop-peer-menu .peer-menu-icon.is-endpoint) {
    width: 14px;
    height: 14px;
  }
  :global(.desktop-peer-menu .peer-menu-item:hover:not(.is-active) .peer-menu-icon),
  :global(.desktop-peer-menu .peer-menu-item[data-highlighted]:not(.is-active) .peer-menu-icon) {
    color: hsl(var(--foreground));
  }
  :global(.desktop-peer-menu .peer-menu-item.is-active .peer-menu-icon) {
    color: hsl(var(--primary));
  }
  :global(.desktop-peer-menu .peer-menu-name-row) {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  :global(.desktop-peer-menu .peer-menu-label) {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-body);
    line-height: 1.35;
  }
  :global(.desktop-peer-menu .peer-menu-address-row) {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    padding-left: 23px;
  }
  :global(.desktop-peer-menu .peer-menu-address) {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-caption);
    line-height: 1.35;
    font-weight: 400;
    font-variant-numeric: tabular-nums;
    color: hsl(var(--muted-foreground));
  }
  :global(.desktop-peer-menu .peer-menu-endpoint-main) {
    flex: 1 1 auto;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
  }
  :global(.desktop-peer-menu .peer-menu-endpoint-address) {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-caption);
    line-height: 1.35;
    font-weight: 400;
    font-variant-numeric: tabular-nums;
    color: hsl(var(--muted-foreground));
  }
  :global(.desktop-peer-menu .peer-menu-endpoint:hover:not(.is-active) .peer-menu-endpoint-address),
  :global(
    .desktop-peer-menu
      .peer-menu-endpoint[data-highlighted]:not(.is-active)
      .peer-menu-endpoint-address
  ) {
    color: hsl(var(--foreground));
  }
  :global(.desktop-peer-menu .peer-menu-item.is-active .peer-menu-address),
  :global(.desktop-peer-menu .peer-menu-item.is-active .peer-menu-endpoint-address) {
    color: hsl(var(--primary) / 0.85);
    font-weight: 500;
  }
  :global(.desktop-peer-menu .status-badge) {
    font-size: var(--font-size-caption);
    line-height: 1.3;
  }
  :global(.desktop-peer-menu .peer-live-status) {
    margin-left: auto;
  }
  :global(.desktop-peer-menu .peer-menu-separator) {
    height: 1px;
    margin: 5px 2px;
    background: hsl(var(--border) / 0.7);
  }
  :global(.desktop-peer-menu .peer-menu-footer) {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  :global(.desktop-peer-menu .peer-menu-footer-action),
  :global(.desktop-peer-menu .peer-menu-footer-manage) {
    min-height: 32px;
    padding: 4px 8px;
    gap: 6px;
    border-radius: var(--radius-sm);
    font-size: var(--font-size-body);
    line-height: 1.35;
  }
  :global(.desktop-peer-menu .peer-menu-footer-action) {
    flex: 1 1 auto;
  }
  :global(.desktop-peer-menu .peer-menu-footer-manage) {
    flex: none;
    color: hsl(var(--muted-foreground));
  }
  :global(.desktop-peer-menu .peer-menu-footer-manage:hover),
  :global(.desktop-peer-menu .peer-menu-footer-manage[data-highlighted]) {
    color: hsl(var(--foreground));
  }
  :global(.desktop-peer-menu .peer-menu-footer svg) {
    width: 15px;
    height: 15px;
  }
  @media (hover: none), (pointer: coarse) {
    :global(.desktop-peer-menu .peer-menu-local),
    :global(.desktop-peer-menu .peer-menu-single) {
      min-height: 44px;
    }
    :global(.desktop-peer-menu .peer-menu-local-action) {
      width: 44px;
      height: 44px;
    }
    :global(.desktop-peer-menu .peer-menu-endpoint) {
      min-height: 38px;
    }
    :global(.desktop-peer-menu .peer-menu-footer-action),
    :global(.desktop-peer-menu .peer-menu-footer-manage) {
      min-height: 36px;
    }
  }
</style>
