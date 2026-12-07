<template>
  <button
    v-if="remote.accessMode.value === 'gate'"
    type="button"
    class="remote-instance-button"
    :aria-label="
      remote.instanceId.value
        ? `${t('remote.currentInstance', { instanceId: remote.instanceId.value })} · ${t('remote.switchInstance')}`
        : t('remote.switchInstance')
    "
    :title="t('remote.switchInstance')"
    @click="openInstancePicker"
  >
    <AppIcon name="network" class="remote-instance-icon" />
    <span class="remote-instance-id">{{
      remote.instanceId.value ?? t("remote.selectInstance")
    }}</span>
    <span class="remote-instance-action">
      <span class="remote-instance-action-label">{{ t("remote.switchAction") }}</span>
      <ArrowLeftRight :size="14" :stroke-width="1.8" aria-hidden="true" />
    </span>
  </button>
</template>

<script setup lang="ts">
  import { ArrowLeftRight } from "@lucide/vue";
  import { useI18n } from "vue-i18n";

  import AppIcon from "@/components/AppIcon.vue";
  import { openInstanceSwitcher } from "@/domains/remote/instanceSwitcher";
  import { useRemoteContext } from "@/services/remoteContext";

  const emit = defineEmits<{ select: [] }>();
  const { t } = useI18n();
  const remote = useRemoteContext();

  function openInstancePicker(): void {
    emit("select");
    openInstanceSwitcher();
  }
</script>
