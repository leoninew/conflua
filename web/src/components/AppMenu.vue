<template>
  <div class="app-menu-actions">
    <button
      v-if="sessionReady"
      type="button"
      class="icon-button app-menu-trigger app-menu-theme-trigger"
      :disabled="preferences.loading || preferences.saving"
      :aria-label="themeLabel"
      :title="themeLabel"
      @click="cycleTheme"
    >
      <AppIcon :name="themeIcons[preferences.theme]" />
    </button>
    <DropdownMenuRoot v-model:open="menuOpen" :modal="false">
      <DropdownMenuTrigger as-child>
        <button
          type="button"
          class="icon-button app-menu-trigger"
          :aria-label="t('appMenu.title')"
          :title="t('appMenu.title')"
          @pointerenter="handleTriggerPointerEnter"
          @pointerleave="handlePointerLeave"
        >
          <AppIcon name="settings" />
        </button>
      </DropdownMenuTrigger>
      <DropdownMenuPortal>
        <DropdownMenuContent
          class="room-switcher-menu app-menu-content"
          :aria-label="t('appMenu.title')"
          side="bottom"
          align="end"
          :side-offset="8"
          :collision-padding="12"
          @pointerenter="cancelClose"
          @pointerleave="handlePointerLeave"
        >
          <DropdownMenuItem
            v-if="sessionReady"
            class="room-menu-action app-menu-mobile-theme-item"
            :disabled="preferences.loading || preferences.saving"
            @select="cycleTheme"
          >
            <AppIcon :name="themeIcons[preferences.theme]" />{{ t("settings.appearance") }}
          </DropdownMenuItem>
          <DropdownMenuItem
            v-if="sessionReady"
            class="room-menu-action"
            :disabled="settingsDisabled"
            @select="openSettings"
          >
            <AppIcon name="settings" />{{ t("settings.title") }}
          </DropdownMenuItem>
          <DropdownMenuItem v-if="hostSwitchAction" class="room-menu-action" @select="switchServer">
            <AppIcon :name="hostSwitchAction === 'back-local' ? 'monitor' : 'globe'" />{{
              hostSwitchAction === "back-local" ? t("peers.backLocal") : t("appMenu.gateway")
            }}
          </DropdownMenuItem>
          <DropdownMenuItem as-child>
            <a
              class="room-menu-action"
              href="https://leoninew.github.io/conflua/"
              target="_blank"
              rel="noopener noreferrer"
              @click="closeMenu"
            >
              <AppIcon name="book-open" />{{ t("appMenu.help") }}
            </a>
          </DropdownMenuItem>
          <DropdownMenuItem as-child>
            <a
              class="room-menu-action"
              :href="githubRepositoryUrl"
              target="_blank"
              rel="noopener noreferrer"
              :aria-label="t('appMenu.githubRepository')"
              @click="closeMenu"
            >
              <svg
                class="app-menu-github-icon"
                viewBox="0 0 16 16"
                width="16"
                height="16"
                fill="currentColor"
                aria-hidden="true"
                focusable="false"
              >
                <path
                  d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82A7.4 7.4 0 0 1 8 3.86c.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0 0 16 8c0-4.42-3.58-8-8-8Z"
                />
              </svg>
              <span>GitHub</span>
            </a>
          </DropdownMenuItem>
          <DropdownMenuItem class="room-menu-action" @select="openAbout">
            <AppIcon name="info" />{{ t("appMenu.about") }}
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenuPortal>
    </DropdownMenuRoot>
  </div>
  <AppDialog
    :open="aboutOpen"
    :title="t('appMenu.about')"
    :busy="false"
    content-class="about-dialog"
    @close="aboutOpen = false"
  >
    <div class="about-content">
      <img :src="brandIconUrl" alt="" width="48" height="48" />
      <div class="about-brand">Conflua</div>
      <dl class="about-version">
        <div class="about-meta-row">
          <dt>{{ t("appMenu.version") }}</dt>
          <dd>
            {{
              loadingVersion ? t("common.loading") : (version ?? t("appMenu.versionUnavailable"))
            }}
          </dd>
        </div>
        <div v-if="buildTimeDisplay" class="about-meta-row">
          <dt>{{ t("appMenu.buildTime") }}</dt>
          <dd>{{ buildTimeDisplay }}</dd>
        </div>
      </dl>
    </div>
  </AppDialog>
