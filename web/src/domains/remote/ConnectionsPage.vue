<template>
  <div class="connections-page">
    <RemoteHostsSettingsCard standalone section-id="connections-devices" />
  </div>
</template>

<script setup lang="ts">
  import RemoteHostsSettingsCard from "@/domains/settings/RemoteHostsSettingsCard.vue";
</script>

<style scoped>
  .connections-page {
    width: min(100%, 600px);
    margin: 0 auto;
    padding: 16px 16px 48px;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }
  @media (max-width: 720px) {
    .connections-page {
      padding: 16px max(14px, env(safe-area-inset-right)) calc(28px + env(safe-area-inset-bottom))
        max(14px, env(safe-area-inset-left));
    }
  }
</style>
