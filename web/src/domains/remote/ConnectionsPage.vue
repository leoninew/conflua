<template>
  <div class="connections-page">
    <RemoteGatewaysCard section-id="connections-gateways" stay-on-connections-on-switch />
    <RemoteHostsSettingsCard standalone section-id="connections-devices" />
  </div>
</template>

<script setup lang="ts">
  import RemoteGatewaysCard from "@/domains/settings/RemoteGatewaysCard.vue";
  import RemoteHostsSettingsCard from "@/domains/settings/RemoteHostsSettingsCard.vue";
</script>

<style scoped>
  .connections-page {
    width: min(100%, 640px);
    margin: 0 auto;
    padding: 16px 16px 48px;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }
  .connections-page > :deep(.settings-section:first-of-type) {
    border-top: 0;
  }
  .connections-page > :deep(.settings-section:first-of-type .settings-card-header) {
    padding-top: 4px;
  }
  @media (max-width: 720px) {
    .connections-page {
      padding: 16px max(14px, env(safe-area-inset-right)) calc(28px + env(safe-area-inset-bottom))
        max(14px, env(safe-area-inset-left));
    }
  }
</style>
