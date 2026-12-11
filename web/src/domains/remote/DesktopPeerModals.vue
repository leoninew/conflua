<template>
  <DesktopPeerPairingModal
    v-if="pairing"
    :key="pairing.targetId"
    :target="pairing"
    :auto-start="pairingAutoStart"
    @select="select"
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
    @close="managing = false"
    @pair="openPairing($event, true)"
    @connected="select($event)"
    @saved="handleSaved"
  />
</template>

<script setup lang="ts">
  import { onScopeDispose } from "vue";
  import { activePeer, activePeerId, onRemoteRevoked } from "@/services/remoteContext";
  import DesktopPeerDeleteDialog from "./DesktopPeerDeleteDialog.vue";
  import DesktopPeerDialog from "./DesktopPeerDialog.vue";
  import DesktopPeerPairingModal from "./DesktopPeerPairingModal.vue";
  import { useDesktopPeerSwitcher } from "./desktopPeerSwitcher";

  const {
    managing,
    removing,
    pairing,
    pairingAutoStart,
    notifyPeersChanged,
    openPairing,
    closePairing,
    select,
  } = useDesktopPeerSwitcher();

  function handleSaved() {
    managing.value = false;
    notifyPeersChanged();
  }

  function handleDeleted(targetId: string) {
    removing.value = undefined;
    notifyPeersChanged();
    if (activePeerId.value === targetId) {
      select(undefined);
    }
  }

  onScopeDispose(
    onRemoteRevoked(() => {
      if (activePeer.value && !pairing.value && !removing.value) {
        openPairing(activePeer.value, false);
      }
    }),
  );
</script>
