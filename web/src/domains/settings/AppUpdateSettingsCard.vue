<template>
  <SettingsCard v-if="update.available.value" :title="t('appUpdate.title')" :section-id="sectionId">
    <p v-if="currentVersion" class="app-update-current">
      {{ t("appUpdate.currentVersion", { version: `v${currentVersion}` }) }}
    </p>
    <AppUpdateSection />
  </SettingsCard>
</template>

<script setup lang="ts">
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import AppUpdateSection from "@/components/AppUpdateSection.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { getCachedAppVersion } from "@/services/appMeta";
  import { useAppUpdate } from "@/services/appUpdate";

  defineProps<{ sectionId: string }>();

  const { t } = useI18n();
  const update = useAppUpdate();
  const currentVersion = computed(
    () => update.state.value?.currentVersion || getCachedAppVersion() || "",
  );
</script>

<style scoped>
  .app-update-current {
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--muted-foreground));
    font-variant-numeric: tabular-nums;
  }
</style>