</template>

<script setup lang="ts">
  import {
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuPortal,
    DropdownMenuRoot,
    DropdownMenuTrigger,
  } from "reka-ui";
  import { computed, onBeforeUnmount, onMounted, ref } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRoute, useRouter } from "vue-router";

  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import { useOptionalDesktopPeerSwitcher } from "@/domains/remote/desktopPeerSwitcher";
  import {
    executeHostSwitchAction,
    resolveAppMenuHostSwitchAction,
  } from "@/domains/remote/hostSwitchEntry";
  import { fetchAppInfo } from "@/services/appInfoApi";
  import { canOpenAndroidGatewayManager } from "@/services/capacitorShell";
  import { activePeer, selectDesktopPeer, useRemoteContext } from "@/services/remoteContext";
  import { usePreferencesStore } from "@/stores/preferences";
  import { useToastsStore } from "@/stores/toasts";
  import { nextThemePreference } from "@/theme";
  import { formatDateTime } from "@/utils/time";

  const props = withDefaults(defineProps<{ sessionReady?: boolean; mobile?: boolean }>(), {
    sessionReady: true,
    mobile: false,
  });

  const { t } = useI18n();
  const route = useRoute();
  const router = useRouter();
  const preferences = usePreferencesStore();
  const toasts = useToastsStore();
  const remote = useRemoteContext();
  const peerSwitcher = useOptionalDesktopPeerSwitcher();
  const settingsDisabled = computed(() => Boolean(activePeer.value));
  const hostSwitchAction = computed(() =>
    resolveAppMenuHostSwitchAction({
      isAndroidShell: canOpenAndroidGatewayManager(),
      accessMode: remote.accessMode.value,
      hasActivePeer: Boolean(activePeer.value),
      canRunWorkspaceSession: props.sessionReady,
      routeName: route.name,
      mobile: props.mobile,
    }),
  );
  const menuOpen = ref(false);
  const aboutOpen = ref(false);
  let closeTimer: ReturnType<typeof setTimeout> | undefined;
  let cachedVersion: string | null = null;
  let versionRequest: Promise<string | null> | null = null;
  const version = ref<string | null>(null);
  const loadingVersion = ref(false);
  const buildTimeIso = typeof __APP_BUILD_TIME__ === "string" ? __APP_BUILD_TIME__ : "";
  const buildTimeDisplay = computed(() => (buildTimeIso ? formatDateTime(buildTimeIso) : ""));
  const brandIconUrl = `${import.meta.env.BASE_URL}conflua.png`;
  const githubRepositoryUrl = "https://github.com/leoninew/conflua";
  const themeIcons = { system: "monitor", light: "sun", dark: "moon" } as const;
  const nextTheme = computed(() => nextThemePreference(preferences.theme));
  const themeLabel = computed(() =>
    t("appMenu.cycleTheme", {
      current: t(`settings.${preferences.theme}`),
      next: t(`settings.${nextTheme.value}`),
    }),
  );

  function loadAppVersion(): Promise<string | null> {
    if (cachedVersion !== null) {
      version.value = cachedVersion;
      return Promise.resolve(cachedVersion);
    }
    if (!versionRequest) {
      versionRequest = fetchAppInfo()
        .then((info) => {
          cachedVersion = info.version;
          version.value = info.version;
          return info.version;
        })
        .catch(() => null)
        .finally(() => {
          versionRequest = null;
        });
    }
    return versionRequest;
  }

  onMounted(() => {
    void loadAppVersion();
  });

  async function cycleTheme(): Promise<void> {
    if (await preferences.saveTheme(nextTheme.value)) {
      toasts.success({ key: "appMenu.themeSaved" });
    } else if (preferences.error) {
      toasts.error(preferences.error);
    }
  }

  function cancelClose(): void {
    if (closeTimer !== undefined) {
      clearTimeout(closeTimer);
    }
    closeTimer = undefined;
  }

  function closeMenu(): void {
    cancelClose();
    menuOpen.value = false;
  }

  function handleTriggerPointerEnter(event: PointerEvent): void {
    if (event.pointerType === "touch") {
      return;
    }
    cancelClose();
    menuOpen.value = true;
  }

  function handlePointerLeave(event: PointerEvent): void {
    if (event.pointerType === "touch") {
      return;
    }
    cancelClose();
    closeTimer = setTimeout(() => {
      menuOpen.value = false;
      closeTimer = undefined;
    }, 160);
  }

  onBeforeUnmount(cancelClose);

  function openSettings(): void {
    closeMenu();
    if (settingsDisabled.value || route.name === "preferences") {
      return;
    }
    void router.push({
      name: "preferences",
      state: { settingsFromMenu: true },
    });
  }

  function switchServer(): void {
    closeMenu();
    const action = hostSwitchAction.value;
    if (!action) {
      return;
    }
    executeHostSwitchAction(action, {
      openGatewaySettings: () => {
        void router.push({
          name: "preferences",
          hash: "#settings-remote-gateways",
          state: { settingsFromMenu: true },
        });
      },
      returnToLocal: () => {
        if (peerSwitcher) {
          peerSwitcher.select(undefined);
        } else {
          selectDesktopPeer(undefined);
        }
      },
    });
  }

  async function openAbout(): Promise<void> {
    closeMenu();
    aboutOpen.value = true;
    if (cachedVersion !== null) {
      version.value = cachedVersion;
      loadingVersion.value = false;
      return;
    }
    loadingVersion.value = true;
    try {
      const resolved = await loadAppVersion();
      version.value = resolved;
    } finally {
      loadingVersion.value = false;
    }
  }
