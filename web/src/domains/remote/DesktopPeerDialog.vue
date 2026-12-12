<template>
  <DeviceAddressDialog
    open
    :busy="busy"
    :error="error"
    :address-label="t('peers.address')"
    input-id-prefix="peer"
    @close="emit('close')"
    @clear-error="error = undefined"
    @submit="save"
  />
</template>

<script setup lang="ts">
  import { useI18n } from "vue-i18n";

  import DeviceAddressDialog from "@/domains/remote/DeviceAddressDialog.vue";
  import { useDesktopPeerAddController } from "@/domains/remote/desktopPeerModals";
  import type { RemotePeerTargetView } from "@/services/remotePeersApi";

  const emit = defineEmits<{
    close: [];
    pair: [target: RemotePeerTargetView];
    connected: [target: RemotePeerTargetView];
  }>();

  const { t } = useI18n();
  const { busy, error, save } = useDesktopPeerAddController({
    onConnected: (target) => emit("connected", target),
    onPair: (target) => emit("pair", target),
  });
</script>
