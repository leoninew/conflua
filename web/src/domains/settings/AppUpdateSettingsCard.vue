<template>
  <SettingsCard v-if="update.available.value" :title="t('appUpdate.title')" :section-id="sectionId">
    <div v-if="formattedCurrentVersion || update.hasUpdate.value" class="app-update-version-row">
      <p v-if="formattedCurrentVersion" class="app-update-current">
        {{ t("appUpdate.currentVersion", { version: formattedCurrentVersion }) }}
      </p>
      <AppNewVersionLink />
    </div>
  </SettingsCard>
</template>

<script setup lang="ts">
  import { computed, onMounted } from "vue";
  import { useI18n } from "vue-i18n";

  import AppNewVersionLink from "@/components/AppNewVersionLink.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";
  import { formatAppVersion, getCachedAppVersion } from "@/services/appMeta";
  import { useAppUpdate } from "@/services/appUpdate";

  defineProps<{ sectionId: string }>();

  const { t } = useI18n();
  const update = useAppUpdate();
  const formattedCurrentVersion = computed(() => {
    const raw = update.state.value?.currentVersion || getCachedAppVersion() || "";
    return raw ? formatAppVersion(raw) : "";
  });

  onMounted(() => {
    void update.refresh();
  });
</script>

<style scoped>
  .app-update-version-row {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 4px 10px;
  }
  .app-update-current {
    margin: 0;
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    color: hsl(var(--muted-foreground));
    font-variant-numeric: tabular-nums;
  }
</style>