</script>

<style scoped>
  .app-menu-actions {
    display: flex;
    flex: none;
    align-items: center;
    gap: 4px;
  }
  .app-menu-trigger {
    flex: none;
    width: 32px;
    height: 32px;
  }
  .app-menu-trigger :deep(svg) {
    width: 20px;
    height: 20px;
  }
  .app-menu-content {
    min-width: 172px;
  }
  @media (max-width: 720px) {
    .app-menu-theme-trigger {
      display: none;
    }
  }
  .about-content {
    display: flex;
    flex-direction: column;
    align-items: center;
    padding: 12px 8px 16px;
    text-align: center;
  }
  .about-content img {
    flex: none;
  }
  .about-brand {
    margin-top: 12px;
    font-size: var(--font-size-title);
    line-height: var(--line-height-title);
    font-weight: 600;
  }
  .about-version {
    display: grid;
    grid-template-columns: max-content minmax(12ch, max-content);
    column-gap: 12px;
    row-gap: 6px;
    align-items: baseline;
    margin: 10px 0 0;
  }
  .about-meta-row {
    display: contents;
  }
  .about-version dt {
    color: hsl(var(--muted-foreground));
    text-align: right;
  }
  .about-version dd {
    min-width: 0;
    min-height: var(--line-height-body);
    margin: 0;
    text-align: left;
    font-variant-numeric: tabular-nums;
    overflow-wrap: anywhere;
  }
</style>

<style>
  .app-menu-content .app-menu-mobile-theme-item {
    display: none;
  }
  @media (max-width: 720px) {
    .app-menu-content .app-menu-mobile-theme-item {
      display: flex;
    }
  }
  .app-menu-content .app-menu-github-icon {
    flex-shrink: 0;
  }
  .app-dialog.about-dialog {
    width: min(360px, calc(100vw - 32px));
  }
  .app-dialog.about-dialog .dialog-heading {
    margin-bottom: 12px;
  }
</style>
