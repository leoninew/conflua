<template>
  <div class="settings-page">
    <header class="settings-heading">
      <h1>{{ t("settings.title") }}</h1>
      <AppButton variant="secondary" @click="goBack">
        <template #icon><ArrowLeft :size="14" aria-hidden="true" /></template>
        {{ t("settings.back") }}
      </AppButton>
    </header>
    <div class="settings-layout">
      <nav class="settings-index" :aria-label="t('settings.index')">
        <ul class="settings-index-list">
          <li v-for="entry in navTree" :key="entry.id" class="settings-index-item">
            <a
              :href="`#settings-${entry.id}`"
              class="settings-index-link"
              :class="{ 'is-ancestor': isAncestorActive(entry) }"
              :aria-current="activeSection === entry.id ? 'location' : undefined"
              @click.prevent="goToSection(entry.id)"
            >
              <AppIcon :name="entry.icon" />
              <span>{{ t(entry.label) }}</span>
            </a>
            <ul v-if="entry.children?.length" class="settings-subindex">
              <li v-for="child in entry.children" :key="child.id">
                <a
                  :href="`#settings-${child.id}`"
                  class="settings-subindex-link"
                  :aria-current="activeSection === child.id ? 'location' : undefined"
                  @click.prevent="goToSection(child.id)"
                >
                  <AppIcon :name="child.icon" />
                  <span>{{ t(child.label) }}</span>
                </a>
              </li>
            </ul>
          </li>
        </ul>
      </nav>
      <div class="settings-content">
        <UserNameSettingsCard section-id="settings-user-name" />
        <LanguageSettingsCard section-id="settings-language" />
        <RemoteAccessCard v-if="remoteAccess.available.value" section-id="settings-remote-access" />
        <section
          id="settings-agents"
          class="settings-agent-group"
          aria-labelledby="settings-agents-title"
          tabindex="-1"
        >
          <header class="settings-group-header">
            <h2 id="settings-agents-title">{{ t("settings.agents") }}</h2>
          </header>
          <AgentSettingsCard
            v-for="runtime in AGENT_RUNTIMES"
            :key="runtime.id"
            :runtime="runtime.id"
            :section-id="`settings-${runtime.id}`"
          />
        </section>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
  import { ArrowLeft } from "@lucide/vue";
  import { computed, nextTick, onMounted, ref, watch } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRoute, useRouter } from "vue-router";

  import AppButton from "@/components/AppButton.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import AgentSettingsCard from "@/domains/settings/AgentSettingsCard.vue";
  import LanguageSettingsCard from "@/domains/settings/LanguageSettingsCard.vue";
  import RemoteAccessCard from "@/domains/settings/RemoteAccessCard.vue";
  import UserNameSettingsCard from "@/domains/settings/UserNameSettingsCard.vue";
  import { useRemoteAccessBridge } from "@/services/remoteAccessBridge";
  import { AGENT_RUNTIMES } from "@/services/runtimeRegistry";

  type AgentRuntime = (typeof AGENT_RUNTIMES)[number]["id"];
  type SectionId = "user-name" | "language" | "remote-access" | "agents" | AgentRuntime;
  type IconName = InstanceType<typeof AppIcon>["$props"]["name"];
  type NavChild = {
    id: AgentRuntime;
    icon: IconName;
    label: string;
  };
  type NavEntry = {
    id: Exclude<SectionId, AgentRuntime>;
    icon: IconName;
    label: string;
    children?: NavChild[];
  };

  const { t } = useI18n();
  const route = useRoute();
  const router = useRouter();
  const remoteAccess = useRemoteAccessBridge();

  const agentChildren: NavChild[] = AGENT_RUNTIMES.map(({ id, icon, settingsSectionKey }) => ({
    id,
    icon,
    label: settingsSectionKey,
  }));

  const navTree = computed<NavEntry[]>(() => [
    { id: "user-name", icon: "user", label: "settings.userName" },
    { id: "language", icon: "language", label: "settings.language" },
    ...(remoteAccess.available.value
      ? [{ id: "remote-access" as const, icon: "network" as const, label: "remoteAccess.title" }]
      : []),
    { id: "agents", icon: "bot", label: "settings.agents", children: agentChildren },
  ]);

  const allSectionIds = computed<SectionId[]>(() =>
    navTree.value.flatMap((entry) => [
      entry.id,
      ...(entry.children ? entry.children.map((child) => child.id) : []),
    ]),
  );

  const activeSection = ref<SectionId>("user-name");

  function isAncestorActive(entry: NavEntry): boolean {
    return Boolean(entry.children?.some((child) => child.id === activeSection.value));
  }

  function goToSection(id: SectionId): void {
    const section = document.getElementById(`settings-${id}`);
    if (!section) {
      return;
    }
    activeSection.value = id;
    section.focus({ preventScroll: true });
    section.scrollIntoView({ block: "start" });
  }

  function syncHash(hash: string): void {
    const matched = allSectionIds.value.find((id) => hash === `#settings-${id}`);
    if (matched) {
      goToSection(matched);
    }
  }

  function goBack(): void {
    if (router.options.history.state.settingsFromMenu === true) {
      router.back();
      return;
    }
    void router.replace({ name: "room" });
  }

  onMounted(() => {
    syncHash(route.hash);
  });

  watch(
    () => route.hash,
    (hash) => {
      syncHash(hash);
    },
  );

  watch(remoteAccess.available, (available) => {
    if (available) {
      void nextTick(() => syncHash(route.hash));
    } else if (activeSection.value === "remote-access") {
      activeSection.value = "language";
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
  .settings-layout {
    display: grid;
    grid-template-columns: 12rem minmax(0, 1fr);
    column-gap: 28px;
  }
  .settings-index {
    position: sticky;
    top: 16px;
    align-self: start;
    padding-inline-end: 12px;
    border-inline-end: 1px solid hsl(var(--border));
  }
  .settings-index-list,
  .settings-subindex {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .settings-subindex {
    margin-top: 2px;
  }
  .settings-index-link,
  .settings-subindex-link {
    display: flex;
    align-items: center;
    gap: 8px;
    border-inline-start: 2px solid transparent;
    border-radius: 0 6px 6px 0;
    color: hsl(var(--muted-foreground));
    text-decoration: none;
    overflow-wrap: anywhere;
  }
  .settings-index-link {
    min-height: 36px;
    padding: 6px 10px;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
    font-weight: 400;
  }
  .settings-subindex-link {
    min-height: 32px;
    padding: 4px 10px 4px 28px;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
  }
  .settings-index-link:hover,
  .settings-subindex-link:hover,
  .settings-index-link[aria-current="location"],
  .settings-subindex-link[aria-current="location"] {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }
  .settings-index-link.is-ancestor {
    color: hsl(var(--foreground));
    font-weight: 500;
  }
  .settings-index-link[aria-current="location"],
  .settings-subindex-link[aria-current="location"] {
    border-inline-start-color: hsl(var(--primary));
    font-weight: 500;
  }
  .settings-index-link:focus-visible,
  .settings-subindex-link:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -2px;
  }
  .settings-index-link :deep(svg) {
    flex: none;
    width: 16px;
    height: 16px;
  }
  .settings-subindex-link :deep(svg) {
    flex: none;
    width: 14px;
    height: 14px;
  }
  .settings-content {
    min-width: 0;
  }
  .settings-agent-group {
    min-width: 0;
    border-top: 1px solid hsl(var(--border));
    scroll-margin-block-start: 16px;
  }
  .settings-agent-group:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
  }
  .settings-group-header {
    padding: 16px 0 6px;
  }
  .settings-group-header h2 {
    margin: 0;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 600;
  }
  .settings-agent-group > :deep(.settings-section:first-of-type) {
    border-top: 0;
  }
  @media (max-width: 640px) {
    .settings-layout {
      grid-template-columns: minmax(0, 1fr);
    }
    .settings-index {
      position: static;
      padding: 0 0 12px;
      border-inline-end: 0;
      border-bottom: 1px solid hsl(var(--border));
    }
    .settings-index-list {
      flex-direction: row;
      flex-wrap: wrap;
      gap: 4px;
    }
    .settings-index-item {
      display: contents;
    }
    .settings-subindex {
      flex-direction: row;
      flex-wrap: wrap;
      gap: 4px;
      margin-top: 0;
    }
    .settings-subindex-link {
      padding-inline: 10px;
    }
  }
  @media (max-width: 480px) {
    .settings-page {
      padding-inline: 12px;
    }
  }
</style>
