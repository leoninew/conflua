<template>
  <a
    v-if="update.hasUpdate.value"
    class="app-new-version-link"
    :href="update.releaseUrl.value"
    target="_blank"
    rel="noopener noreferrer"
    :aria-label="ariaLabel"
  >
    {{ t("appUpdate.badgeHint") }}
  </a>
</template>

<script setup lang="ts">
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";

  import { formatAppVersion } from "@/services/appMeta";
  import { useAppUpdate } from "@/services/appUpdate";

  const { t } = useI18n();
  const update = useAppUpdate();

  const ariaLabel = computed(() => {
    const latest = update.state.value?.latestVersion;
    if (latest) {
      return t("appUpdate.available", { version: formatAppVersion(latest) });
    }
    return t("appUpdate.badgeHint");
  });
</script>

<style scoped>
  .app-new-version-link {
    color: hsl(var(--primary));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
    font-weight: 400;
    text-decoration: none;
    white-space: nowrap;
  }
  .app-new-version-link:hover {
    text-decoration: underline;
  }
  .app-new-version-link:focus-visible {
    outline: 2px solid hsl(var(--primary));
    outline-offset: 2px;
    border-radius: 3px;
  }
</style>
