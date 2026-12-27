<template>
  <div ref="pageRoot" class="settings-page">
    <div class="settings-mobile-nav">
      <div class="settings-mobile-tabs" role="tablist" :aria-label="t('settings.tabsLabel')">
        <button
          v-for="group in navGroups"
          :key="group.id"
          type="button"
          role="tab"
          class="settings-mobile-tab"
          :aria-selected="activeGroup === group.id"
          @click="selectGroup(group.id)"
        >
          <span>{{ t(group.label) }}</span>
          <span
            v-if="group.id === 'connection' && pendingCount > 0"
            class="settings-mobile-tab-badge"
            >{{ pendingCount }}</span
          >
        </button>
      </div>
      <div
        v-if="activeGroupItems.length > 1"
        class="settings-mobile-sections"
        :aria-label="t('settings.index')"
      >
        <button
          v-for="item in activeGroupItems"
          :key="item.id"
          type="button"
          class="settings-mobile-section-chip"
          :aria-current="activeSectionId === item.id ? 'location' : undefined"
          @click="selectSection(activeGroup, item.id, $event.detail === 0)"
        >
          <span>{{ t(item.label) }}</span>
          <span v-if="item.badge" class="settings-mobile-tab-badge">{{ item.badge }}</span>
        </button>
      </div>
    </div>

    <div class="settings-layout">
      <SettingsNav
        :label="t('settings.index')"
        :groups="navGroups"
        :active-group="activeGroup"
        :active-id="activeSectionId"
        @select="selectSection"
      />
      <div class="settings-content">
        <div v-show="activeGroup === 'general'" id="settings-general" tabindex="-1">
          <AppearanceSettingsCard section-id="settings-appearance" local />
          <LanguageSettingsCard section-id="settings-language" local />
          <AutoReadSettingsCard section-id="settings-auto-read" />
          <AlertSettingsCard section-id="settings-alerts" />
          <UserNameSettingsCard section-id="settings-user-name" local />
          <DesktopShellSettingsCard
            v-if="showDesktopShellCard"
            section-id="settings-desktop-shell"
          />
          <ExternalEditorSettingsCard
            v-if="showExternalEditorCard"
            section-id="settings-external-editor"
          />
          <AboutSettingsCard section-id="settings-about" />
        </div>

        <div
          v-if="showShortcutsCard"
          v-show="activeGroup === 'shortcuts'"
          id="settings-shortcuts-panel"
          tabindex="-1"
        >
          <ShortcutsSettingsCard section-id="settings-shortcuts" />
        </div>

        <div v-show="activeGroup === 'connection'" id="settings-connection" tabindex="-1">
          <RemoteLanAccessCard />
          <RemoteGatewaysCard section-id="settings-remote-gateways" />
          <RemoteHostsSettingsCard v-if="showRemoteHostsCard" section-id="settings-remote-hosts" />
          <RemoteAuthSettingsCard
            v-if="remoteAccess.available.value"
            section-id="settings-remote-auth"
          />
        </div>

        <div v-show="activeGroup === 'agents'" id="settings-agents" tabindex="-1">
          <AgentSettingsCard
            :key="activeAgentRuntime"
            :runtime="activeAgentRuntime"
            :section-id="`settings-${activeAgentRuntime}`"
            :active="activeGroup === 'agents'"
            local
          />
        </div>
      </div>
    </div>

    <button
      v-if="showBackToTop"
      type="button"
      class="settings-back-to-top"
      :aria-label="t('settings.backToTop')"
      :title="t('settings.backToTop')"
      @click="scrollToTop"
    >
      <ArrowUp :size="16" :stroke-width="1.7" aria-hidden="true" />
    </button>
  </div>
</template>

