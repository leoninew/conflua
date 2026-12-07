<template>
  <div ref="pageRoot" class="settings-page">
    <TabsRoot v-model="activeTab" :unmount-on-hide="false">
      <TabsList class="settings-tabs" :aria-label="t('settings.tabsLabel')">
        <TabsTrigger class="settings-tab" value="system">{{ t("settings.tabSystem") }}</TabsTrigger>
        <TabsTrigger v-if="remoteAccess.available.value" class="settings-tab" value="connection">
          {{ t("settings.tabConnection") }}
        </TabsTrigger>
        <TabsTrigger class="settings-tab" value="agents">{{ t("settings.agents") }}</TabsTrigger>
      </TabsList>
      <TabsContent value="system">
        <div id="settings-system" tabindex="-1">
          <UserNameSettingsCard section-id="settings-user-name" />
          <LanguageSettingsCard section-id="settings-language" />
        </div>
      </TabsContent>
      <TabsContent v-if="remoteAccess.available.value" value="connection">
        <div id="settings-connection" class="settings-layout" tabindex="-1">
          <SettingsNav
            :label="t('settings.tabConnection')"
            :items="connectionNavItems"
            :active-id="activeConnectionSection"
            @select="goToConnectionSection"
          />
          <div class="settings-content">
            <RemoteAccessCard section-id="settings-remote-access" />
          </div>
        </div>
      </TabsContent>
      <TabsContent value="agents">
        <div id="settings-agents" class="settings-layout" tabindex="-1">
          <SettingsNav
            :label="t('settings.agents')"
            :items="agentNavItems"
            :active-id="activeAgentSection"
            @select="goToAgentSection"
          />
          <div class="settings-content">
            <AgentSettingsCard
              v-for="runtime in AGENT_RUNTIMES"
              :key="runtime.id"
              :runtime="runtime.id"
              :section-id="`settings-${runtime.id}`"
            />
          </div>
        </div>
      </TabsContent>
    </TabsRoot>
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
  import { TabsContent, TabsList, TabsRoot, TabsTrigger } from "reka-ui";
  import { computed, nextTick, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRoute } from "vue-router";

  import AgentSettingsCard from "@/domains/settings/AgentSettingsCard.vue";
  import LanguageSettingsCard from "@/domains/settings/LanguageSettingsCard.vue";
  import RemoteAccessCard from "@/domains/settings/RemoteAccessCard.vue";
  import SettingsNav, { type SettingsNavItem } from "@/domains/settings/SettingsNav.vue";
  import {
    findScrollContainer,
    resolveScrollActiveSection,
  } from "@/domains/settings/settingsScrollSpy";
  import UserNameSettingsCard from "@/domains/settings/UserNameSettingsCard.vue";
  import { useRemoteAccessBridge } from "@/services/remoteAccessBridge";
  import { AGENT_RUNTIMES } from "@/services/runtimeRegistry";

  type SettingsTab = "system" | "connection" | "agents";

  const { t } = useI18n();
  const route = useRoute();
  const remoteAccess = useRemoteAccessBridge();
  const pageRoot = useTemplateRef<HTMLElement>("pageRoot");
  const activeTab = ref<SettingsTab>("system");

  const hasLanSection = computed(
    () => !remoteAccess.snapshot.value || remoteAccess.snapshot.value.lan !== undefined,
  );
  const connectionNavItems = computed<SettingsNavItem[]>(() => [
    ...(hasLanSection.value ? [{ id: "remote-lan", label: "remoteAccess.lanTitle" }] : []),
    { id: "remote-gate", label: "remoteAccess.gateTitle" },
    { id: "remote-pending", label: "remoteAccess.pending" },
    { id: "remote-devices", label: "remoteAccess.devices" },
  ]);
  const agentNavItems: SettingsNavItem[] = AGENT_RUNTIMES.map(
    ({ id, icon, settingsSectionKey }) => ({
      id,
      icon,
      label: settingsSectionKey,
    }),
  );

  const activeConnectionSection = ref("remote-lan");
  const activeAgentSection = ref<string>(AGENT_RUNTIMES[0].id);

  watch(hasLanSection, (hasLan) => {
    if (!hasLan && activeConnectionSection.value === "remote-lan") {
      activeConnectionSection.value = "remote-gate";
    }
  });

  const sectionHashes: Record<SettingsTab, string[]> = {
    system: ["#settings-system", "#settings-user-name", "#settings-language"],
    connection: [
      "#settings-connection",
      "#settings-remote-access",
      "#settings-remote-lan",
      "#settings-remote-gate",
      "#settings-remote-pending",
      "#settings-remote-devices",
    ],
    agents: ["#settings-agents", ...AGENT_RUNTIMES.map(({ id }) => `#settings-${id}`)],
  };

  const BACK_TO_TOP_THRESHOLD = 160;
  let scrollTarget: HTMLElement | Window | null = null;
  let scrollFrame = 0;
  let suppressScrollUntil = 0;
  const showBackToTop = ref(false);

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

  function focusSection(elementId: string): void {
    suppressScrollUntil = Date.now() + 150;
    const section = document.getElementById(elementId);
    section?.focus({ preventScroll: true });
    section?.scrollIntoView({ block: "start" });
  }

  function goToConnectionSection(id: string): void {
    activeConnectionSection.value = id;
    focusSection(`settings-${id}`);
  }

  function goToAgentSection(id: string): void {
    activeAgentSection.value = id;
    focusSection(`settings-${id}`);
  }

  function syncActiveFromScroll(): void {
    if (typeof window === "undefined" || typeof document === "undefined") {
      return;
    }
    const container = getScrollContainer();
    updateBackToTopVisibility(container);
    if (Date.now() < suppressScrollUntil) {
      return;
    }
    const items =
      activeTab.value === "connection"
        ? connectionNavItems.value
        : activeTab.value === "agents"
          ? agentNavItems
          : [];
    if (!items.length) {
      return;
    }
    const containerTop = container ? container.getBoundingClientRect().top : 0;
    const threshold = containerTop + 48;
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
    if (!nextId) {
      return;
    }
    if (activeTab.value === "connection") {
      activeConnectionSection.value = nextId;
    } else if (activeTab.value === "agents") {
      activeAgentSection.value = nextId;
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

  onMounted(() => {
    if (typeof window === "undefined") {
      return;
    }
    scrollTarget = findScrollContainer(pageRoot.value) ?? window;
    scrollTarget.addEventListener("scroll", onScroll, { passive: true });
    updateBackToTopVisibility();
  });

  onBeforeUnmount(() => {
    scrollTarget?.removeEventListener("scroll", onScroll);
    if (scrollFrame) {
      cancelAnimationFrame(scrollFrame);
    }
  });

  watch(activeTab, () => {
    void nextTick(() => syncActiveFromScroll());
  });

  async function syncHash(hash: string) {
    const tab = (Object.keys(sectionHashes) as SettingsTab[]).find((key) =>
      sectionHashes[key].includes(hash),
    );
    if (!tab) {
      return;
    }
    if (tab === "connection" && !remoteAccess.available.value) {
      activeTab.value = "system";
      return;
    }
    activeTab.value = tab;
    const sectionId = hash.slice("#settings-".length);
    if (tab === "connection" && connectionNavItems.value.some((item) => item.id === sectionId)) {
      activeConnectionSection.value = sectionId;
    } else if (tab === "agents" && agentNavItems.some((item) => item.id === sectionId)) {
      activeAgentSection.value = sectionId;
    }
    await nextTick();
    if (route.hash === hash && activeTab.value === tab) {
      focusSection(hash.slice(1));
    }
  }

  watch(() => route.hash, syncHash, { immediate: true });
  watch(remoteAccess.available, (available) => {
    if (!available && activeTab.value === "connection") {
      activeTab.value = "system";
    }
    if (available && sectionHashes.connection.includes(route.hash)) {
      void syncHash(route.hash);
    }
  });
</script>

<style scoped>
  .settings-page {
    display: grid;
    gap: 20px;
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
  .settings-tabs {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
  }
  .settings-tab {
    min-height: 36px;
    padding: 4px 8px;
    border-bottom: 2px solid transparent;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
  }
  .settings-tab:hover,
  .settings-tab[data-state="active"] {
    color: hsl(var(--foreground));
  }
  .settings-tab[data-state="active"] {
    border-bottom-color: hsl(var(--primary));
    font-weight: 500;
  }
  .settings-tab:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -2px;
  }
  .settings-layout {
    display: grid;
    grid-template-columns: 12rem minmax(0, 1fr);
    column-gap: 28px;
  }
  .settings-content {
    min-width: 0;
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
    border-radius: 999px;
    border: 1px solid hsl(var(--border));
    background: hsl(var(--card) / 0.94);
    color: hsl(var(--foreground));
    box-shadow: 0 4px 12px rgb(15 23 42 / 0.1);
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
    .settings-tab {
      min-height: 42px;
      padding: 6px 10px;
    }
    .settings-back-to-top {
      width: 42px;
      height: 42px;
    }
  }
  @media (max-width: 640px) {
    .settings-page {
      gap: 14px;
      padding: 16px max(16px, env(safe-area-inset-right)) calc(32px + env(safe-area-inset-bottom))
        max(16px, env(safe-area-inset-left));
    }
    .settings-layout {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  @media (max-width: 480px) {
    .settings-page {
      padding-inline: max(12px, env(safe-area-inset-left)) max(12px, env(safe-area-inset-right));
    }
    .settings-back-to-top {
      right: max(12px, env(safe-area-inset-right));
      bottom: max(16px, env(safe-area-inset-bottom));
    }
  }
</style>
