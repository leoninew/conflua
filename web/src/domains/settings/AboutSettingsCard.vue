<template>
  <SettingsCard :title="t('appMenu.about')" :section-id="sectionId">
    <AboutInfoContent show-changelog />
  </SettingsCard>
</template>

<script setup lang="ts">
  import { useI18n } from "vue-i18n";

  import AboutInfoContent from "@/components/AboutInfoContent.vue";
  import SettingsCard from "@/domains/settings/SettingsCard.vue";

  defineProps<{ sectionId: string }>();

  const { t } = useI18n();
</script>
