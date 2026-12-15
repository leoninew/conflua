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
  <LocalConnectionAddressDialog
    :open="localAddressesOpen && !pairing && !managing"
    :local-label="localLabel"
    @close="closeLocalAddresses"
  />
</template>

<script setup lang="ts">
  import DesktopPeerDialog from "./DesktopPeerDialog.vue";
  import DesktopPeerPairingModal from "./DesktopPeerPairingModal.vue";
  import { useDesktopPeerModalsController } from "./desktopPeerModals";
  import LocalConnectionAddressDialog from "./LocalConnectionAddressDialog.vue";

  const {
    localLabel,
    managing,
    localAddressesOpen,
    pairing,
    pairingAutoStart,
    closeLocalAddresses,
    closePairing,
    handleAddClosed,
    handleAddPair,
    handleAddConnected,
    handlePairingSelected,
  } = useDesktopPeerModalsController();
</script>
