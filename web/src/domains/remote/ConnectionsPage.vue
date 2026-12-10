<template>
  <div class="connections-page">
    <div v-if="errorBanner" class="connections-alert" role="alert">
      <span>{{ errorBanner }}</span>
    </div>
    <RemoteGatewaysCard section-id="connections-gateways" stay-on-connections-on-switch />
    <RemoteHostsSettingsCard standalone section-id="connections-devices" />
  </div>
</template>

<script setup lang="ts">
  import { computed } from "vue";
  import { useI18n } from "vue-i18n";
  import { useRoute } from "vue-router";

  import RemoteGatewaysCard from "@/domains/settings/RemoteGatewaysCard.vue";
  import RemoteHostsSettingsCard from "@/domains/settings/RemoteHostsSettingsCard.vue";
  import { useRemoteContext } from "@/services/remoteContext";

  const { t } = useI18n();
  const route = useRoute();
  const remote = useRemoteContext();

  const errorBanner = computed(() => {
    const code =
      (typeof route.query.error === "string" ? route.query.error : undefined) ??
      remote.lastErrorCode.value;
    return code === "invalid_instance_routing" ? t("errors.invalid_instance_routing") : undefined;
  });
</script>

<style scoped>
  .connections-page {
    width: min(100%, 640px);
    margin: 0 auto;
    padding: 16px 16px 48px;
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }
  .connections-alert {
    margin-bottom: 12px;
    padding: 10px 12px;
    border: 1px solid hsl(var(--destructive) / 0.35);
    border-radius: var(--radius-sm);
    background: hsl(var(--destructive) / 0.08);
    color: hsl(var(--destructive));
    font-size: var(--font-size-caption);
    line-height: var(--line-height-caption);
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
