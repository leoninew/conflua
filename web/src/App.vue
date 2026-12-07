<template>
  <div class="app-shell">
    <header class="app-header">
      <RouterLink :to="homeLocation" class="app-brand" :aria-label="t('settings.home')">
        <img class="brand-mark" :src="brandIconUrl" alt="" width="32" height="32" />
        <span>Conflua</span>
      </RouterLink>
      <nav v-if="showRoomNavigation" :aria-label="t('settings.navigation')" class="app-navigation">
        <RoomSwitcher />
      </nav>
      <div v-else class="app-navigation-spacer" />
      <AppMenu v-if="canRunWorkspaceSession" />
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
        :to="{ name: 'preferences', hash: '#settings-remote-access' }"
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
    <DesktopPeerModals v-if="desktopPeersEnabled" />
    <AppToasts />
    <RemoteInstanceDialog />
    <DesktopExitDialog />
  </div>
</template>

<script setup lang="ts">
  import { computed, nextTick, onMounted, onScopeDispose, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import {
    RouterLink,
    RouterView,
    useRoute,
    useRouter,
    type RouteLocationNormalizedLoaded,
  } from "vue-router";

  import AppMenu from "@/components/AppMenu.vue";
  import AppToasts from "@/components/AppToasts.vue";
  import DesktopExitDialog from "@/components/DesktopExitDialog.vue";
  import { useVisualViewport } from "@/composables/useVisualViewport";
  import RemoteInstanceDialog from "@/domains/remote/RemoteInstanceDialog.vue";
  import DesktopPeerModals from "@/domains/remote/DesktopPeerModals.vue";
  import { provideDesktopPeerSwitcher } from "@/domains/remote/desktopPeerSwitcher";
  import { closeInstanceSwitcher } from "@/domains/remote/instanceSwitcher";
  import RoomSwitcher from "@/domains/room/RoomSwitcher.vue";
  import { translateMessage } from "@/i18n";
  import { upgradeCacheStorage } from "@/services/cacheStorageUpgrade";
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
  import { initRemoteAccessBridge, useRemoteAccessBridge } from "@/services/remoteAccessBridge";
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
  provideDesktopPeerSwitcher(desktopPeersEnabled, desktopShell, switchTarget);
  const isRemoteRoute = computed(
    () => currentRoute.name === "remote-picker" || currentRoute.name === "remote-pair",
  );
  const showRoomNavigation = computed(() => canRunWorkspaceSession.value && !isRemoteRoute.value);
  const homeLocation = computed(() =>
    remote.remoteMode.value && !canRunWorkspaceSession.value
      ? { name: remote.accessMode.value === "lan" ? "remote-pair" : "remote-picker" }
      : { name: "room" },
  );

  watch(isRemoteRoute, (onRemoteRoute) => {
    if (onRemoteRoute) {
      closeInstanceSwitcher();
    }
  });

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
    window.addEventListener("pywebviewready", updateDesktopShell);
    updateDesktopShell();
    mounted.value = true;
  });
  onScopeDispose(() => window.removeEventListener("pywebviewready", updateDesktopShell));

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
  .app-navigation-spacer {
    flex: 1 1 auto;
    min-width: 0;
  }
  main {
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
