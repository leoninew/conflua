<template>
  <DesktopPeerPairingModal
    v-if="pairing"
    :key="pairing.targetId"
    :target="pairing"
    @select="select"
    @close="pairing = undefined"
  />
  <DesktopPeerDialog
    v-else-if="managing"
    @close="managing = false"
    @select="select"
    @pair="pairing = $event"
  />
</template>

<script setup lang="ts">
  import { onScopeDispose } from "vue";
  import { activePeer, onRemoteRevoked } from "@/services/remoteContext";
  import DesktopPeerDialog from "./DesktopPeerDialog.vue";
  import DesktopPeerPairingModal from "./DesktopPeerPairingModal.vue";
  import { useDesktopPeerSwitcher } from "./desktopPeerSwitcher";

  const { managing, pairing, select } = useDesktopPeerSwitcher();
  onScopeDispose(
    onRemoteRevoked(() => {
      if (activePeer.value) {
        pairing.value = activePeer.value;
      }
    }),
  );
</script>
