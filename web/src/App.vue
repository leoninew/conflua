<template>
  <div class="app-shell">
    <header class="app-header" :class="{ 'is-settings-header': isSettingsRoute }">
      <template v-if="isSettingsRoute">
        <button
          type="button"
          class="app-settings-back"
          :aria-label="t('settings.backToWorkspace')"
          @click="leaveSettings"
        >
          <AppIcon name="arrow-left" />
          <span>{{ mobile ? t("settings.back") : t("settings.backToWorkspace") }}</span>
        </button>
        <span class="app-header-sep" aria-hidden="true" />
        <h1 class="app-settings-title">{{ t("settings.title") }}</h1>
        <div class="app-navigation-spacer" />
        <div v-if="!mobile && activeHostSummary" class="app-settings-host-summary">
          <span class="app-settings-host-prefix">{{ t("settings.currentHost") }}</span>
          <strong class="app-settings-host-name" :title="activeHostSummary.label">{{
            activeHostSummary.label
          }}</strong>
          <span class="app-host-mode-tag">{{ activeHostSummary.modeLabel }}</span>
        </div>
        <AppMenu v-if="canRunWorkspaceSession && !mobile" />
      </template>
      <template v-else>
        <RouterLink
          v-if="!mobile || !showRoomNavigation"
          :to="homeLocation"
          class="app-brand"
          :aria-label="t('settings.home')"
        >
          <img class="brand-mark" :src="brandIconUrl" alt="" width="32" height="32" />
          <span>Conflua</span>
        </RouterLink>
        <span v-if="showRoomNavigation && !mobile" class="app-header-slash" aria-hidden="true"
          >/</span
        >
        <nav
          v-if="showRoomNavigation"
          :aria-label="t('settings.navigation')"
          class="app-navigation"
        >
          <RoomSwitcher />
        </nav>
        <div v-else class="app-navigation-spacer" />
        <DropdownMenuRoot v-if="activePeer && !mobile && !isSettingsRoute" :modal="false">
          <DropdownMenuTrigger as-child>
            <button
              type="button"
              class="app-remote-context-badge"
              :title="`${t(`remoteAccess.source.${activePeer.mode}`)} · ${activePeer.label}`"
              :aria-label="`${t('peers.switcher')} · ${activePeer.label}`"
            >
              <AppIcon name="monitor-cloud" class="app-remote-context-icon" />
              <span class="app-host-mode-tag">{{
                t(`remoteAccess.source.${activePeer.mode}`)
              }}</span>
              <span class="app-remote-context-name">{{ activePeer.label }}</span>
            </button>
          </DropdownMenuTrigger>
          <DropdownMenuPortal>
            <DropdownMenuContent
              class="room-switcher-menu app-remote-context-menu"
              side="bottom"
              align="end"
              :side-offset="8"
              :collision-padding="12"
            >
              <DropdownMenuItem class="room-menu-action" @select="switchTarget(undefined)">
                <AppIcon name="monitor" />{{ t("peers.backLocal") }}
              </DropdownMenuItem>
              <DropdownMenuItem class="room-menu-action" @select="openRemoteHostsSettings">
                <AppIcon name="settings" />{{ t("peers.manageHosts") }}
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenuPortal>
        </DropdownMenuRoot>
        <AppMenu v-if="showAppMenu" :session-ready="canRunWorkspaceSession" :mobile="mobile" />
      </template>
    </header>
    <div
      v-if="remoteAccess.available.value && remoteAccess.snapshot.value?.pendingPairings.length"
      class="pairing-alert"
      role="status"
    >
      <span>{{
        t("remoteAccess.pendingNotice", {
          device: remoteAccess.snapshot.value.pendingPairings[0].deviceLabel,
          code: remoteAccess.snapshot.value.pendingPairings[0].confirmCode,
        })
      }}</span>
      <RouterLink
        :to="{ name: 'preferences', hash: '#settings-remote-auth' }"
        @click="reviewLocalAccess"
        >{{ t("remoteAccess.review") }}</RouterLink
      >
    </div>
    <div
      v-if="preferences.error && currentRoute.name === 'preferences'"
      class="preferences-alert"
      role="status"
    >
      <span>{{ translateMessage(preferences.error) }}</span>
      <button type="button" @click="preferences.load">{{ t("common.retry") }}</button>
    </div>
    <main>
      <RouterView v-if="!switching && !peerBlocked" v-slot="{ Component, route }">
        <KeepAlive :max="1">
          <component :is="Component" :key="keepAliveKey(route)" />
        </KeepAlive>
      </RouterView>
      <div v-else-if="peerBlocked" class="preferences-alert" role="status">
        {{ t("peers.needsPairing", { name: activePeer?.label }) }}
        <button type="button" @click="switchTarget(undefined)">{{ t("peers.backLocal") }}</button>
      </div>
    </main>
    <footer v-if="showAppDeviceFooter" class="app-device-footer" :aria-label="t('peers.switcher')">
      <DesktopPeerSwitcher v-if="peerSwitcher.available.value" />
      <RemoteInstanceButton
        v-else-if="showRemoteHostButton"
        :session-ready="canRunWorkspaceSession"
      />
    </footer>
    <DesktopPeerModals v-if="desktopPeersEnabled" />
    <AppToasts />
    <RemoteInstanceDialog />
    <DesktopExitDialog />
  </div>
