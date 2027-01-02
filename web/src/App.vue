<template>
  <div class="app-shell">
    <header class="app-header" :class="{ 'is-settings-header': isSecondaryHeader }">
      <template v-if="isSecondaryHeader">
        <h1 class="app-settings-title">
          {{ secondaryHeaderTitle }}
        </h1>
        <template v-if="isSettingsRoute && settingsDeviceName">
          <span class="app-header-slash" aria-hidden="true">/</span>
          <span class="app-settings-device" :title="settingsDeviceName">
            <AppIcon name="monitor" class="app-settings-device-icon" />
            <span class="app-settings-device-name">{{ settingsDeviceName }}</span>
          </span>
        </template>
        <div class="app-navigation-spacer" />
        <button
          v-if="showSecondaryBackButton"
          type="button"
          class="app-settings-back"
          :aria-label="t('settings.backToWorkspace')"
          @click="leaveSecondaryPage"
        >
          <AppIcon name="arrow-left" />
          <span>{{ t("settings.back") }}</span>
        </button>
        <template v-else>
          <RemoteInstanceButton v-if="isPairingRoute && showRemoteHostButton" header-icon />
          <AppMenu
            v-if="showAppMenu"
            :session-ready="canRunWorkspaceSession"
            :mobile="mobile"
            :desktop-shell="desktopShell"
          />
        </template>
      </template>
      <template v-else>
        <RouterLink
          v-if="!mobile || !showRoomNavigation"
          :to="homeLocation"
          class="app-brand"
          :aria-label="t('settings.home')"
          :title="t('settings.home')"
        >
          <img class="brand-mark" :src="brandIconUrl" alt="" width="32" height="32" />
          <span v-if="mobile">Conflua</span>
        </RouterLink>
        <nav
          v-if="showRoomNavigation"
          :aria-label="t('settings.navigation')"
          class="app-navigation"
        >
          <RoomSwitcher />
        </nav>
        <div v-else class="app-navigation-spacer" />
        <template v-if="showHeaderDeviceSwitcher">
          <ProjectDeviceShuttle v-if="mobile" variant="mobile" />
          <DesktopPeerSwitcher v-if="peerSwitcher.available.value" header-icon />
          <RemoteInstanceButton v-else-if="showRemoteHostButton" header-icon />
        </template>
        <AppMenu
          v-if="showAppMenu"
          :session-ready="canRunWorkspaceSession"
          :mobile="mobile"
          :desktop-shell="desktopShell"
        />
        <AppTooltip
          v-if="showAssistantButton"
          :text="assistantTooltipText"
          :shortcut="assistantShortcutKeys"
        >
          <button
            ref="assistantHeaderButtonRef"
            type="button"
            class="icon-button assistant-header-button"
            :class="{ 'is-active': assistantDrawerStore.open }"
            data-testid="assistant-header-button"
            :aria-label="t(assistantDrawerStore.open ? 'assistant.close' : 'assistant.open')"
            :aria-expanded="assistantDrawerStore.open"
            :aria-keyshortcuts="assistantAriaKeyshortcuts"
            @click="assistantDrawerStore.toggle()"
          >
            <AppIcon name="bot" />
            <span
              v-if="hasDirectAssistantIndicator"
              class="assistant-header-dot"
              data-testid="assistant-header-dot"
              aria-hidden="true"
            />
          </button>
        </AppTooltip>
      </template>
    </header>
    <div
      v-if="showGlobalNetworkBanner"
      class="app-network-banner"
      :class="`is-${globalNetworkBannerKind}`"
      role="status"
      aria-live="polite"
    >
      <AppIcon
        :name="globalNetworkBannerKind === 'offline' ? 'wifi-off' : 'check'"
        class="app-network-banner-icon"
      />
      <span>{{
        t(
          globalNetworkBannerKind === "offline"
            ? "connection.offlineBanner"
            : "connection.reconnectedBanner",
        )
      }}</span>
    </div>
    <div v-if="visiblePendingPairing && !mobileClient" class="pairing-alert" role="status">
      <span class="pairing-alert-content">
        <span>{{
          t("remoteAccess.pendingNotice", {
            device: visiblePendingPairing.deviceLabel,
          })
        }}</span>
        <RouterLink
          :to="{ name: 'preferences', hash: '#settings-remote-auth' }"
          @click="reviewLocalAccess"
          >{{ t("remoteAccess.review") }}</RouterLink
        >
      </span>
      <button
        type="button"
        class="icon-button pairing-alert-close"
        :aria-label="t('remoteAccess.dismissPendingNotice')"
        :title="t('remoteAccess.dismissPendingNotice')"
        @click="dismissPendingPairing(visiblePendingPairing.requestId)"
      >
        <AppIcon name="close" />
      </button>
    </div>
    <div
      v-if="preferences.error && currentRoute.name === 'preferences'"
      class="preferences-alert"
      role="status"
    >
      <span>{{ translateMessage(preferences.error) }}</span>
      <button type="button" @click="preferences.load({ local: true })">
        {{ t("common.retry") }}
      </button>
    </div>
    <main class="app-main" :style="mainStyle">
      <RouterView
        v-if="
          !switching &&
          ((!peerSwitcher.restoring.value && !peerBlocked) ||
            isSettingsRoute ||
            isConnectionsRoute ||
            isClientSettingsRoute)
        "
        v-slot="{ Component, route }"
      >
        <KeepAlive :max="1">
          <component :is="Component" :key="keepAliveKey(route)" />
        </KeepAlive>
      </RouterView>
      <div
        v-else-if="
          !peerSwitcher.restoring.value &&
          peerBlocked &&
          !isSettingsRoute &&
          !isConnectionsRoute &&
          !isClientSettingsRoute
        "
        class="preferences-alert"
        role="status"
      >
        {{ t("peers.needsPairing", { name: activePeer?.label }) }}
        <button type="button" @click="switchTarget(undefined)">{{ t("peers.backLocal") }}</button>
      </div>
      <MemberActivityDrawer
        v-if="activityTarget"
        :open="true"
        :room-id="activityTarget.roomId"
        :channel-id="activityTarget.channelId"
        :member="activityTarget.member"
        :session-name="activityTarget.sessionName"
        :runtime="activityTarget.runtime"
        :interrupting="memberActivityStore.interrupting"
        @close="memberActivityStore.close()"
        @interrupt="handleMemberActivityInterrupt"
        @message="handleMemberActivityMessage"
      />
      <GlobalAssistantDrawer
        v-if="assistantDrawerKeepAliveVisible"
        :mobile="mobile"
        @close="assistantDrawerStore.close()"
      />
    </main>
    <DesktopPeerModals v-if="desktopPeersEnabled" />
    <AppToasts />
    <AppContextMenuHost />
    <DesktopExitDialog />
    <ShortcutsHelpDialog
      v-if="!mobileClient"
      v-model:open="shortcutsHelpOpen"
      @close="shortcutsHelpOpen = false"
    />
    <div
      v-if="mobileWebSplash"
      class="mobile-splash-overlay"
      :class="{ 'is-fading': mobileWebSplashFading }"
      aria-hidden="true"
    >
      <div class="mobile-splash-center">
        <img class="mobile-splash-icon" :src="brandIconUrl" alt="" width="76" height="76" />
        <span class="mobile-splash-title">Conflua</span>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
  import {
    computed,
    defineAsyncComponent,
    nextTick,
    onBeforeUnmount,
    onMounted,
    onScopeDispose,
    ref,
    watch,
  } from "vue";
  import { useI18n } from "vue-i18n";
  import {
    RouterLink,
    RouterView,
    useRoute,
    useRouter,
    type RouteLocationNormalizedLoaded,
    type RouteLocationRaw,
  } from "vue-router";

  import AppContextMenuHost from "@/components/AppContextMenuHost.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AppMenu from "@/components/AppMenu.vue";
  import { resolveAppMenuVisibility } from "@/components/appMenuPolicy";
  import AppToasts from "@/components/AppToasts.vue";
  import AppTooltip from "@/components/AppTooltip.vue";
  import DesktopExitDialog from "@/components/DesktopExitDialog.vue";
  import ShortcutsHelpDialog from "@/components/ShortcutsHelpDialog.vue";
  import { useVisualViewport } from "@/composables/useVisualViewport";
  import DesktopPeerModals from "@/domains/remote/DesktopPeerModals.vue";
  import DesktopPeerSwitcher from "@/domains/remote/DesktopPeerSwitcher.vue";
  import { checkEntryAssetsChanged } from "@/domains/remote/assetVersionProbe";
  import {
    provideDesktopPeerSwitcher,
    type PeerSwitchDestination,
  } from "@/domains/remote/desktopPeerSwitcher";
  import { usePendingPairingAlert } from "@/domains/remote/pendingPairingAlert";
  import ProjectDeviceShuttle from "@/domains/remote/ProjectDeviceShuttle.vue";
  import { claimMobileWebColdSplash } from "@/domains/remote/remoteNavigation";
  import RemoteInstanceButton from "@/domains/remote/RemoteInstanceButton.vue";
  import { provideProjectShuttle } from "@/domains/remote/useProjectShuttle";
  import {
    isWorkspaceRouteName,
    provideWorkspaceReturnTarget,
    resolveSecondaryBackTarget,
    resolveWorkspaceScopeKey,
    snapshotWorkspaceLocation,
    type ScopedWorkspaceLocation,
    type WorkspaceRouteSnapshot,
  } from "@/domains/remote/workspaceReturn";
  import {
    shouldShowHeaderDeviceSwitcher,
    useDesktopNavigationInset,
    useDesktopSidebarMounted,
  } from "@/domains/room/desktopSidebarState";
  import { displayRoomName, isDirectRoom } from "@/domains/room/projectDisplay";
  import RoomSwitcher from "@/domains/room/RoomSwitcher.vue";
  import { translateMessage } from "@/i18n";
  import {
    notifyAppFrameReadinessChanged,
    scheduleInitialAppFrameReady,
  } from "@/services/appFrameReadiness";
  import {
    firstRouteParam,
    computeUnreadSummary,
    executeSoftRefresh,
    resolveActiveTitleRoomName,
    resolveGlobalNetworkBannerKind,
    resolveRouteRoomId,
    shouldShowGlobalNetworkBanner,
    shouldWakeActivityOnRouteChange,
  } from "@/services/appShellLogic";
  import { initAppUpdate } from "@/services/appUpdate";
  import { upgradeCacheStorage } from "@/services/cacheStorageUpgrade";
  import {
    initAndroidAlertBridge,
    isAndroidShell,
    notifyAndroidAppReady,
    onAndroidClientPreferencesChanged,
    registerAndroidTargetNavigationHandler,
  } from "@/services/capacitorShell";
  import { syncCurrentClientPreferencesToAndroid } from "@/services/clientPreferences";
  import { initDesktopContextMenuGuard } from "@/services/desktopContextMenuGuard";
  import { initDesktopShellUnreadBridge } from "@/services/desktopShellUx";
  import { useDocumentTitle } from "@/services/documentTitle";
  import {
    formatAriaKeyshortcuts,
    formatShortcutKeys,
    hasBlockingModalOpen,
    isShortcutRecording,
    provideShortcutsHelp,
    useKeyboardShortcut,
  } from "@/services/keyboardShortcuts";
  import { publishUnreadSummary } from "@/services/messageAlerts";
  import { useBackHandler } from "@/services/mobileBack";
  import { onNetworkReconnect, useNetworkStatus } from "@/services/networkStatus";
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
  import { onDesktopShellReady } from "@/services/shell/desktopBridge";
  import { initUiZoom } from "@/services/uiZoom";
  import {
    hasDirectAssistantActivity,
    hasOpenAssistantOverlay,
    shouldCloseAssistantDrawer,
    shouldShowAssistantButton,
    useAssistantDrawerStore,
  } from "@/stores/assistantDrawer";
  import { useChannelsStore } from "@/stores/channels";
  import { useDirectChatStore } from "@/stores/directChat";
  import { useMemberActivityStore } from "@/stores/memberActivity";
  import { useNavigationActivity } from "@/stores/navigationActivity";
  import { usePreferencesStore } from "@/stores/preferences";
  import { resetInstanceStores } from "@/stores/remoteSession";
  import { useRoomsStore } from "@/stores/rooms";
  import { useUiOrderStore } from "@/stores/uiOrder";
  import type { Member } from "@/services/roomApi";

  const MemberActivityDrawer = defineAsyncComponent(
    () => import("@/domains/room/MemberActivityDrawer.vue"),
  );
  const GlobalAssistantDrawer = defineAsyncComponent(
    () => import("@/domains/direct/GlobalAssistantDrawer.vue"),
  );

  const { t } = useI18n();
  const currentRoute = useRoute();
  const router = useRouter();
  const switching = ref(false);
  const softRefreshNonce = ref(0);
  const peerBlocked = computed(
    () => !!activePeer.value && activePeer.value.status !== "authorized",
  );
  const preferences = usePreferencesStore();
  const roomsStore = useRoomsStore();
  const channelsStore = useChannelsStore();
  const directChatStore = useDirectChatStore();
  const assistantDrawerStore = useAssistantDrawerStore();
  const assistantHeaderButtonRef = ref<HTMLButtonElement>();
  let assistantReturnFocusTarget: HTMLElement | null = null;
  const memberActivityStore = useMemberActivityStore();
  const uiOrder = useUiOrderStore();
  const activity = useNavigationActivity();
  const network = useNetworkStatus();
  const remote = useRemoteContext();
  const remoteAccess = useRemoteAccessBridge();
  const { visiblePairing: visiblePendingPairing, dismiss: dismissPendingPairing } =
    usePendingPairingAlert(
      remoteAccess.available,
      computed(() => remoteAccess.snapshot.value?.pendingPairings),
    );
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
  const desktopPeersEnabled = computed(
    () => remoteReady.value && remote.accessMode.value === "local",
  );
  const peerSwitcher = provideDesktopPeerSwitcher(desktopPeersEnabled, desktopShell, switchTarget);
  const canRunWorkspaceSession = computed(
    () =>
      remoteReady.value &&
      !switching.value &&
      !peerSwitcher.restoring.value &&
      !peerBlocked.value &&
      (!remote.remoteMode.value ||
        (Boolean(remote.serverDeviceId.value) && remote.authState.value === "authorized")),
  );
  provideProjectShuttle({ canRunWorkspaceSession, peerSwitcher });
  const desktopSidebarMounted = useDesktopSidebarMounted();
  const desktopNavigationInset = useDesktopNavigationInset();
  const activityTarget = computed(() =>
    isWorkspaceRouteName(currentRoute.name) ? memberActivityStore.target : null,
  );
  const activityLeftInset = computed(() =>
    mobile.value || !isWorkspaceRouteName(currentRoute.name) ? 0 : desktopNavigationInset.value,
  );
  const mainStyle = computed(() => ({
    "--member-activity-left-inset": `${activityLeftInset.value}px`,
  }));
  const activityIsDifferentScope = computed(() => {
    const current = activityTarget.value;
    const activeScope = memberActivityStore.activeScope;
    if (!current) {
      return false;
    }
    return (
      !isWorkspaceRouteName(currentRoute.name) ||
      !activeScope ||
      activeScope.roomId !== current.roomId ||
      activeScope.channelId !== current.channelId
    );
  });

  function activityChannelLocation(channelId: string): RouteLocationRaw {
    const query =
      remote.accessMode.value === "gate" && remote.serverDeviceId.value
        ? { device: remote.serverDeviceId.value }
        : undefined;
    return {
      name: "channel",
      params: { channelId },
      ...(query ? { query } : {}),
    };
  }

  function handleMemberActivityInterrupt(): void {
    void memberActivityStore.interruptTarget();
  }

  function handleMemberActivityMessage(member: Member): void {
    const current = memberActivityStore.target;
    if (!current) {
      return;
    }
    const shouldNavigate = activityIsDifferentScope.value;
    memberActivityStore.setPendingMessage(current.roomId, current.channelId, member.id);
    memberActivityStore.close();
    if (shouldNavigate) {
      void router.push(activityChannelLocation(current.channelId));
    }
  }

  useBackHandler(
    () => Boolean(activityTarget.value),
    () => memberActivityStore.close(),
  );
  useBackHandler(
    () => assistantDrawerStore.open,
    () => assistantDrawerStore.close(),
  );
  const isRemoteRoute = computed(
    () => currentRoute.name === "remote-picker" || currentRoute.name === "remote-pair",
  );
  const isPairingRoute = computed(() => currentRoute.name === "remote-pair");
  const isSettingsRoute = computed(() => currentRoute.name === "preferences");
  const isConnectionsRoute = computed(() => currentRoute.name === "connections");
  const isClientSettingsRoute = computed(() => currentRoute.name === "client-settings");
  const isSecondaryHeader = computed(
    () =>
      isSettingsRoute.value ||
      isConnectionsRoute.value ||
      isClientSettingsRoute.value ||
      isPairingRoute.value,
  );
  const secondaryHeaderTitle = computed(() => {
    if (isConnectionsRoute.value) {
      return t("peers.connectionsTitle");
    }
    if (isPairingRoute.value) {
      return t("remote.pairingTitle");
    }
    return t("settings.title");
  });
  const showSecondaryBackButton = computed(
    () =>
      isSettingsRoute.value ||
      isClientSettingsRoute.value ||
      (isConnectionsRoute.value && canRunWorkspaceSession.value),
  );
  const mobileClient = computed(() => !desktopShell.value && (isAndroidShell() || mobile.value));
  const shortcutsHelpOpen = ref(false);
  provideShortcutsHelp({
    open: () => {
      if (!mobileClient.value) {
        shortcutsHelpOpen.value = true;
      }
    },
  });
  const mobileWebSplash = ref(claimMobileWebColdSplash());
  const mobileWebSplashFading = ref(false);
  let mobileWebSplashFadeTimer: ReturnType<typeof setTimeout> | undefined;
  let mobileWebSplashSafetyTimer: ReturnType<typeof setTimeout> | undefined;
  let stopAndroidPreferencesListener: (() => void) | undefined;
  const showRoomNavigation = computed(
    () =>
      canRunWorkspaceSession.value &&
      !isRemoteRoute.value &&
      !isSettingsRoute.value &&
      !isConnectionsRoute.value &&
      !isClientSettingsRoute.value,
  );
  const showRemoteHostButton = computed(
    () => remote.accessMode.value !== "local" || isAndroidShell(),
  );
  const globalNetworkBannerKind = computed(() =>
    resolveGlobalNetworkBannerKind({
      isOnline: network.isOnline.value,
      reconnectedRecently: network.reconnectedRecently.value,
    }),
  );
  const showGlobalNetworkBanner = computed(() =>
    shouldShowGlobalNetworkBanner({
      showRoomNavigation: showRoomNavigation.value,
      isSecondaryHeader: isSecondaryHeader.value,
      bannerKind: globalNetworkBannerKind.value,
    }),
  );

  const activeTitleRoomName = computed(() =>
    resolveActiveTitleRoomName({
      canRunWorkspaceSession: canRunWorkspaceSession.value,
      routeName: currentRoute.name,
      roomIdParam: currentRoute.params.roomId,
      channelIdParam: currentRoute.params.channelId,
      rooms: roomsStore.rooms,
      hasChannel: (roomId, channelId) => Boolean(channelsStore.channel(roomId, channelId)),
      preferredRoomId: roomsStore.preferredRoomId(),
      formatRoomName: (room) => displayRoomName(room, t),
    }),
  );

  useDocumentTitle(() => ({
    pageTitle: isSecondaryHeader.value ? secondaryHeaderTitle.value : undefined,
    roomName: isSecondaryHeader.value ? undefined : activeTitleRoomName.value,
    hasUnread: activity.unread.size > 0,
  }));

  watch(
    () => activity.unread,
    (unread) => {
      publishUnreadSummary(computeUnreadSummary(unread));
    },
    { immediate: true },
  );

  const stopNetworkReconnect = onNetworkReconnect(() => {
    activity.wake({ minIntervalMs: 0 });
  });
  onBeforeUnmount(() => {
    stopNetworkReconnect();
  });
  const showHeaderDeviceSwitcher = computed(() =>
    shouldShowHeaderDeviceSwitcher({
      isSettingsRoute: isSettingsRoute.value,
      routeName: currentRoute.name,
      mobile: mobile.value,
      desktopSidebarMounted: desktopSidebarMounted.value,
      hasDeviceSwitcher: peerSwitcher.available.value || showRemoteHostButton.value,
    }),
  );
  const homeLocation = computed(() =>
    remote.remoteMode.value && !canRunWorkspaceSession.value
      ? { name: remote.accessMode.value === "lan" ? "remote-pair" : "connections" }
      : { name: "room" },
  );
  const settingsDeviceName = computed(() => peerSwitcher.localLabel.value || t("peers.local"));

  const workspaceScopeKey = computed(() =>
    resolveWorkspaceScopeKey({
      activePeerId: activePeerId.value,
      remoteMode: remote.remoteMode.value,
      serverDeviceId: remote.serverDeviceId.value,
    }),
  );
  let lastWorkspaceReturn: ScopedWorkspaceLocation | null = null;
  let lastClientSettingsReturn: WorkspaceRouteSnapshot | null = null;

  watch(
    [
      () => currentRoute.name,
      () => currentRoute.fullPath,
      workspaceScopeKey,
      canRunWorkspaceSession,
    ],
    ([routeName, , scope, sessionAllowed]) => {
      if (!sessionAllowed || (lastWorkspaceReturn && lastWorkspaceReturn.scope !== scope)) {
        lastWorkspaceReturn = null;
      }
      if (sessionAllowed && isWorkspaceRouteName(routeName)) {
        lastWorkspaceReturn = {
          scope,
          location: snapshotWorkspaceLocation(currentRoute),
        };
      }
      if (routeName === "connections" || routeName === "remote-pair") {
        lastClientSettingsReturn = snapshotWorkspaceLocation(currentRoute);
      } else if (sessionAllowed && isWorkspaceRouteName(routeName)) {
        lastClientSettingsReturn = null;
      }
    },
    { immediate: true },
  );

  function resolveWorkspaceReturnTarget(): RouteLocationRaw | null {
    if (lastWorkspaceReturn && lastWorkspaceReturn.scope === workspaceScopeKey.value) {
      return {
        path: lastWorkspaceReturn.location.path,
        query: { ...lastWorkspaceReturn.location.query },
        hash: lastWorkspaceReturn.location.hash,
      };
    }
    return null;
  }

  provideWorkspaceReturnTarget(resolveWorkspaceReturnTarget);

  function leaveSecondaryPage(): void {
    const target = resolveSecondaryBackTarget({
      recorded: lastWorkspaceReturn,
      fallbackLocation: isClientSettingsRoute.value ? lastClientSettingsReturn : null,
      currentScope: workspaceScopeKey.value,
      remoteMode: remote.remoteMode.value,
      canRunWorkspaceSession: canRunWorkspaceSession.value,
      accessMode: remote.accessMode.value,
      serverDeviceId: remote.serverDeviceId.value,
    });
    void router.push(target);
  }

  useBackHandler(
    () => isSecondaryHeader.value && showSecondaryBackButton.value,
    leaveSecondaryPage,
  );

  const showAppMenu = computed(
    () =>
      canRunWorkspaceSession.value ||
      (remoteReady.value && remote.remoteMode.value && !desktopShell.value),
  );

  const currentRoomForAssistant = computed(() => {
    const roomId = currentRouteRoomId();
    return roomId ? roomsStore.rooms.find((room) => room.id === roomId) : undefined;
  });
  const isCurrentRoomDirect = computed(() => isDirectRoom(currentRoomForAssistant.value));
  const showAssistantButton = computed(() =>
    shouldShowAssistantButton({
      canRunWorkspaceSession: canRunWorkspaceSession.value,
      routeName: currentRoute.name,
      hasResolvedRoom: Boolean(currentRoomForAssistant.value),
      isCurrentRoomDirect: isCurrentRoomDirect.value,
    }),
  );
  const assistantDrawerKeepAliveVisible = computed(
    () =>
      assistantDrawerStore.open &&
      !shouldCloseAssistantDrawer({
        canRunWorkspaceSession: canRunWorkspaceSession.value,
        routeName: currentRoute.name,
        isCurrentRoomDirect: isCurrentRoomDirect.value,
      }),
  );
  const directRoom = computed(() => roomsStore.rooms.find((room) => isDirectRoom(room)));
  const hasDirectAssistantIndicator = computed(() => {
    const room = directRoom.value;
    if (!room || assistantDrawerStore.open) {
      return false;
    }
    return hasDirectAssistantActivity({
      directRoomId: room.id,
      unreadRoomIds: activity.unread,
      activeChannelIds: channelsStore.activeChannels(room.id).map((ch) => ch.id),
      isChannelStreaming: (channelId) => directChatStore.isStreaming(channelId),
      directEntries: directChatStore.entries,
    });
  });
  const assistantShortcutKeys = computed(() =>
    !mobileClient.value ? formatShortcutKeys("toggle-assistant") : [],
  );
  const assistantAriaKeyshortcuts = computed(() =>
    !mobileClient.value ? formatAriaKeyshortcuts("toggle-assistant") : undefined,
  );
  const assistantTooltipText = computed(() =>
    hasDirectAssistantIndicator.value
      ? t("assistant.unreadOrStreamingHint")
      : t(assistantDrawerStore.open ? "assistant.close" : "assistant.open"),
  );

  const currentRegularContextScope = computed(() => {
    if (!showAssistantButton.value) {
      return null;
    }
    const roomId = currentRouteRoomId();
    if (!roomId) {
      return null;
    }
    const channelId =
      currentRoute.name === "channel"
        ? firstRouteParam(currentRoute.params.channelId)
        : channelsStore.entryChannelId(roomId);
    return channelId ? `${roomId}:${channelId}` : roomId;
  });

  watch(
    [() => currentRoute.name, isCurrentRoomDirect, canRunWorkspaceSession],
    ([routeName, isDirect, allowed]) => {
      if (
        shouldCloseAssistantDrawer({
          canRunWorkspaceSession: allowed,
          routeName,
          isCurrentRoomDirect: isDirect,
        })
      ) {
        assistantDrawerStore.close();
      }
    },
  );

  watch(currentRegularContextScope, (nextScope, prevScope) => {
    if (
      nextScope &&
      prevScope &&
      nextScope !== prevScope &&
      assistantDrawerStore.contextAttachmentDismissedScope !== null &&
      assistantDrawerStore.contextAttachmentDismissedScope !== nextScope
    ) {
      assistantDrawerStore.restoreContextScope();
    }
  });

  watch(activePeerId, () => {
    assistantDrawerStore.reset();
  });

  watch(
    () => assistantDrawerStore.open,
    (isOpen, wasOpen) => {
      if (isOpen && !wasOpen) {
        assistantReturnFocusTarget =
          typeof document !== "undefined" && document.activeElement instanceof HTMLElement
            ? document.activeElement
            : (assistantHeaderButtonRef.value ?? null);
        return;
      }
      if (!isOpen && wasOpen) {
        const restoreTarget = assistantReturnFocusTarget ?? assistantHeaderButtonRef.value;
        assistantReturnFocusTarget = null;
        if (showAssistantButton.value && restoreTarget && restoreTarget.isConnected) {
          void nextTick(() => {
            restoreTarget.focus();
          });
        }
      }
    },
  );

  useKeyboardShortcut(
    "toggle-assistant",
    () => {
      assistantDrawerStore.toggle();
    },
    {
      enabled: () => !mobileClient.value && showAssistantButton.value,
    },
  );

  function handleAssistantEscape(event: KeyboardEvent): void {
    if (
      !assistantDrawerStore.open ||
      event.key !== "Escape" ||
      event.defaultPrevented ||
      event.isComposing ||
      event.ctrlKey ||
      event.metaKey ||
      event.altKey ||
      event.shiftKey ||
      isShortcutRecording() ||
      hasBlockingModalOpen() ||
      hasOpenAssistantOverlay()
    ) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    assistantDrawerStore.close();
  }

  const settingsShortcutTarget = computed(
    () =>
      resolveAppMenuVisibility({
        isRemoteControlled: Boolean(activePeer.value) || remote.accessMode.value !== "local",
        isPeerControlled: Boolean(activePeer.value),
        sessionReady: canRunWorkspaceSession.value,
        isMobileClient: mobileClient.value,
        isDesktopShell: desktopShell.value,
      }).settingsTarget,
  );

  useKeyboardShortcut(
    "show-shortcuts",
    () => {
      shortcutsHelpOpen.value = !shortcutsHelpOpen.value;
    },
    {
      enabled: () => !mobileClient.value && showAppMenu.value,
      allowWhenModalOpen: () => shortcutsHelpOpen.value,
    },
  );

  useKeyboardShortcut(
    "open-settings",
    () => {
      if (isSettingsRoute.value || isClientSettingsRoute.value) {
        if (showSecondaryBackButton.value) {
          leaveSecondaryPage();
          return;
        }
        return false;
      }
      const target = settingsShortcutTarget.value;
      if (!target) {
        return false;
      }
      void router.push({ name: target });
    },
    {
      enabled: () =>
        !mobileClient.value &&
        (isSettingsRoute.value || isClientSettingsRoute.value
          ? showSecondaryBackButton.value
          : Boolean(settingsShortcutTarget.value)),
    },
  );

  function keepAliveKey(route: RouteLocationNormalizedLoaded): string {
    const instanceSuffix = activePeerId.value
      ? `:peer:${activePeerId.value}`
      : remote.remoteMode.value
        ? `:${remote.serverDeviceId.value ?? "none"}`
        : "";
    const refreshSuffix = softRefreshNonce.value > 0 ? `:r:${softRefreshNonce.value}` : "";
    if (route.name === "remote-picker") {
      return `remote-picker${refreshSuffix}`;
    }
    if (route.name === "connections") {
      return `connections${refreshSuffix}`;
    }
    if (route.name === "client-settings") {
      return `client-settings${refreshSuffix}`;
    }
    if (route.name === "remote-pair") {
      return `remote-pair${instanceSuffix}${refreshSuffix}`;
    }
    if (route.name === "preferences") {
      return `preferences${refreshSuffix}`;
    }
    return `room-workbench${instanceSuffix}${refreshSuffix}`;
  }

  async function switchTarget(target?: RemotePeerTargetView, destination?: PeerSwitchDestination) {
    if (switching.value) {
      return;
    }
    if (activePeerId.value === target?.targetId && !peerBlocked.value) {
      if (destination?.roomId) {
        await router.push({
          name: "room-entry",
          params: { roomId: destination.roomId },
          query: destination.repositoryKey ? { repo: destination.repositoryKey } : {},
        });
      }
      return;
    }
    switching.value = true;
    try {
      await nextTick();
      if (destination?.roomId) {
        await router.replace({
          name: "room-entry",
          params: { roomId: destination.roomId },
          query: destination.repositoryKey ? { repo: destination.repositoryKey } : {},
        });
      } else {
        await router.replace({ name: "room" });
      }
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

  function dismissMobileWebSplash(): void {
    if (!mobileWebSplash.value || mobileWebSplashFading.value) {
      return;
    }
    mobileWebSplashFading.value = true;
    mobileWebSplashFadeTimer = setTimeout(() => {
      mobileWebSplash.value = false;
      mobileWebSplashFading.value = false;
    }, 200);
  }

  type SoftRefreshWindow = Window & {
    __confluaSoftRefresh?: () => Promise<"soft" | "reload">;
  };

  async function handleSoftRefresh(): Promise<"soft" | "reload"> {
    return executeSoftRefresh({
      switching: switching.value,
      checkAssetsChanged: () => checkEntryAssetsChanged("/", { timeoutMs: 2500 }),
      resetStores: () => resetInstanceStores(),
      bumpNonce: () => {
        softRefreshNonce.value += 1;
      },
      waitNextTick: () => nextTick(),
      notifyReady: () => notifyAndroidAppReady(),
    });
  }

  let stopUiZoom: (() => void) | undefined;
  let stopDesktopShellReady: (() => void) | undefined;
  let stopDesktopShellUnreadBridge: (() => void) | undefined;
  let stopDesktopContextMenuGuard: (() => void) | undefined;
  let stopAndroidAlertBridge: (() => void) | undefined;
  let stopAndroidNavigationHandler: (() => void) | undefined;
  let cancelInitialFrameReady: (() => void) | undefined;

  onMounted(() => {
    mobileQuery.addEventListener("change", syncMobileViewport);
    window.addEventListener("keydown", handleAssistantEscape);
    stopDesktopShellReady = onDesktopShellReady(updateDesktopShell);
    updateDesktopShell();
    stopUiZoom = initUiZoom();
    stopDesktopShellUnreadBridge = initDesktopShellUnreadBridge();
    stopDesktopContextMenuGuard = initDesktopContextMenuGuard();
    stopAndroidAlertBridge = initAndroidAlertBridge();
    stopAndroidNavigationHandler = registerAndroidTargetNavigationHandler((safePath) => {
      void router.push(safePath);
      return true;
    });
    if (typeof window !== "undefined") {
      (window as SoftRefreshWindow).__confluaSoftRefresh = handleSoftRefresh;
    }
    initAppUpdate();
    syncCurrentClientPreferencesToAndroid();
    stopAndroidPreferencesListener = onAndroidClientPreferencesChanged((detail) => {
      preferences.applyAndroidClientPreferences(detail);
    });
    mounted.value = true;

    if (mobileWebSplash.value) {
      mobileWebSplashSafetyTimer = setTimeout(dismissMobileWebSplash, 3500);
    }
    cancelInitialFrameReady = scheduleInitialAppFrameReady({
      isRouterReady: () => router.isReady(),
      needsWorkspaceFrame: () =>
        isWorkspaceRouteName(currentRoute.name) &&
        !peerBlocked.value &&
        (canRunWorkspaceSession.value || peerSwitcher.restoring.value),
      waitNextTick: () => nextTick(),
      onReady: () => {
        notifyAndroidAppReady();
        if (mobileWebSplash.value) {
          dismissMobileWebSplash();
        }
      },
    });
  });
  watch(
    [
      () => currentRoute.name,
      peerBlocked,
      canRunWorkspaceSession,
      () => peerSwitcher.restoring.value,
    ],
    () => {
      notifyAppFrameReadinessChanged();
    },
  );
  onBeforeUnmount(() => {
    cancelInitialFrameReady?.();
    cancelInitialFrameReady = undefined;
    window.removeEventListener("keydown", handleAssistantEscape);
    stopUiZoom?.();
    stopUiZoom = undefined;
    stopDesktopShellUnreadBridge?.();
    stopDesktopShellUnreadBridge = undefined;
    stopDesktopContextMenuGuard?.();
    stopDesktopContextMenuGuard = undefined;
    stopAndroidAlertBridge?.();
    stopAndroidAlertBridge = undefined;
    stopAndroidNavigationHandler?.();
    stopAndroidNavigationHandler = undefined;
    if (
      typeof window !== "undefined" &&
      (window as SoftRefreshWindow).__confluaSoftRefresh === handleSoftRefresh
    ) {
      delete (window as SoftRefreshWindow).__confluaSoftRefresh;
    }
  });
  onScopeDispose(() => {
    cancelInitialFrameReady?.();
    cancelInitialFrameReady = undefined;
    mobileQuery.removeEventListener("change", syncMobileViewport);
    stopDesktopShellReady?.();
    stopDesktopShellReady = undefined;
    stopAndroidPreferencesListener?.();
    stopAndroidPreferencesListener = undefined;
    if (mobileWebSplashFadeTimer !== undefined) {
      clearTimeout(mobileWebSplashFadeTimer);
    }
    if (mobileWebSplashSafetyTimer !== undefined) {
      clearTimeout(mobileWebSplashSafetyTimer);
    }
  });

  watch(
    [() => currentRoute.name, mobileClient],
    ([name, isMobile]) => {
      if (isMobile) {
        shortcutsHelpOpen.value = false;
        preferences.syncClientAppearance();
      }
      if (isMobile && name === "preferences") {
        void router.replace({ name: "room" });
        return;
      }
      if (isDesktopShell() || (!isMobile && name && remote.accessMode.value === "local")) {
        initRemoteAccessBridge();
      }
    },
    { immediate: true },
  );

  watch(
    [mounted, canRunWorkspaceSession, activePeerId, () => activity.generation],
    ([isMounted, allowed], _, onCleanup) => {
      if (!isMounted || !allowed) {
        return;
      }
      if (isLocalTarget()) {
        upgradeCacheStorage();
      }
      const unsubscribe = activity.subscribe();
      onCleanup(() => {
        unsubscribe();
      });
    },
    { immediate: true },
  );

  watch(
    [
      mounted,
      canRunWorkspaceSession,
      activePeerId,
      isSettingsRoute,
      () => isWorkspaceRouteName(currentRoute.name),
      softRefreshNonce,
    ],
    ([isMounted, allowed, peerId, onSettings, onWorkspace, refreshNonce], prevValues) => {
      if (!isMounted) {
        return;
      }
      if (onSettings) {
        void preferences.load({ local: true });
        return;
      }
      if (!allowed) {
        return;
      }
      const returnedToWorkspaceAfterReset =
        prevValues !== undefined && onWorkspace && !prevValues[4] && !uiOrder.loaded;
      if (
        prevValues === undefined ||
        prevValues[0] !== isMounted ||
        prevValues[1] !== allowed ||
        prevValues[2] !== peerId ||
        prevValues[3] !== onSettings ||
        prevValues[5] !== refreshNonce ||
        returnedToWorkspaceAfterReset
      ) {
        void preferences.load();
        void uiOrder.load();
      }
    },
    { immediate: true },
  );

  function currentRouteRoomId(): string | undefined {
    return resolveRouteRoomId({
      routeName: currentRoute.name,
      roomIdParam: currentRoute.params.roomId,
      channelIdParam: currentRoute.params.channelId,
      rooms: roomsStore.rooms,
      hasChannel: (roomId, channelId) => Boolean(channelsStore.channel(roomId, channelId)),
    });
  }

  let lastActivityWakeRoomId = currentRouteRoomId();

  watch(
    () => currentRoute.fullPath,
    () => {
      const nextRoomId = currentRouteRoomId();
      const prevRoomId = lastActivityWakeRoomId;
      lastActivityWakeRoomId = nextRoomId;
      if (
        shouldWakeActivityOnRouteChange({
          routeName: currentRoute.name,
          prevRoomId,
          nextRoomId,
          canRunWorkspaceSession: canRunWorkspaceSession.value,
        })
      ) {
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
  .assistant-header-button {
    position: relative;
    flex: none;
  }
  .assistant-header-button.is-active {
    background: var(--selection-background);
    color: hsl(var(--primary));
  }
  .assistant-header-dot {
    position: absolute;
    top: 6px;
    right: 6px;
    width: 7px;
    height: 7px;
    border-radius: 999px;
    background: hsl(var(--new-message));
    box-shadow: 0 0 0 2px hsl(var(--background));
    pointer-events: none;
  }
  .app-network-banner {
    display: flex;
    flex-shrink: 0;
    align-items: center;
    gap: 8px;
    padding: 6px 16px;
    border-bottom: 1px solid hsl(var(--warning) / 0.25);
    background: hsl(var(--warning) / 0.1);
    color: hsl(var(--warning));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .app-network-banner.is-reconnected {
    border-bottom-color: hsl(var(--primary) / 0.25);
    background: hsl(var(--primary) / 0.08);
    color: hsl(var(--primary));
  }
  .app-network-banner-icon {
    flex: none;
    width: 14px;
    height: 14px;
  }
  .app-header-slash {
    color: hsl(var(--muted-foreground) / 0.55);
    font-size: var(--font-size-title);
    user-select: none;
  }
  .app-settings-back {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex: none;
    min-height: 32px;
    padding: 4px 2px;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: hsl(var(--foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
    transition: color 120ms ease;
  }
  .app-settings-back:hover {
    color: hsl(var(--primary));
  }
  .app-settings-back:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
  }
  .app-settings-back :deep(svg) {
    width: 16px;
    height: 16px;
  }
  .app-settings-title {
    flex: none;
    margin: 0;
    font-size: var(--font-size-title);
    line-height: var(--line-height-title);
    font-weight: 600;
    white-space: nowrap;
  }
  .app-settings-device {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex: 0 1 auto;
    min-width: 0;
    max-width: 240px;
    padding: 2px 8px;
    border: 1px solid hsl(var(--primary) / 0.35);
    border-radius: 6px;
    background: hsl(var(--primary) / 0.06);
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 500;
  }
  .app-settings-device-icon {
    flex: none;
    width: 14px;
    height: 14px;
    color: hsl(var(--primary));
  }
  .app-settings-device-name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .app-navigation-spacer {
    flex: 1 1 auto;
    min-width: 0;
  }
  main {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow-y: auto;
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
    flex-shrink: 0;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 16px;
    border-bottom: 1px solid hsl(var(--warning) / 0.4);
    background: hsl(var(--warning) / 0.18);
    color: hsl(var(--foreground));
  }
  .pairing-alert-content {
    display: flex;
    flex: 1 1 auto;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px;
    min-width: 0;
  }
  .pairing-alert a {
    color: hsl(var(--primary));
    font-weight: 500;
    text-decoration: none;
  }
  .pairing-alert-close {
    flex: none;
    color: hsl(var(--muted-foreground));
  }
  .pairing-alert-close:hover:not(:disabled) {
    background: hsl(var(--warning) / 0.22);
    color: hsl(var(--foreground));
  }
  .mobile-splash-overlay {
    position: fixed;
    inset: 0;
    z-index: 9999;
    display: flex;
    align-items: center;
    justify-content: center;
    background: #0f1116;
    opacity: 1;
    transition: opacity 200ms ease;
  }
  .mobile-splash-overlay.is-fading {
    opacity: 0;
    pointer-events: none;
  }
  .mobile-splash-center {
    display: grid;
    justify-items: center;
    gap: 14px;
  }
  .mobile-splash-icon {
    width: 76px;
    height: 76px;
    border-radius: 18px;
  }
  .mobile-splash-title {
    font-size: 22px;
    font-weight: 700;
    line-height: 1.25;
    color: #f1f5f9;
    letter-spacing: -0.01em;
  }
</style>
