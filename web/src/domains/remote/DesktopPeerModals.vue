<template>
  <DesktopPeerPairingModal
    v-if="pairing"
    :key="pairing.targetId"
    :target="pairing"
    :auto-start="pairingAutoStart"
    @select="handlePairingSelected"
    @close="closePairing"
  />
  <DesktopPeerDialog
    v-else-if="managing"
    @close="handleAddClosed"
    @pair="handleAddPair"
    @connected="handleAddConnected"
  />
</template>

<script setup lang="ts">
  import DesktopPeerDialog from "./DesktopPeerDialog.vue";
  import DesktopPeerPairingModal from "./DesktopPeerPairingModal.vue";
  import { useDesktopPeerModalsController } from "./desktopPeerModals";

  const {
    managing,
    pairing,
    pairingAutoStart,
    closePairing,
    handleAddClosed,
    handleAddPair,
    handleAddConnected,
    handlePairingSelected,
  } = useDesktopPeerModalsController();
</script>
