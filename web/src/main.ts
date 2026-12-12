import { createPinia } from "pinia";
import { createApp, watch } from "vue";

import "./style.css";
import "./domains/remote/remote-controls.css";
import App from "./App.vue";
import { i18n } from "./i18n";
import { router } from "./router";
import { upgradeCacheStorage } from "./services/cacheStorageUpgrade";
import { registerServiceWorker } from "./services/pwa";
import { isDesktopShell } from "./services/remoteContext";
import { usePreferencesStore } from "./stores/preferences";
import { bindRemoteStoreLifecycle } from "./stores/remoteSession";
import { createSystemThemeMediaQuery, createThemeRuntime } from "./theme";

const pinia = createPinia();
bindRemoteStoreLifecycle(pinia);
const preferences = usePreferencesStore(pinia);
const themeRuntime = createThemeRuntime(
  document.documentElement,
  createSystemThemeMediaQuery(),
  document.querySelector<HTMLMetaElement>('meta[name="theme-color"]'),
);
watch(
  () => preferences.resolvedLanguage,
  (language) => {
    i18n.global.locale.value = language;
    document.documentElement.lang = language;
  },
  { immediate: true },
);
watch(
  () => preferences.theme,
  (theme) => themeRuntime.setPreference(theme),
  { immediate: true },
);
function start(): void {
  if (isDesktopShell()) {
    upgradeCacheStorage();
  }
  createApp(App).use(pinia).use(i18n).use(router).mount("#app");
  void registerServiceWorker();
}

start();
