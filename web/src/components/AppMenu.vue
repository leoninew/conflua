<template>
  <div class="app-menu-actions">
    <button
      v-if="menuVisibility.directClientSettings"
      type="button"
      class="icon-button app-menu-trigger"
      :aria-label="settingsButtonLabel"
      :title="settingsButtonLabel"
      @click="openSettings"
    >
      <AppIcon name="settings" />
      <span v-if="appUpdate.hasUpdate.value" class="app-menu-update-dot" aria-hidden="true" />
    </button>
    <template v-else>
      <button
        v-if="menuVisibility.showQuickThemeButton"
        type="button"
        class="icon-button app-menu-trigger app-menu-theme-trigger"
        :disabled="themeDisabled"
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
            :aria-label="menuTriggerLabel"
            :title="menuTriggerLabel"
            @keydown="handleTriggerKeydown"
            @pointerdown="handleTriggerPointerDown"
            @pointerenter="handleTriggerPointerEnter"
            @pointerleave="handlePointerLeave"
          >
            <AppIcon name="settings" />
            <span v-if="appUpdate.hasUpdate.value" class="app-menu-update-dot" aria-hidden="true" />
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
            @open-auto-focus="handleOpenAutoFocus"
            @close-auto-focus="handleCloseAutoFocus"
            @pointerenter="cancelClose"
            @pointerleave="handlePointerLeave"
          >
            <DropdownMenuItem
              v-if="menuVisibility.showAppearanceItem"
              class="room-menu-action"
              :class="{ 'app-menu-mobile-theme-item': menuVisibility.appearanceMobileOnly }"
              :disabled="themeDisabled"
              :title="themeLabel"
              @select="cycleTheme"
            >
              <AppIcon :name="themeIcons[preferences.theme]" />{{ t("settings.appearance") }}
            </DropdownMenuItem>
            <DropdownMenuItem
              v-if="menuVisibility.showSettingsItem"
              class="room-menu-action"
              :disabled="settingsDisabled"
              @select="openSettings"
            >
              <AppIcon name="settings" />{{ t("settings.title") }}
            </DropdownMenuItem>
            <DropdownMenuItem v-if="menuVisibility.showHelpItem" as-child>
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
            <DropdownMenuItem v-if="menuVisibility.showGithubItem" as-child>
              <a
                class="room-menu-action"
                :href="GITHUB_REPOSITORY_URL"
                target="_blank"
                rel="noopener noreferrer"
                :aria-label="t('appMenu.githubRepository')"
                @click="closeMenu"
              >
                <AppIcon name="github" />
                <span>GitHub</span>
              </a>
            </DropdownMenuItem>
            <DropdownMenuItem
              v-if="menuVisibility.showAboutItem"
              class="room-menu-action"
              @select="openAbout"
            >
              <AppIcon name="info" />
              <span>{{ t("appMenu.about") }}</span>
              <span v-if="appUpdate.hasUpdate.value" class="app-menu-item-dot" aria-hidden="true" />
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenuPortal>
      </DropdownMenuRoot>
    </template>
  </div>
  <AppDialog
    v-if="!menuVisibility.directClientSettings"
    :open="aboutOpen"
    :title="t('appMenu.about')"
    :busy="false"
    content-class="about-dialog"
    @close="aboutOpen = false"
  >
    <div class="about-content">
      <img :src="BRAND_ICON_URL" alt="" width="48" height="48" />
      <div class="about-brand">Conflua</div>
      <dl class="about-version">
        <div class="about-meta-row">
          <dt>{{ t("appMenu.version") }}</dt>
          <dd class="about-version-value">
            <span>{{ versionDisplay }}</span>
            <AppNewVersionLink />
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
  import AppNewVersionLink from "@/components/AppNewVersionLink.vue";
  import { resolveAppMenuVisibility } from "@/components/appMenuPolicy";
  import {
    BRAND_ICON_URL,
    GITHUB_REPOSITORY_URL,
    formatAppVersion,
    getBuildTimeIso,
    getCachedAppVersion,
    loadAppVersion,
  } from "@/services/appMeta";
  import { useAppUpdate } from "@/services/appUpdate";
  import {
    canOpenAndroidLocalHub,
    isAndroidShell,
    openAndroidClientSettings,
  } from "@/services/capacitorShell";
  import { activePeer, isDesktopShell, useRemoteContext } from "@/services/remoteContext";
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
  const appUpdate = useAppUpdate();
  const menuTriggerLabel = computed(() =>
    appUpdate.hasUpdate.value
      ? `${t("appMenu.title")} (${t("appUpdate.badgeHint")})`
      : t("appMenu.title"),
  );
  const settingsButtonLabel = computed(() =>
    appUpdate.hasUpdate.value
      ? `${t("settings.title")} (${t("appUpdate.badgeHint")})`
      : t("settings.title"),
  );
  const desktopShell = computed(() => isDesktopShell());
  const mobileClient = computed(() => !desktopShell.value && (isAndroidShell() || props.mobile));
  const isRemoteControlled = computed(
    () => Boolean(activePeer.value) || remote.accessMode.value !== "local",
  );
  const menuVisibility = computed(() =>
    resolveAppMenuVisibility({
      isRemoteControlled: isRemoteControlled.value,
      sessionReady: props.sessionReady,
      isMobileClient: mobileClient.value,
      isDesktopShell: desktopShell.value,
    }),
  );
  const settingsDisabled = computed(() => !menuVisibility.value.settingsTarget);
  const themeDisabled = computed(() =>
    isRemoteControlled.value ? preferences.saving : preferences.loading || preferences.saving,
  );
  const menuOpen = ref(false);
  const aboutOpen = ref(false);
  let closeTimer: ReturnType<typeof setTimeout> | undefined;
  let openedByPointer = false;
  let suppressCloseAutoFocus = false;
  const version = ref<string | null>(getCachedAppVersion());
  const loadingVersion = ref(false);
  const versionDisplay = computed(() => {
    if (loadingVersion.value) {
      return t("common.loading");
    }
    const formatted = version.value ? formatAppVersion(version.value) : "";
    return formatted || t("appMenu.versionUnavailable");
  });
  const buildTimeIso = getBuildTimeIso();
  const buildTimeDisplay = computed(() => (buildTimeIso ? formatDateTime(buildTimeIso) : ""));
  const themeIcons = { system: "monitor", light: "sun", dark: "moon" } as const;
  const nextTheme = computed(() => nextThemePreference(preferences.theme));
  const themeLabel = computed(() =>
    t("appMenu.cycleTheme", {
      current: t(`settings.${preferences.theme}`),
      next: t(`settings.${nextTheme.value}`),
    }),
  );

  onMounted(() => {
    void loadAppVersion().then((resolved) => {
      if (resolved !== null) {
        version.value = resolved;
      }
    });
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

  function handleTriggerKeydown(): void {
    openedByPointer = false;
    suppressCloseAutoFocus = false;
  }

  function handleTriggerPointerDown(): void {
    openedByPointer = true;
    suppressCloseAutoFocus = true;
  }

  function handleTriggerPointerEnter(event: PointerEvent): void {
    if (event.pointerType === "touch") {
      return;
    }
    cancelClose();
    if (!menuOpen.value) {
      openedByPointer = true;
      suppressCloseAutoFocus = true;
    }
    menuOpen.value = true;
  }

  function handlePointerLeave(event: PointerEvent): void {
    if (event.pointerType === "touch") {
      return;
    }
    cancelClose();
    closeTimer = setTimeout(() => {
      suppressCloseAutoFocus = true;
      menuOpen.value = false;
      closeTimer = undefined;
    }, 160);
  }

  function handleOpenAutoFocus(event: Event): void {
    if (openedByPointer) {
      event.preventDefault();
    }
  }

  function handleCloseAutoFocus(event: Event): void {
    if (openedByPointer || suppressCloseAutoFocus) {
      event.preventDefault();
    }
    openedByPointer = false;
    suppressCloseAutoFocus = false;
  }

  onBeforeUnmount(cancelClose);

  function openSettings(): void {
    closeMenu();
    const target = menuVisibility.value.settingsTarget;
    if (!target) {
      return;
    }
    if (target === "client-settings" && canOpenAndroidLocalHub() && openAndroidClientSettings()) {
      return;
    }
    if (route.name === target) {
      return;
    }
    void router.push({
      name: target,
    });
  }

  async function openAbout(): Promise<void> {
    closeMenu();
    aboutOpen.value = true;
    void appUpdate.refresh();
    const cached = getCachedAppVersion();
    if (cached !== null) {
      version.value = cached;
      loadingVersion.value = false;
      return;
    }
    loadingVersion.value = true;
    try {
      version.value = await loadAppVersion();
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
    position: relative;
    flex: none;
    width: 32px;
    height: 32px;
  }
  .app-menu-update-dot {
    position: absolute;
    top: 5px;
    right: 5px;
    width: 7px;
    height: 7px;
    border-radius: 999px;
    background: hsl(var(--primary));
    box-shadow: 0 0 0 1.5px hsl(var(--background));
    pointer-events: none;
  }
  .app-menu-item-dot {
    margin-left: auto;
    width: 7px;
    height: 7px;
    border-radius: 999px;
    background: hsl(var(--primary));
    flex: none;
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
  .about-version-value {
    display: inline-flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 4px 8px;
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
  .app-dialog.about-dialog {
    width: min(360px, calc(100vw - 32px));
  }
  .app-dialog.about-dialog .dialog-heading {
    margin-bottom: 12px;
  }
</style>
