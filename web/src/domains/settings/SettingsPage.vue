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
        <ul>
          <li v-for="entry in sections" :key="entry.id">
            <a
              :href="`#settings-${entry.id}`"
              :aria-current="activeSection === entry.id ? 'location' : undefined"
              @click.prevent="goToSection(entry.id)"
            >
              <AppIcon :name="entry.icon" />
              {{ t(entry.label) }}
            </a>
          </li>
        </ul>
      </nav>
      <div class="settings-content">
        <template v-for="entry in sections" :key="entry.id">
          <LanguageSettingsCard
            v-if="entry.id === 'language'"
            :section-id="`settings-${entry.id}`"
          />
          <PresetSettingsCard v-else :section="entry.id" :section-id="`settings-${entry.id}`" />
        </template>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
  import { ArrowLeft } from "@lucide/vue";
  import { onMounted, ref } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRouter } from "vue-router";

  import AppButton from "@/components/AppButton.vue";
  import AppIcon from "@/components/AppIcon.vue";
  import LanguageSettingsCard from "@/domains/settings/LanguageSettingsCard.vue";
  import PresetSettingsCard from "@/domains/settings/PresetSettingsCard.vue";

  const { t } = useI18n();
  const router = useRouter();
  const sections = [
    { id: "language", icon: "language", label: "settings.language" },
    { id: "roles", icon: "skill", label: "memberRoles.title" },
    { id: "topics", icon: "hash", label: "topicTemplates.title" },
  ] as const;
  type SectionId = (typeof sections)[number]["id"];
  const activeSection = ref<SectionId>("language");

  function goToSection(id: SectionId): void {
    const section = document.getElementById(`settings-${id}`);
    if (!section) {
      return;
    }
    activeSection.value = id;
    section.focus({ preventScroll: true });
    section.scrollIntoView({ block: "start" });
  }

  function goBack(): void {
    if (router.options.history.state.settingsFromMenu === true) {
      router.back();
      return;
    }
    void router.replace({ name: "room" });
  }

  onMounted(() => {
    const entry = sections.find(({ id }) => router.currentRoute.value.hash === `#settings-${id}`);
    if (entry) {
      goToSection(entry.id);
    }
  });
</script>

<style scoped>
  .settings-page {
    display: grid;
    gap: 16px;
    width: min(100%, 1120px);
    margin: 0 auto;
    padding: 16px 24px 40px;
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
    grid-template-columns: 10.5rem minmax(0, 1fr);
    column-gap: 24px;
  }
  .settings-index {
    position: sticky;
    top: 16px;
    align-self: start;
    padding-inline-end: 12px;
    border-inline-end: 1px solid hsl(var(--border));
  }
  .settings-index ul {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .settings-index a {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 36px;
    padding: 4px 8px;
    border-inline-start: 2px solid transparent;
    color: hsl(var(--muted-foreground));
    text-decoration: none;
    overflow-wrap: anywhere;
  }
  .settings-index a:hover,
  .settings-index a[aria-current="location"] {
    background: hsl(var(--muted));
    color: hsl(var(--foreground));
  }
  .settings-index a[aria-current="location"] {
    border-inline-start-color: hsl(var(--primary));
  }
  .settings-index a:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: -2px;
  }
  .settings-index svg {
    flex: none;
    width: 16px;
    height: 16px;
  }
  @media (max-width: 640px) {
    .settings-layout {
      grid-template-columns: minmax(0, 1fr);
    }
    .settings-index {
      position: static;
      padding: 0 0 8px;
      border-inline-end: 0;
    }
    .settings-index ul {
      flex-direction: row;
      flex-wrap: wrap;
    }
  }
  @media (max-width: 480px) {
    .settings-page {
      padding-inline: 12px;
    }
  }
</style>
