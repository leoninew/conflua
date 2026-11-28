<template>
  <div class="settings-page">
    <header class="settings-heading">
      <h1>{{ t("settings.title") }}</h1>
      <AppButton variant="secondary" @click="goBack">
        <template #icon><ArrowLeft :size="14" aria-hidden="true" /></template>
        {{ t("settings.back") }}
      </AppButton>
    </header>
    <LanguageSettingsCard section-id="settings-language" />
    <AgentSettingsCard section-id="settings-agents" />
  </div>
</template>

<script setup lang="ts">
  import { ArrowLeft } from "@lucide/vue";
  import { useI18n } from "vue-i18n";
  import { useRouter } from "vue-router";

  import AppButton from "@/components/AppButton.vue";
  import AgentSettingsCard from "@/domains/settings/AgentSettingsCard.vue";
  import LanguageSettingsCard from "@/domains/settings/LanguageSettingsCard.vue";

  const { t } = useI18n();
  const router = useRouter();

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
  @media (max-width: 480px) {
    .settings-page {
      padding-inline: 12px;
    }
  }
</style>
