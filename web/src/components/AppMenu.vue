<template>
  <div ref="menuActionsRef" class="app-menu-actions">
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
      <DropdownMenuRoot :open="menuOpen" :modal="false" @update:open="handleMenuOpenChange">
        <DropdownMenuTrigger as-child>
          <button
            type="button"
            class="icon-button app-menu-trigger app-menu-dropdown-trigger"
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
              <AppIcon :name="themeIcons[preferences.theme]" />
              <span class="app-menu-label">{{ t("settings.appearance") }}</span>
            </DropdownMenuItem>
            <DropdownMenuItem
              v-if="menuVisibility.showBackLocalItem"
              class="room-menu-action"
              :title="t('peers.backLocal')"
              @select="returnToLocal"
            >
              <AppIcon name="arrow-left" />
              <span class="app-menu-label">{{ t("settings.back") }}</span>
            </DropdownMenuItem>
            <DropdownMenuItem
              v-if="menuVisibility.showSettingsItem"
              class="room-menu-action"
              :disabled="settingsDisabled"
              :aria-keyshortcuts="settingsAriaKeyshortcuts"
              @select="openSettings"
            >
              <AppIcon name="settings" />
              <span class="app-menu-label">{{ t("settings.title") }}</span>
              <span v-if="settingsShortcutText" class="app-menu-shortcut" aria-hidden="true">
                {{ settingsShortcutText }}
              </span>
            </DropdownMenuItem>
            <DropdownMenuItem
              v-if="menuVisibility.showShortcutsItem"
              class="room-menu-action"
              :aria-keyshortcuts="helpAriaKeyshortcuts"
              @select="openShortcutsHelp"
            >
              <AppIcon name="keyboard" />
              <span class="app-menu-label">{{ t("shortcuts.menuItem") }}</span>
              <span v-if="helpShortcutText" class="app-menu-shortcut" aria-hidden="true">
                {{ helpShortcutText }}
              </span>
            </DropdownMenuItem>
            <DropdownMenuItem v-if="menuVisibility.showHelpItem" as-child>
              <a
                class="room-menu-action"
                href="https://leoninew.github.io/conflua/"
                target="_blank"
                rel="noopener noreferrer"
                @click="closeMenu"
              >
                <AppIcon name="book-open" />
                <span class="app-menu-label">{{ t("appMenu.help") }}</span>
              </a>
            </DropdownMenuItem>
            <DropdownMenuItem
              v-if="menuVisibility.showAboutItem"
              class="room-menu-action"
              @select="openAbout"
            >
              <AppIcon name="info" />
              <span class="app-menu-label">{{ t("appMenu.about") }}</span>
              <span
                v-if="appUpdate.hasUpdate.value"
                class="status-badge app-menu-update-badge"
                data-tone="info"
              >
                {{ t("appUpdate.badgeHint") }}
              </span>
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
      <div class="about-brand-header">
        <img :src="BRAND_ICON_URL" alt="" width="48" height="48" />
        <div class="about-brand">Conflua</div>
      </div>
      <AboutInfoContent v-if="aboutOpen" ref="aboutInfoRef" />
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
  import { computed, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRoute, useRouter } from "vue-router";

  import AboutInfoContent from "@/components/AboutInfoContent.vue";
  import AppDialog from "@/components/AppDialog.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import { resolveAppMenuVisibility } from "@/components/appMenuPolicy";
  import { useOptionalDesktopPeerSwitcher } from "@/domains/remote/desktopPeerSwitcher";
  import { BRAND_ICON_URL, loadAppVersion } from "@/services/appMeta";
  import { useAppUpdate } from "@/services/appUpdate";
  import {
    canOpenAndroidLocalHub,
    isAndroidShell,
    openAndroidClientSettings,
  } from "@/services/capacitorShell";
  import {
    formatAriaKeyshortcuts,
    formatShortcutText,
    useOptionalShortcutsHelp,
  } from "@/services/keyboardShortcuts";
  import { activePeer, isDesktopShell, useRemoteContext } from "@/services/remoteContext";
  import { onDesktopShellReady } from "@/services/shell/desktopBridge";
  import { usePreferencesStore } from "@/stores/preferences";
  import { useToastsStore } from "@/stores/toasts";
  import { nextThemePreference } from "@/theme";

  const props = withDefaults(
    defineProps<{ sessionReady?: boolean; mobile?: boolean; desktopShell?: boolean }>(),
    {
      sessionReady: true,
      mobile: false,
      desktopShell: undefined,
    },
  );

  const { t } = useI18n();
  const route = useRoute();
  const router = useRouter();
  const preferences = usePreferencesStore();
  const toasts = useToastsStore();
  const remote = useRemoteContext();
  const appUpdate = useAppUpdate();
  const peerSwitcher = useOptionalDesktopPeerSwitcher();
  const shortcutsHelp = useOptionalShortcutsHelp();
  const settingsShortcutText = computed(() => formatShortcutText("open-settings"));
  const settingsAriaKeyshortcuts = computed(() => formatAriaKeyshortcuts("open-settings"));
  const helpShortcutText = computed(() => formatShortcutText("show-shortcuts"));
  const helpAriaKeyshortcuts = computed(() => formatAriaKeyshortcuts("show-shortcuts"));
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
  const detectedDesktopShell = ref(isDesktopShell());
  const desktopShell = computed(() => props.desktopShell ?? detectedDesktopShell.value);
  const mobileClient = computed(() => !desktopShell.value && (isAndroidShell() || props.mobile));
  const isPeerControlled = computed(() => Boolean(activePeer.value));
  const isRemoteControlled = computed(
    () => isPeerControlled.value || remote.accessMode.value !== "local",
  );
  const menuVisibility = computed(() =>
    resolveAppMenuVisibility({
      isRemoteControlled: isRemoteControlled.value,
      isPeerControlled: isPeerControlled.value,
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
  const aboutInfoRef = ref<InstanceType<typeof AboutInfoContent> | null>(null);
  const menuActionsRef = useTemplateRef<HTMLDivElement>("menuActionsRef");
  let closeTimer: ReturnType<typeof setTimeout> | undefined;
  let openedByPointer = false;
  let openedByHover = false;
  let hoverArmed = false;
  let listeningForPointerMove = false;
  let ignoreNextToggleClose = false;
  let suppressCloseAutoFocus = false;
  const themeIcons = { system: "monitor", light: "sun", dark: "moon" } as const;
  const nextTheme = computed(() => nextThemePreference(preferences.theme));
  const themeLabel = computed(() =>
    t("appMenu.cycleTheme", {
      current: t(`settings.${preferences.theme}`),
      next: t(`settings.${nextTheme.value}`),
    }),
  );

  function syncDesktopShell(): void {
    if (!detectedDesktopShell.value && isDesktopShell()) {
      detectedDesktopShell.value = true;
    }
  }

  let unsubscribeDesktopShellReady: (() => void) | undefined;

  function stopPointerMoveListener(): void {
    if (!listeningForPointerMove || typeof window === "undefined") {
      return;
    }
    window.removeEventListener("pointermove", handleWindowPointerMove);
    listeningForPointerMove = false;
  }

  function armHover(): void {
    hoverArmed = true;
    stopPointerMoveListener();
  }

  function handleWindowPointerMove(event: PointerEvent): void {
    if (event.pointerType === "touch") {
      return;
    }
    const triggerEl = menuActionsRef.value?.querySelector?.(".app-menu-dropdown-trigger");
    const isDomNode =
      event.target !== null &&
      (typeof Node !== "undefined"
        ? event.target instanceof Node
        : typeof event.target === "object");
    if (
      isDomNode &&
      typeof triggerEl?.contains === "function" &&
      triggerEl.contains(event.target as Node)
    ) {
      return;
    }
    armHover();
  }

  function disarmHover(): void {
    hoverArmed = false;
    if (typeof window === "undefined" || listeningForPointerMove) {
      return;
    }
    window.addEventListener("pointermove", handleWindowPointerMove, { passive: true });
    listeningForPointerMove = true;
  }

  onMounted(() => {
    unsubscribeDesktopShellReady = onDesktopShellReady(syncDesktopShell);
    syncDesktopShell();
    disarmHover();
    void loadAppVersion();
  });

  watch(
    () => route.fullPath,
    () => {
      closeMenu();
      disarmHover();
    },
  );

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

  function handleMenuOpenChange(nextOpen: boolean): void {
    if (!nextOpen && ignoreNextToggleClose) {
      ignoreNextToggleClose = false;
      openedByHover = false;
      return;
    }
    ignoreNextToggleClose = false;
    if (!nextOpen) {
      openedByHover = false;
    }
    menuOpen.value = nextOpen;
  }

  function closeMenu(): void {
    cancelClose();
    openedByHover = false;
    ignoreNextToggleClose = false;
    menuOpen.value = false;
  }

  function handleTriggerKeydown(): void {
    openedByPointer = false;
    openedByHover = false;
    ignoreNextToggleClose = false;
    suppressCloseAutoFocus = false;
  }

  function handleTriggerPointerDown(event: PointerEvent): void {
    openedByPointer = true;
    suppressCloseAutoFocus = true;
    ignoreNextToggleClose =
      event.pointerType !== "touch" && event.button === 0 && menuOpen.value && openedByHover;
  }

  function handleTriggerPointerEnter(event: PointerEvent): void {
    if (event.pointerType === "touch" || !hoverArmed) {
      return;
    }
    cancelClose();
    if (!menuOpen.value) {
      openedByPointer = true;
      openedByHover = true;
      suppressCloseAutoFocus = true;
    }
    menuOpen.value = true;
  }

  function handlePointerLeave(event: PointerEvent): void {
    if (event.pointerType === "touch") {
      return;
    }
    armHover();
    ignoreNextToggleClose = false;
    cancelClose();
    closeTimer = setTimeout(() => {
      suppressCloseAutoFocus = true;
      openedByHover = false;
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

  onBeforeUnmount(() => {
    cancelClose();
    stopPointerMoveListener();
    unsubscribeDesktopShellReady?.();
    unsubscribeDesktopShellReady = undefined;
  });

  function returnToLocal(): void {
    closeMenu();
    peerSwitcher?.select();
  }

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

  function openAbout(): void {
    closeMenu();
    aboutOpen.value = true;
    aboutInfoRef.value?.refresh();
  }

  function openShortcutsHelp(): void {
    closeMenu();
    suppressCloseAutoFocus = true;
    shortcutsHelp?.open();
  }

  defineExpose({
    menuOpen,
    closeMenu,
    handleMenuOpenChange,
    handleTriggerKeydown,
    handleTriggerPointerDown,
    handleTriggerPointerEnter,
    handlePointerLeave,
  });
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
  .app-menu-label {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .app-menu-update-badge {
    margin-left: auto;
    flex: none;
    white-space: nowrap;
  }
  .app-menu-shortcut {
    margin-left: auto;
    padding-left: 16px;
    flex: none;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    white-space: nowrap;
  }
  .app-menu-trigger :deep(svg) {
    width: 20px;
    height: 20px;
  }
  @media (max-width: 720px) {
    .app-menu-theme-trigger {
      display: none;
    }
  }
  .about-content {
    display: grid;
    gap: 16px;
    padding: 8px 4px 4px;
  }
  .about-brand-header {
    display: flex;
    flex-direction: column;
    align-items: center;
    text-align: center;
  }
  .about-brand-header img {
    flex: none;
  }
  .about-brand {
    margin-top: 10px;
    font-size: var(--font-size-title);
    line-height: var(--line-height-title);
    font-weight: 600;
  }
</style>

<style>
  .room-switcher-menu.app-menu-content {
    min-width: 196px;
    max-width: min(280px, calc(100vw - 24px));
  }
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
