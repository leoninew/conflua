<template>
  <DesktopPeerPairingModal
    v-if="pairing"
    :key="pairing.targetId"
    :target="pairing"
    :auto-start="pairingAutoStart"
    @select="select"
    @close="closePairing"
  />
  <DesktopPeerDialog
    v-else-if="managing"
    @close="managing = false"
    @select="select"
    @pair="openPairing($event, true)"
  />
</template>

<script setup lang="ts">
  import { onScopeDispose } from "vue";
  import { activePeer, onRemoteRevoked } from "@/services/remoteContext";
  import DesktopPeerDialog from "./DesktopPeerDialog.vue";
  import DesktopPeerPairingModal from "./DesktopPeerPairingModal.vue";
  import { useDesktopPeerSwitcher } from "./desktopPeerSwitcher";

  const { managing, pairing, pairingAutoStart, openPairing, closePairing, select } =
    useDesktopPeerSwitcher();
  onScopeDispose(
    onRemoteRevoked(() => {
      if (activePeer.value && !pairing.value) {
        openPairing(activePeer.value, false);
      }
    }),
  );
</script>