<script setup lang="ts">
  import { ArrowUp } from "@lucide/vue";
  import { computed, nextTick, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRoute } from "vue-router";

  import { useOptionalDesktopPeerSwitcher } from "@/domains/remote/desktopPeerSwitcher";
  import AboutSettingsCard from "@/domains/settings/AboutSettingsCard.vue";
  import AgentSettingsCard from "@/domains/settings/AgentSettingsCard.vue";
  import AlertSettingsCard from "@/domains/settings/AlertSettingsCard.vue";
  import AppearanceSettingsCard from "@/domains/settings/AppearanceSettingsCard.vue";
  import AutoReadSettingsCard from "@/domains/settings/AutoReadSettingsCard.vue";
  import DesktopShellSettingsCard from "@/domains/settings/DesktopShellSettingsCard.vue";
  import ExternalEditorSettingsCard from "@/domains/settings/ExternalEditorSettingsCard.vue";
  import LanguageSettingsCard from "@/domains/settings/LanguageSettingsCard.vue";
  import RemoteAuthSettingsCard from "@/domains/settings/RemoteAuthSettingsCard.vue";
  import RemoteGatewaysCard from "@/domains/settings/RemoteGatewaysCard.vue";
  import RemoteHostsSettingsCard from "@/domains/settings/RemoteHostsSettingsCard.vue";
  import RemoteLanAccessCard from "@/domains/settings/RemoteLanAccessCard.vue";
  import SettingsNav, { type SettingsNavGroup } from "@/domains/settings/SettingsNav.vue";
  import ShortcutsSettingsCard from "@/domains/settings/ShortcutsSettingsCard.vue";
  import { resolveSettingsHash, type SettingsGroupId } from "@/domains/settings/settingsNavigation";
  import {
    findScrollContainer,
    resolveScrollActiveSection,
  } from "@/domains/settings/settingsScrollSpy";
  import UserNameSettingsCard from "@/domains/settings/UserNameSettingsCard.vue";
  import { isAndroidShell } from "@/services/capacitorShell";
  import { canOpenLocalDesktopWorkspace } from "@/services/desktopShellUx";
  import { useRemoteAccessBridge } from "@/services/remoteAccessBridge";
  import { isDesktopShell } from "@/services/remoteContext";
  import { onDesktopShellReady } from "@/services/shell/desktopBridge";
  import type { AgentRuntime } from "@/services/roomApi";
  import { AGENT_RUNTIMES, isAgentRuntime } from "@/services/runtimeRegistry";
  import { useAgentSetupStore } from "@/stores/agentSetup";

  const { t } = useI18n();
  const route = useRoute();
  const remoteAccess = useRemoteAccessBridge();
  const agentSetup = useAgentSetupStore();
  const peerSwitcher = useOptionalDesktopPeerSwitcher();
  const showRemoteHostsCard = computed(() => Boolean(peerSwitcher?.available.value));
  const hasConnectionGroup = computed(
    () => remoteAccess.available.value || showRemoteHostsCard.value,
  );
  const mobileQuery =
    typeof window !== "undefined" && typeof window.matchMedia === "function"
      ? window.matchMedia("(max-width: 720px)")
      : undefined;
  const mobile = ref(mobileQuery?.matches ?? false);
  const desktopShell = ref(isDesktopShell());
  const showShortcutsCard = computed(() => !mobile.value && !isAndroidShell());
  const showDesktopShellCard = computed(
    () => (desktopShell.value || isDesktopShell()) && !mobile.value,
  );
  const showExternalEditorCard = computed(
    () => canOpenLocalDesktopWorkspace.value && !mobile.value,
  );
  const pageRoot = useTemplateRef<HTMLElement>("pageRoot");

  function syncMobileViewport(): void {
    mobile.value = mobileQuery?.matches ?? false;
  }

  function updateDesktopShell(): void {
    desktopShell.value = isDesktopShell();
  }

  const activeGroup = ref<SettingsGroupId>("general");
  const agentsSetupLoadedOnce = ref(false);
  const activeSections = ref<Record<SettingsGroupId, string>>({
    general: "appearance",
    shortcuts: "shortcuts",
    connection: "remote-lan",
    agents: AGENT_RUNTIMES[0].id,
  });

  const activeAgentRuntime = computed<AgentRuntime>(() => {
    const candidate = activeSections.value.agents;
    return isAgentRuntime(candidate) ? candidate : AGENT_RUNTIMES[0].id;
  });

  function agentNavHint(runtime: AgentRuntime): string | undefined {
    const item = agentSetup.items[runtime];
    if (!item) {
      return undefined;
    }
    if (item.installJob?.status === "running") {
      return "settings.agentSetup.navHintInstalling";
    }
    if (item.status === "missing") {
      return "settings.agentSetup.navHintMissing";
    }
    if (item.status === "invalid_path") {
      return "settings.agentSetup.navHintInvalidPath";
    }
    return undefined;
  }

  function ensureAgentsSetupLoaded(): void {
    if (agentsSetupLoadedOnce.value || agentSetup.loadingAll) {
      return;
    }
    if (AGENT_RUNTIMES.every(({ id }) => Boolean(agentSetup.items[id]))) {
      agentsSetupLoadedOnce.value = true;
      return;
    }
    agentsSetupLoadedOnce.value = true;
    void agentSetup.loadAll({ local: true });
  }

  const pendingCount = computed(() => remoteAccess.snapshot.value?.pendingPairings.length ?? 0);

  const navGroups = computed<SettingsNavGroup[]>(() => [
    {
      id: "general",
      label: "settings.tabGeneral",
      items: [
        { id: "appearance", label: "settings.appearanceTitle", icon: "palette" },
        { id: "language", label: "settings.language", icon: "language" },
        { id: "auto-read", label: "settings.autoReadTitle", icon: "volume" },
        { id: "alerts", label: "alerts.navLabel", icon: "bell" },
        { id: "user-name", label: "settings.userName", icon: "user" },
        ...(showDesktopShellCard.value
          ? [{ id: "desktop-shell", label: "desktopShell.navLabel", icon: "monitor" as const }]
          : []),
        ...(showExternalEditorCard.value
          ? [{ id: "external-editor", label: "externalEditor.navLabel", icon: "wrench" as const }]
          : []),
        { id: "about", label: "appMenu.about", icon: "info" },
      ],
    },
    ...(showShortcutsCard.value
      ? [
          {
            id: "shortcuts" as const,
            label: "shortcuts.settings.navLabel",
            hideTitle: true,
            items: [
              { id: "shortcuts", label: "shortcuts.settings.navLabel", icon: "keyboard" as const },
            ],
          },
        ]
      : []),
    ...(hasConnectionGroup.value
      ? [
          {
            id: "connection" as const,
            label: "settings.tabConnection",
            items: [
              ...(remoteAccess.available.value
                ? [
                    { id: "remote-lan", label: "remoteAccess.lanTitle", icon: "network" as const },
                    {
                      id: "remote-gateways",
                      label: "gateways.relayTitle",
                      icon: "globe" as const,
                    },
                  ]
                : []),
              ...(showRemoteHostsCard.value
                ? [
                    {
                      id: "remote-hosts",
                      label: "peers.connectionsTitle",
                      icon: "monitor-cloud" as const,
                    },
                  ]
                : []),
              ...(remoteAccess.available.value
                ? [
                    {
                      id: "remote-auth",
                      label: "remoteAccess.authTitle",
                      icon: "shield" as const,
                      badge: pendingCount.value > 0 ? pendingCount.value : undefined,
                    },
                  ]
                : []),
            ],
          },
        ]
      : []),
    {
      id: "agents",
      label: "settings.agents",
      items: AGENT_RUNTIMES.map(({ id, icon, settingsSectionKey }) => {
        const hint = agentNavHint(id);
        return {
          id,
          icon,
          label: settingsSectionKey,
          ...(hint ? { hint } : {}),
        };
      }),
    },
  ]);

  const activeGroupItems = computed(
    () => navGroups.value.find((group) => group.id === activeGroup.value)?.items ?? [],
  );
  const activeSectionId = computed(() => {
    const current = activeSections.value[activeGroup.value];
    if (activeGroupItems.value.some((item) => item.id === current)) {
      return current;
    }
    return activeGroupItems.value[0]?.id ?? "";
  });

  watch(
    [hasConnectionGroup, showRemoteHostsCard, showShortcutsCard],
    ([connectionAvailable, , shortcutsAvailable]) => {
      if (!connectionAvailable && activeGroup.value === "connection") {
        activeGroup.value = "general";
      }
      if (!shortcutsAvailable && activeGroup.value === "shortcuts") {
        activeGroup.value = "general";
      }
      if ((connectionAvailable || shortcutsAvailable) && route.hash) {
        void syncHash(route.hash);
      }
    },
    { immediate: true },
  );

  const BACK_TO_TOP_THRESHOLD = 160;
  let scrollTarget: HTMLElement | Window | null = null;
  let scrollFrame = 0;
  let suppressScrollUntil = 0;
  const showBackToTop = ref(false);

  watch(
    activeGroup,
    (group) => {
      if (group === "agents") {
        ensureAgentsSetupLoaded();
      }
    },
    { immediate: true },
  );

  function getScrollContainer(): HTMLElement | null {
    return typeof HTMLElement !== "undefined" && scrollTarget instanceof HTMLElement
      ? scrollTarget
      : null;
  }

  function updateBackToTopVisibility(container = getScrollContainer()): void {
    if (typeof window === "undefined") {
      showBackToTop.value = false;
      return;
    }
    const scrollTop = container ? container.scrollTop : window.scrollY;
    showBackToTop.value = scrollTop > BACK_TO_TOP_THRESHOLD;
  }

  function scrollToTop(): void {
    if (typeof window === "undefined") {
      return;
    }
    const container = getScrollContainer();
    if (container) {
      container.scrollTo({ top: 0, behavior: "smooth" });
      return;
    }
    window.scrollTo({ top: 0, behavior: "smooth" });
  }

  function focusSection(elementId: string, options: { focus?: boolean } = {}): void {
    suppressScrollUntil = Date.now() + 200;
    if (typeof document === "undefined") {
      return;
    }
    const section = document.getElementById(elementId);
    if (!section) {
      return;
    }
    if (options.focus) {
      const heading = section.querySelector<HTMLElement>(
        ":scope > .settings-card-header h2[tabindex='-1']",
      );
      (heading ?? section).focus({ preventScroll: true });
    }
    section.scrollIntoView({ block: "start" });
  }

  async function selectGroup(group: SettingsGroupId): Promise<void> {
    activeGroup.value = group;
    await nextTick();
    const container = getScrollContainer();
    if (container) {
      container.scrollTop = 0;
    } else if (typeof window !== "undefined") {
      window.scrollTo({ top: 0 });
    }
    syncActiveFromScroll();
  }

  async function selectSection(
    group: SettingsGroupId,
    id: string,
    keyboard = false,
  ): Promise<void> {
    activeGroup.value = group;
    activeSections.value[group] = id;
    await nextTick();
    if (group === "agents" || group === "shortcuts") {
      const container = getScrollContainer();
      if (container) {
        container.scrollTop = 0;
      } else if (typeof window !== "undefined") {
        window.scrollTo({ top: 0 });
      }
      if (keyboard) {
        focusSection(`settings-${id}`, { focus: true });
      }
      updateBackToTopVisibility(container);
      return;
    }
    focusSection(`settings-${id}`, { focus: keyboard });
  }

  function syncActiveFromScroll(): void {
    if (typeof window === "undefined" || typeof document === "undefined") {
      return;
    }
    const container = getScrollContainer();
    updateBackToTopVisibility(container);
    if (
      activeGroup.value === "agents" ||
      activeGroup.value === "shortcuts" ||
      Date.now() < suppressScrollUntil
    ) {
      return;
    }
    const items = activeGroupItems.value;
    if (!items.length) {
      return;
    }
    const containerTop = container ? container.getBoundingClientRect().top : 0;
    const threshold = containerTop + 72;
    const scrollTop = container ? container.scrollTop : window.scrollY;
    const clientHeight = container ? container.clientHeight : window.innerHeight;
    const scrollHeight = container
      ? container.scrollHeight
      : (document.documentElement?.scrollHeight ?? 0);
    const atBottom =
      scrollTop > 0 &&
      scrollHeight > clientHeight + 2 &&
      scrollTop + clientHeight >= scrollHeight - 2;
    const sections = items.flatMap((item) => {
      const element = document.getElementById(`settings-${item.id}`);
      return element && typeof element.getBoundingClientRect === "function"
        ? [{ id: item.id, top: element.getBoundingClientRect().top }]
        : [];
    });
    const nextId = resolveScrollActiveSection({ sections, threshold, atBottom });
    if (nextId) {
      activeSections.value[activeGroup.value] = nextId;
    }
  }

  function onScroll(): void {
    if (scrollFrame) {
      return;
    }
    scrollFrame = requestAnimationFrame(() => {
      scrollFrame = 0;
      syncActiveFromScroll();
    });
  }

  let unsubscribeDesktopShellReady: (() => void) | undefined;

  onMounted(() => {
    if (typeof window === "undefined") {
      return;
    }
    syncMobileViewport();
    updateDesktopShell();
    mobileQuery?.addEventListener?.("change", syncMobileViewport);
    unsubscribeDesktopShellReady = onDesktopShellReady(updateDesktopShell);
    scrollTarget = findScrollContainer(pageRoot.value) ?? window;
    scrollTarget.addEventListener("scroll", onScroll, { passive: true });
    updateBackToTopVisibility();
    if (route.hash) {
      void syncHash(route.hash);
    }
  });

  onBeforeUnmount(() => {
    mobileQuery?.removeEventListener?.("change", syncMobileViewport);
    unsubscribeDesktopShellReady?.();
    unsubscribeDesktopShellReady = undefined;
    scrollTarget?.removeEventListener("scroll", onScroll);
    if (scrollFrame) {
      cancelAnimationFrame(scrollFrame);
    }
  });

  async function syncHash(hash: string) {
    const resolved = resolveSettingsHash(hash, remoteAccess.available.value);
    if (!resolved) {
      return;
    }
    if (resolved.group === "shortcuts" && !showShortcutsCard.value) {
      return;
    }
    activeGroup.value = resolved.group;
    activeSections.value[resolved.group] = resolved.sectionId;
    await nextTick();
    if (route.hash === hash && activeGroup.value === resolved.group) {
      focusSection(resolved.elementId);
    }
  }

  watch(() => route.hash, syncHash, { immediate: true });
