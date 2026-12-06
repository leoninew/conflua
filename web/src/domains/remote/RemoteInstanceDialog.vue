<template>
  <AppDialog
    :open="switcher.open.value"
    :title="t('remote.switchInstance')"
    :busy="busy"
    content-class="remote-instance-dialog"
    @close="handleClose"
  >
    <p class="remote-dialog-subtitle">{{ t("remote.switcherSubtitle") }}</p>
    <RemoteInstancePicker
      v-if="switcher.open.value"
      mode="dialog"
      @busy-change="busy = $event"
      @close="handleClose"
    />
  </AppDialog>
</template>

<script setup lang="ts">
  import { ref, watch } from "vue";
  import { useI18n } from "vue-i18n";

  import AppDialog from "@/components/AppDialog.vue";
  import { useRemoteInstanceSwitcher } from "@/domains/remote/instanceSwitcher";
  import RemoteInstancePicker from "@/domains/remote/RemoteInstancePicker.vue";

  const { t } = useI18n();
  const switcher = useRemoteInstanceSwitcher();
  const busy = ref(false);

  watch(switcher.open, (isOpen) => {
    if (!isOpen) {
      busy.value = false;
    }
  });

  function handleClose(): void {
    if (busy.value) {
      return;
    }
    switcher.closeSwitcher();
  }
</script>

<style scoped>
  .remote-dialog-subtitle {
    margin: 0 0 14px;
    color: hsl(var(--muted-foreground));
    font-size: var(--font-size-body);
    line-height: var(--line-height-body);
  }
</style>
