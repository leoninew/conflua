<template>
  <DesktopPeerPairingModal
    v-if="pairing"
    :key="pairing.targetId"
    :target="pairing"
    :auto-start="pairingAutoStart"
    @select="handlePairingSelected"
    @close="closePairing"
  />
  <DesktopPeerDeleteDialog
    v-else-if="removing"
    :key="removing.targetId"
    :target="removing"
    @close="removing = undefined"
    @deleted="handleDeleted"
  />
  <DesktopPeerDialog
    v-else-if="managing"
    @close="handleAddClosed"
    @pair="handleAddPair"
    @connected="handleAddConnected"
  />
</template>

<script setup lang="ts">
  import DesktopPeerDeleteDialog from "./DesktopPeerDeleteDialog.vue";
  import DesktopPeerDialog from "./DesktopPeerDialog.vue";
  import DesktopPeerPairingModal from "./DesktopPeerPairingModal.vue";
  import { useDesktopPeerModalsController } from "./desktopPeerModals";

  const {
    managing,
    removing,
    pairing,
    pairingAutoStart,
    closePairing,
    handleAddClosed,
    handleAddPair,
    handleAddConnected,
    handlePairingSelected,
    handleDeleted,
  } = useDesktopPeerModalsController();
</script>