</script>

<style scoped>
  .settings-page {
    display: grid;
    gap: 16px;
    width: min(100%, 1440px);
    margin: 0 auto;
    padding: 20px 24px 48px;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }
  .settings-page :deep(.setup-field > label),
  .settings-page :deep(.primary-button),
  .settings-page :deep(.secondary-button),
  .settings-page :deep(.warning-button) {
    font-weight: 400;
  }
  .settings-mobile-nav {
    display: none;
  }
  .settings-layout {
    display: grid;
    grid-template-columns: 208px minmax(0, 1fr);
    column-gap: 28px;
  }
  .settings-content {
    min-width: 0;
    max-width: 920px;
  }
  .settings-content > div:focus {
    outline: none;
  }
  .settings-content > div > :deep(.settings-section:first-of-type) {
    border-top: 0;
  }
  .settings-content > div > :deep(.settings-section:first-of-type .settings-card-header) {
    padding-top: 4px;
  }
  .settings-back-to-top {
    position: fixed;
    right: max(20px, env(safe-area-inset-right));
    bottom: max(20px, env(safe-area-inset-bottom));
    z-index: 20;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 38px;
    height: 38px;
    padding: 0;
    border-radius: var(--radius-md);
    border: 1px solid hsl(var(--border));
    background: hsl(var(--card) / 0.94);
    color: hsl(var(--foreground));
    box-shadow: var(--shadow-md);
    backdrop-filter: blur(8px);
    cursor: pointer;
    transition:
      background-color 120ms ease,
      border-color 120ms ease,
      transform 120ms ease;
  }
  .settings-back-to-top:hover {
    background: hsl(var(--muted));
    border-color: hsl(var(--foreground) / 0.2);
  }
  .settings-back-to-top:active {
    transform: translateY(1px);
  }
  .settings-back-to-top:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
  }
  @media (hover: none), (pointer: coarse) {
    .settings-back-to-top {
      width: 42px;
      height: 42px;
    }
  }
  @media (max-width: 720px) {
    .settings-page {
      gap: 12px;
      padding: 0 max(16px, env(safe-area-inset-right)) calc(32px + env(safe-area-inset-bottom))
        max(16px, env(safe-area-inset-left));
    }
    .settings-mobile-nav {
      position: sticky;
      top: 0;
      z-index: 15;
      display: grid;
      gap: 4px;
      margin-inline: calc(max(16px, env(safe-area-inset-left)) * -1);
      padding: 4px max(16px, env(safe-area-inset-right)) 6px max(16px, env(safe-area-inset-left));
      border-bottom: 1px solid hsl(var(--border));
      background: hsl(var(--background) / 0.96);
      backdrop-filter: blur(8px);
    }
    .settings-mobile-tabs {
      display: flex;
      align-items: stretch;
      gap: 20px;
      border-bottom: 1px solid hsl(var(--border) / 0.7);
      background: transparent;
      overflow-x: auto;
      scrollbar-width: none;
    }
    .settings-mobile-tabs::-webkit-scrollbar {
      display: none;
    }
    .settings-mobile-tab {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      flex: none;
      gap: 6px;
      min-height: 36px;
      padding: 6px 2px;
      margin-bottom: -1px;
      border: 0;
      border-bottom: 2px solid transparent;
      border-radius: 0;
      background: transparent;
      color: hsl(var(--muted-foreground));
      font-size: var(--font-size-body);
      line-height: var(--line-height-body);
      font-weight: 400;
      white-space: nowrap;
      transition:
        color 120ms ease,
        border-color 120ms ease;
    }
    .settings-mobile-tab[aria-selected="true"] {
      border-bottom-color: hsl(var(--primary));
      color: hsl(var(--primary));
      font-weight: 500;
    }
    .settings-mobile-tab-badge {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      min-width: 18px;
      height: 18px;
      padding: 0 4px;
      border-radius: 4px;
      background: hsl(var(--warning) / 0.18);
      color: hsl(var(--warning));
      font-size: var(--font-size-micro);
      line-height: var(--line-height-micro);
      font-weight: 400;
    }
    .settings-mobile-sections {
      display: flex;
      align-items: center;
      gap: 16px;
      padding-top: 2px;
      overflow-x: auto;
      scrollbar-width: none;
    }
    .settings-mobile-sections::-webkit-scrollbar {
      display: none;
    }
    .settings-mobile-section-chip {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      flex: none;
      min-height: 28px;
      padding: 4px 0;
      border: 0;
      border-radius: 0;
      background: transparent;
      color: hsl(var(--muted-foreground));
      font-size: var(--font-size-caption);
      line-height: var(--line-height-caption);
      font-weight: 400;
      white-space: nowrap;
      transition: color 120ms ease;
    }
    .settings-mobile-section-chip[aria-current="location"] {
      color: hsl(var(--foreground));
    }
    .settings-layout {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  @media (max-width: 480px) {
    .settings-page {
      padding-inline: max(12px, env(safe-area-inset-left)) max(12px, env(safe-area-inset-right));
    }
    .settings-mobile-nav {
      margin-inline: calc(max(12px, env(safe-area-inset-left)) * -1);
      padding-inline: max(12px, env(safe-area-inset-left)) max(12px, env(safe-area-inset-right));
    }
    .settings-back-to-top {
      right: max(12px, env(safe-area-inset-right));
      bottom: max(16px, env(safe-area-inset-bottom));
    }
  }
</style>
