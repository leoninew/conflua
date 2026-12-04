<template>
  <div class="app-shell">
    <header class="app-header">
      <RouterLink to="/" class="app-brand" :aria-label="t('settings.home')">
        <img class="brand-mark" :src="brandIconUrl" alt="" width="32" height="32" />
        <span>Conflua</span>
      </RouterLink>
      <nav :aria-label="t('settings.navigation')" class="app-navigation">
        <RoomSwitcher />
      </nav>
      <AppMenu />
    </header>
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
          <component
            :is="Component"
            :key="route.name === 'preferences' ? 'preferences' : 'room-workbench'"
          />
        </KeepAlive>
      </RouterView>
    </main>
    <AppToasts />
    <DesktopExitDialog />
  </div>
</template>

<script setup lang="ts">
  import { RouterLink, RouterView, useRoute } from "vue-router";
  import { onMounted, onBeforeUnmount, watch } from "vue";
  import { useNavigationActivity } from "@/stores/navigationActivity";
  import { useI18n } from "vue-i18n";

  import AppMenu from "@/components/AppMenu.vue";
  import AppToasts from "@/components/AppToasts.vue";
  import DesktopExitDialog from "@/components/DesktopExitDialog.vue";
  import RoomSwitcher from "@/domains/room/RoomSwitcher.vue";
  import { translateMessage } from "@/i18n";
  import { usePreferencesStore } from "@/stores/preferences";

  const { t } = useI18n();
  const currentRoute = useRoute();
  const preferences = usePreferencesStore();
  const activity = useNavigationActivity();
  let unsubscribe: (() => void) | undefined;
  onMounted(() => {
    unsubscribe = activity.subscribe();
  });
  watch(
    () => currentRoute.fullPath,
    () => activity.wake(),
  );
  onBeforeUnmount(() => unsubscribe?.());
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
</style>
