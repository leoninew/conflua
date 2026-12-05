<template>
  <button
    v-if="remote.remoteMode.value"
    type="button"
    class="remote-instance-button"
    :aria-label="
      remote.instanceId.value
        ? t('remote.currentInstance', { instanceId: remote.instanceId.value })
        : t('remote.switchInstance')
    "
    :title="t('remote.switchInstance')"
    @click="openInstancePicker"
  >
    <AppIcon name="network" />
    <span class="remote-instance-id">{{
      remote.instanceId.value ?? t("remote.selectInstance")
    }}</span>
  </button>
</template>

<script setup lang="ts">
  import { useI18n } from "vue-i18n";
  import { useRouter } from "vue-router";

  import AppIcon from "@/components/AppIcon.vue";
  import { useRemoteContext } from "@/services/remoteContext";

  const emit = defineEmits<{ select: [] }>();
  const { t } = useI18n();
  const router = useRouter();
  const remote = useRemoteContext();

  function openInstancePicker(): void {
    emit("select");
    void router.push({ name: "remote-picker" });
  }
</script>
