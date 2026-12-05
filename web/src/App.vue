<template>
  <div class="app-shell">
    <header class="app-header">
      <RouterLink :to="homeLocation" class="app-brand" :aria-label="t('settings.home')">
        <img class="brand-mark" :src="brandIconUrl" alt="" width="32" height="32" />
        <span>Conflua</span>
      </RouterLink>
      <nav
        v-if="canRunWorkspaceSession"
        :aria-label="t('settings.navigation')"
        class="app-navigation"
      >
        <RoomSwitcher />
      </nav>
      <div v-else class="app-navigation-spacer" />
      <button
        v-if="remote.remoteMode.value"
        type="button"
        class="remote-instance-button"
        :aria-label="
          remote.instanceId.value
            ? t('remote.currentInstance', { instanceId: remote.instanceId.value })
            : t('remote.switchInstance')
        "
        :title="t('remote.switchInstance')"
        @click="openInstancePicker"
      >
        <AppIcon name="network" />
        <span class="remote-instance-id">{{
          remote.instanceId.value ?? t("remote.selectInstance")
        }}</span>
      </button>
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
    <DesktopExitDialog />
  </div>
</template>

<script setup lang="ts">
  import { computed, onMounted, ref, watch } from "vue";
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
  import RoomSwitcher from "@/domains/room/RoomSwitcher.vue";
  import { translateMessage } from "@/i18n";
  import { upgradeCacheStorage } from "@/services/cacheStorageUpgrade";
  import { isDesktopNative, useRemoteContext } from "@/services/remoteContext";
  import { useRemoteAccessBridge } from "@/services/remoteAccessBridge";
  import { useNavigationActivity } from "@/stores/navigationActivity";
  import { usePreferencesStore } from "@/stores/preferences";

  const { t } = useI18n();
  const currentRoute = useRoute();
  const router = useRouter();
  const preferences = usePreferencesStore();
  const activity = useNavigationActivity();
  const remote = useRemoteContext();
  const remoteAccess = useRemoteAccessBridge();
  const mounted = ref(false);

  const remoteReady = computed(
    () => isDesktopNative() || remote.remoteMode.value || remote.gateAvailable.value !== undefined,
  );
  const canRunWorkspaceSession = computed(
    () =>
      remoteReady.value &&
      (!remote.remoteMode.value ||
        (Boolean(remote.instanceId.value) && remote.authState.value === "authorized")),
  );
  const homeLocation = computed(() =>
    remote.remoteMode.value && !canRunWorkspaceSession.value
      ? { name: "remote-picker" }
      : { name: "room" },
  );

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

  function openInstancePicker(): void {
    void router.push({ name: "remote-picker" });
  }

  onMounted(() => {
    mounted.value = true;
  });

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
      if (canRunWorkspaceSession.value) {
        activity.wake();
      }
    },
  );

  const brandIconUrl = `${import.meta.env.BASE_URL}conflua.png`;
</script>

<style scoped>
  .app-shell {
    display: flex;
    flex-direction: column;
    height: 100dvh;
  }
  .app-header {
    flex-shrink: 0;
  }
  .app-navigation-spacer {
    flex: 1 1 auto;
    min-width: 0;
  }
  .remote-instance-button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex: none;
    max-width: 160px;
    min-height: 32px;
    padding: 0 10px;
    border: 1px solid hsl(var(--border));
    border-radius: 6px;
    background: hsl(var(--background));
    color: hsl(var(--foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
  }
  .remote-instance-button:hover {
    background: hsl(var(--muted));
  }
  .remote-instance-button :deep(svg) {
    flex: none;
    width: 16px;
    height: 16px;
  }
  .remote-instance-id {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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
    text-decoration: underline;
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
    text-decoration: underline;
  }
  @media (max-width: 480px) {
    .remote-instance-button {
      max-width: 120px;
      padding: 0 8px;
    }
  }
</style>
