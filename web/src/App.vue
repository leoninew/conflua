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
      <RouterLink :to="{ name: 'preferences', hash: '#settings-remote-access' }">{{
        t("remoteAccess.review")
      }}</RouterLink>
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
      <RouterView v-slot="{ Component, route }">
        <KeepAlive :max="1">
          <component :is="Component" :key="keepAliveKey(route)" />
        </KeepAlive>
      </RouterView>
    </main>
    <AppToasts />
    <RemoteInstanceDialog />
    <DesktopExitDialog />
  </div>
</template>

<script setup lang="ts">
  import { computed, onMounted, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { RouterLink, RouterView, useRoute, type RouteLocationNormalizedLoaded } from "vue-router";

  import AppMenu from "@/components/AppMenu.vue";
  import AppToasts from "@/components/AppToasts.vue";
  import DesktopExitDialog from "@/components/DesktopExitDialog.vue";
  import { useVisualViewport } from "@/composables/useVisualViewport";
  import RemoteInstanceDialog from "@/domains/remote/RemoteInstanceDialog.vue";
  import { closeInstanceSwitcher } from "@/domains/remote/instanceSwitcher";
  import RoomSwitcher from "@/domains/room/RoomSwitcher.vue";
  import { translateMessage } from "@/i18n";
  import { upgradeCacheStorage } from "@/services/cacheStorageUpgrade";
  import { isDesktopNative, useRemoteContext } from "@/services/remoteContext";
  import { initRemoteAccessBridge, useRemoteAccessBridge } from "@/services/remoteAccessBridge";
  import { useNavigationActivity } from "@/stores/navigationActivity";
  import { usePreferencesStore } from "@/stores/preferences";

  const { t } = useI18n();
  const currentRoute = useRoute();
  const preferences = usePreferencesStore();
  const activity = useNavigationActivity();
  const remote = useRemoteContext();
  const remoteAccess = useRemoteAccessBridge();
  const mounted = ref(false);

  useVisualViewport();

  const remoteReady = computed(
    () => isDesktopNative() || remote.remoteMode.value || remote.gateAvailable.value !== undefined,
  );
  const canRunWorkspaceSession = computed(
    () =>
      remoteReady.value &&
      (!remote.remoteMode.value ||
        (Boolean(remote.instanceId.value) && remote.authState.value === "authorized")),
  );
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
    const instanceSuffix = remote.remoteMode.value ? `:${remote.instanceId.value ?? "none"}` : "";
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

  onMounted(() => {
    mounted.value = true;
  });

  watch(
    () => currentRoute.name,
    (name) => {
      if (isDesktopNative() || (name && remote.accessMode.value === "local")) {
        initRemoteAccessBridge();
      }
    },
    { immediate: true },
  );

  watch(
    [mounted, canRunWorkspaceSession],
    ([isMounted, allowed], _, onCleanup) => {
      if (!isMounted || !allowed) {
        return;
      }
      if (!remote.remoteMode.value) {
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
    top: var(--app-viewport-offset-top, 0px);
    right: 0;
    left: 0;
    display: flex;
    flex-direction: column;
    height: var(--app-viewport-height, 100dvh);
    overflow: hidden;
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
