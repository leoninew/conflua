<template>
  <div class="settings-page">
    <header class="settings-heading">
      <h1>{{ t("settings.title") }}</h1>
      <AppButton variant="secondary" @click="goBack">
        <template #icon><ArrowLeft :size="14" aria-hidden="true" /></template>
        {{ t("settings.back") }}
      </AppButton>
    </header>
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
        <div id="settings-connection" tabindex="-1">
          <RemoteAccessCard section-id="settings-remote-access" />
        </div>
      </TabsContent>
      <TabsContent value="agents">
        <div id="settings-agents" tabindex="-1">
          <AgentSettingsCard
            v-for="runtime in AGENT_RUNTIMES"
            :key="runtime.id"
            :runtime="runtime.id"
            :section-id="`settings-${runtime.id}`"
          />
        </div>
      </TabsContent>
    </TabsRoot>
  </div>
</template>

<script setup lang="ts">
  import { ArrowLeft } from "@lucide/vue";
  import { TabsContent, TabsList, TabsRoot, TabsTrigger } from "reka-ui";
  import { nextTick, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRoute, useRouter } from "vue-router";

  import AppButton from "@/components/AppButton.vue";
  import AgentSettingsCard from "@/domains/settings/AgentSettingsCard.vue";
  import LanguageSettingsCard from "@/domains/settings/LanguageSettingsCard.vue";
  import RemoteAccessCard from "@/domains/settings/RemoteAccessCard.vue";
  import UserNameSettingsCard from "@/domains/settings/UserNameSettingsCard.vue";
  import { useRemoteAccessBridge } from "@/services/remoteAccessBridge";
  import { AGENT_RUNTIMES } from "@/services/runtimeRegistry";

  type SettingsTab = "system" | "connection" | "agents";
  const sectionHashes: Record<SettingsTab, string[]> = {
    system: ["#settings-system", "#settings-user-name", "#settings-language"],
    connection: ["#settings-connection", "#settings-remote-access"],
    agents: ["#settings-agents", ...AGENT_RUNTIMES.map(({ id }) => `#settings-${id}`)],
  };

  const { t } = useI18n();
  const route = useRoute();
  const router = useRouter();
  const remoteAccess = useRemoteAccessBridge();
  const activeTab = ref<SettingsTab>("system");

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
    await nextTick();
    if (route.hash === hash && activeTab.value === tab) {
      const section = document.getElementById(hash.slice(1));
      section?.focus({ preventScroll: true });
      section?.scrollIntoView({ block: "start" });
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

  function goBack(): void {
    if (router.options.history.state.settingsFromMenu === true) {
      router.back();
      return;
    }
    void router.replace({ name: "room" });
  }
</script>

<style scoped>
  .settings-page {
    display: grid;
    gap: 20px;
    width: min(100%, 1440px);
    margin: 0 auto;
    padding: 20px 24px 48px;
  }
  .settings-heading {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .settings-heading h1 {
    margin: 0;
    font-size: var(--font-size-title);
    line-height: var(--line-height-title);
    font-weight: 600;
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
    font-weight: 600;
  }
  .settings-tab:hover,
  .settings-tab[data-state="active"] {
    color: hsl(var(--foreground));
  }
  .settings-tab[data-state="active"] {
    border-bottom-color: hsl(var(--primary));
  }
  .settings-tab:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -2px;
  }
  @media (max-width: 480px) {
    .settings-page {
      padding-inline: 12px;
    }
  }
</style>