</template>

<script setup lang="ts">
  import {
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed, nextTick, onMounted, onScopeDispose, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import {
    RouterLink,
    RouterView,
    useRoute,
    useRouter,
    type RouteLocationNormalizedLoaded,
  } from "vue-router";

  import AppIcon from "@/components/AppIcon.vue";
  import AppMenu from "@/components/AppMenu.vue";
  import AppToasts from "@/components/AppToasts.vue";
  import DesktopExitDialog from "@/components/DesktopExitDialog.vue";
  import { useVisualViewport } from "@/composables/useVisualViewport";
  import DesktopPeerModals from "@/domains/remote/DesktopPeerModals.vue";
  import DesktopPeerSwitcher from "@/domains/remote/DesktopPeerSwitcher.vue";
  import { provideDesktopPeerSwitcher } from "@/domains/remote/desktopPeerSwitcher";
  import { resolveAppMenuHostSwitchAction } from "@/domains/remote/hostSwitchEntry";
  import { closeInstanceSwitcher } from "@/domains/remote/instanceSwitcher";
  import RemoteInstanceButton from "@/domains/remote/RemoteInstanceButton.vue";
  import RemoteInstanceDialog from "@/domains/remote/RemoteInstanceDialog.vue";
  import {
    shouldShowAppDeviceFooter,
    useDesktopSidebarMounted,
  } from "@/domains/room/desktopSidebarState";
  import RoomSwitcher from "@/domains/room/RoomSwitcher.vue";
  import { translateMessage } from "@/i18n";
  import { upgradeCacheStorage } from "@/services/cacheStorageUpgrade";
  import {
    canOpenAndroidGatewayManager,
    getAndroidShellInfo,
    isAndroidShell,
    syncAndroidAppearance,
  } from "@/services/capacitorShell";
  import { initRemoteAccessBridge, useRemoteAccessBridge } from "@/services/remoteAccessBridge";
  import {
    activePeer,
    activePeerId,
    initializeRemoteContextFromLocation,
    isDesktopShell,
    isLocalTarget,
    selectDesktopPeer,
    useRemoteContext,
  } from "@/services/remoteContext";
  import type { RemotePeerTargetView } from "@/services/remotePeersApi";
  import { useNavigationActivity } from "@/stores/navigationActivity";
  import { usePreferencesStore } from "@/stores/preferences";

  const { t } = useI18n();
  const currentRoute = useRoute();
  const router = useRouter();
  const switching = ref(false);
  const peerBlocked = computed(
    () => !!activePeer.value && activePeer.value.status !== "authorized",
  );
  const preferences = usePreferencesStore();
  const activity = useNavigationActivity();
  const remote = useRemoteContext();
  const remoteAccess = useRemoteAccessBridge();
  const mounted = ref(false);
  const desktopShell = ref(isDesktopShell());
  const mobileQuery = window.matchMedia("(max-width: 720px)");
  const mobile = ref(mobileQuery.matches);
  function syncMobileViewport(): void {
    mobile.value = mobileQuery.matches;
  }

  useVisualViewport();

  const remoteReady = computed(
    () => desktopShell.value || remote.remoteMode.value || remote.gateAvailable.value !== undefined,
  );
  const canRunWorkspaceSession = computed(
    () =>
      remoteReady.value &&
      !switching.value &&
      !peerBlocked.value &&
      (!remote.remoteMode.value ||
        (Boolean(remote.instanceId.value) && remote.authState.value === "authorized")),
  );
  const desktopPeersEnabled = computed(
    () => remoteReady.value && remote.accessMode.value === "local",
  );
  const peerSwitcher = provideDesktopPeerSwitcher(desktopPeersEnabled, desktopShell, switchTarget);
  const desktopSidebarMounted = useDesktopSidebarMounted();
  const isRemoteRoute = computed(
    () => currentRoute.name === "remote-picker" || currentRoute.name === "remote-pair",
  );
  const isSettingsRoute = computed(() => currentRoute.name === "preferences");
  const showRoomNavigation = computed(
    () => canRunWorkspaceSession.value && !isRemoteRoute.value && !isSettingsRoute.value,
  );
  const showRemoteHostButton = computed(
    () => remote.accessMode.value !== "local" || isAndroidShell(),
  );
  const showAppDeviceFooter = computed(() =>
    shouldShowAppDeviceFooter({
      isSettingsRoute: isSettingsRoute.value,
      routeName: currentRoute.name,
      mobile: mobile.value,
      desktopSidebarMounted: desktopSidebarMounted.value,
      hasDeviceSwitcher: peerSwitcher.available.value || showRemoteHostButton.value,
    }),
  );
  const homeLocation = computed(() =>
    remote.remoteMode.value && !canRunWorkspaceSession.value
      ? { name: remote.accessMode.value === "lan" ? "remote-pair" : "remote-picker" }
      : { name: "room" },
  );
  const activeHostSummary = computed(() => {
    if (activePeer.value) {
      return {
        label: activePeer.value.label,
        modeLabel: t(`remoteAccess.source.${activePeer.value.mode}`),
      };
    }
    if (remote.accessMode.value === "lan") {
      const shellGateway = getAndroidShellInfo()?.activeGateway;
      return {
        label: remote.lanLabel.value || shellGateway?.label || remote.instanceId.value || "LAN",
        modeLabel: t("remoteAccess.source.lan"),
      };
    }
    if (remote.accessMode.value === "gate") {
      const knownLabel = remote.knownInstances.value.find(
        (entry) => entry.instanceId === remote.instanceId.value,
      )?.label;
      return {
        label: knownLabel || remote.instanceId.value || t("remoteAccess.source.gate"),
        modeLabel: t("remoteAccess.source.gate"),
      };
    }
    return {
      label: peerSwitcher.localLabel.value || t("peers.local"),
      modeLabel: t("peers.localTag"),
    };
  });

  watch(isRemoteRoute, (onRemoteRoute) => {
    if (onRemoteRoute) {
      closeInstanceSwitcher();
    }
  });

  function leaveSettings(): void {
    const state = window.history.state as { settingsFromMenu?: boolean } | null;
    if (state?.settingsFromMenu && window.history.length > 1) {
      router.back();
      return;
    }
    void router.push(homeLocation.value);
  }

  const showAppMenu = computed(
    () =>
      canRunWorkspaceSession.value ||
      resolveAppMenuHostSwitchAction({
        isAndroidShell: canOpenAndroidGatewayManager(),
        accessMode: remote.accessMode.value,
        hasActivePeer: Boolean(activePeer.value),
        canRunWorkspaceSession: canRunWorkspaceSession.value,
        routeName: currentRoute.name,
        mobile: mobile.value,
      }) !== null,
  );

  function openRemoteHostsSettings(): void {
    void router.push({
      name: "preferences",
      hash: "#settings-remote-hosts",
      state: { settingsFromMenu: true },
    });
  }

  function keepAliveKey(route: RouteLocationNormalizedLoaded): string {
    const instanceSuffix = activePeerId.value
      ? `:peer:${activePeerId.value}`
      : remote.remoteMode.value
        ? `:${remote.instanceId.value ?? "none"}`
        : "";
    if (route.name === "remote-picker") {
      return "remote-picker";
    }
    if (route.name === "remote-pair") {
      return `remote-pair${instanceSuffix}`;
    }
    if (route.name === "preferences") {
      return `preferences${instanceSuffix}`;
    }
    return `room-workbench${instanceSuffix}`;
  }

  async function switchTarget(target?: RemotePeerTargetView) {
    if (switching.value || (activePeerId.value === target?.targetId && !peerBlocked.value)) {
      return;
    }
    switching.value = true;
    try {
      await nextTick();
      await router.replace({ name: "room" });
      selectDesktopPeer(target);
    } finally {
      switching.value = false;
    }
  }

  function reviewLocalAccess() {
    if (peerBlocked.value) {
      selectDesktopPeer(undefined);
    }
  }

  function updateDesktopShell() {
    if (!desktopShell.value && isDesktopShell()) {
      desktopShell.value = true;
      initializeRemoteContextFromLocation();
    }
  }

  onMounted(() => {
    mobileQuery.addEventListener("change", syncMobileViewport);
    window.addEventListener("pywebviewready", updateDesktopShell);
    updateDesktopShell();
    syncAndroidAppearance(preferences.theme, preferences.resolvedLanguage);
    mounted.value = true;
  });
  onScopeDispose(() => {
    mobileQuery.removeEventListener("change", syncMobileViewport);
    window.removeEventListener("pywebviewready", updateDesktopShell);
  });

  watch(
    () => currentRoute.name,
    (name) => {
      if (isDesktopShell() || (name && remote.accessMode.value === "local")) {
        initRemoteAccessBridge();
      }
    },
    { immediate: true },
  );

  watch(
    [mounted, canRunWorkspaceSession, activePeerId],
    ([isMounted, allowed], _, onCleanup) => {
      if (!isMounted || !allowed) {
        return;
      }
      if (isLocalTarget()) {
        upgradeCacheStorage();
      }
      const unsubscribe = activity.subscribe();
      void preferences.load();
      onCleanup(() => {
        unsubscribe();
      });
    },
    { immediate: true },
  );

  watch(
    () => currentRoute.fullPath,
    () => {
      if (currentRoute.name === "room" || currentRoute.name === "room-entry") {
        return;
      }
      if (canRunWorkspaceSession.value) {
        activity.wake({ minIntervalMs: 2000 });
      }
    },
  );

  const brandIconUrl = `${import.meta.env.BASE_URL}conflua.png`;
</script>

<style scoped>
  .app-shell {
    position: fixed;
    inset: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  @media (max-width: 720px), (pointer: coarse) {
    .app-shell {
      top: var(--app-viewport-offset-top, 0px);
      bottom: auto;
      height: var(--app-viewport-height, 100dvh);
    }
  }
  .app-header {
    flex-shrink: 0;
  }
  .app-header-slash {
    color: hsl(var(--muted-foreground) / 0.55);
    font-size: var(--font-size-title);
    user-select: none;
  }
  .app-header-sep {
    width: 1px;
    height: 18px;
    background: hsl(var(--border));
    flex-shrink: 0;
  }
  .app-settings-back {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 34px;
    padding: 4px 10px;
    border: 1px solid hsl(var(--border));
    border-radius: 6px;
    background: hsl(var(--card));
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 500;
    white-space: nowrap;
  }
  .app-settings-back:hover {
    background: hsl(var(--muted));
  }
  .app-settings-back :deep(svg) {
    width: 16px;
    height: 16px;
  }
  .app-settings-title {
    margin: 0;
    font-size: var(--font-size-title);
    line-height: var(--line-height-title);
    font-weight: 600;
    white-space: nowrap;
  }
  .app-settings-host-summary {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--muted-foreground));
  }
  .app-settings-host-name {
    max-width: 180px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: hsl(var(--foreground));
    font-weight: 600;
  }
  .app-host-mode-tag {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    min-width: 42px;
    padding: 1px 6px;
    border-radius: 4px;
    background: hsl(var(--primary) / 0.1);
    color: hsl(var(--primary));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
    white-space: nowrap;
  }
  .app-remote-context-badge {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 240px;
    min-height: 32px;
    padding: 3px 8px;
    border: 1px solid hsl(var(--primary) / 0.32);
    border-radius: 6px;
    background: hsl(var(--primary) / 0.08);
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    transition: background-color 120ms ease;
  }
  .app-remote-context-badge:hover {
    background: hsl(var(--primary) / 0.14);
  }
  .app-remote-context-icon {
    flex: none;
    width: 15px;
    height: 15px;
    color: hsl(var(--primary));
  }
  .app-remote-context-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 500;
  }
  .app-mobile-nav-trigger {
    position: relative;
    flex: none;
    width: 40px;
    height: 40px;
  }
  .app-mobile-nav-dot {
    position: absolute;
    top: 8px;
    right: 8px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: hsl(var(--new-message));
  }
  .app-navigation-spacer {
    flex: 1 1 auto;
    min-width: 0;
  }
  main {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
  }
  .app-device-footer {
    display: flex;
    align-items: center;
    justify-content: flex-start;
    flex-shrink: 0;
    min-height: calc(44px + env(safe-area-inset-bottom));
    padding: 4px max(12px, env(safe-area-inset-right)) max(4px, env(safe-area-inset-bottom))
      max(8px, env(safe-area-inset-left));
    border-top: 1px solid hsl(var(--border));
    background: hsl(var(--card));
  }
  .app-device-footer :deep(.desktop-peer-menubar),
  .app-device-footer :deep(.remote-instance-button) {
    flex: 0 1 auto;
    max-width: min(320px, 100%);
  }
  .preferences-alert {
    display: flex;
    flex-shrink: 0;
    gap: 12px;
    padding: 8px 16px;
    border-bottom: 1px solid hsl(var(--warning) / 0.25);
    background: hsl(var(--warning) / 0.1);
    color: hsl(var(--warning));
  }
  .preferences-alert button {
    font-weight: 500;
    text-decoration: none;
  }
  .pairing-alert {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
    padding: 10px 16px;
    border-bottom: 1px solid hsl(var(--warning) / 0.4);
    background: hsl(var(--warning) / 0.18);
    color: hsl(var(--foreground));
  }
  .pairing-alert a {
    color: hsl(var(--primary));
    font-weight: 500;
    text-decoration: none;
  }
</style>
