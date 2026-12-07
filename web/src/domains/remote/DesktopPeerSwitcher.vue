<template>
  <footer v-if="desktopShell || localManagementAvailable" class="peer-footer">
    <button type="button" aria-haspopup="dialog" @click="open = true">
      <AppIcon :name="activePeer ? 'network' : 'monitor'" />
      <span>{{ t("peers.switcher") }}</span
      ><strong>{{ activePeer?.label ?? t("peers.local") }}</strong>
      <span v-if="activePeer" class="peer-mode">{{
        t(`remoteAccess.source.${activePeer.mode}`)
      }}</span>
      <AppIcon name="chevron-down" />
    </button>
    <button v-if="activePeer && !open" type="button" @click="select(undefined)">
      {{ t("peers.backLocal") }}
    </button>
    <DesktopPeerDialog
      v-if="open && !pairing"
      @close="open = false"
      @select="select"
      @pair="pairing = $event"
    />
    <DesktopPeerPairingModal
      v-if="pairing"
      :key="pairing.targetId"
      :target="pairing"
      @select="select"
      @close="pairing = undefined"
    />
  </footer>
</template>

<script setup lang="ts">
  import { onMounted, onScopeDispose, ref } from "vue";
  import { useI18n } from "vue-i18n";
  import AppIcon from "@/components/AppIcon.vue";
  import DesktopPeerDialog from "./DesktopPeerDialog.vue";
  import DesktopPeerPairingModal from "./DesktopPeerPairingModal.vue";
  import { activePeer, onRemoteRevoked } from "@/services/remoteContext";
  import { listPeers, type RemotePeerTargetView } from "@/services/remotePeersApi";

  const { t } = useI18n();
  const emit = defineEmits<{ select: [target: RemotePeerTargetView | undefined] }>();
  const props = defineProps<{ desktopShell: boolean }>();
  const localManagementAvailable = ref(false);
  const open = ref(false);
  const pairing = ref<RemotePeerTargetView>();
  const probe = new AbortController();
  onMounted(async () => {
    if (!props.desktopShell) {
      try {
        await listPeers(probe.signal);
        localManagementAvailable.value = true;
      } catch {
        return;
      }
    }
  });
  const unsubscribe = onRemoteRevoked(() => {
    if (activePeer.value) {
      open.value = true;
      pairing.value = activePeer.value;
    }
  });
  onScopeDispose(() => {
    probe.abort();
    unsubscribe();
  });

  function select(target?: RemotePeerTargetView) {
    pairing.value = undefined;
    open.value = false;
    emit("select", target);
  }
</script>

<style scoped>
  .peer-footer {
    display: flex;
    justify-content: space-between;
    flex: none;
    border-top: 1px solid hsl(var(--border));
    background: hsl(var(--card));
    padding: 2px 12px;
  }
  .peer-footer > button {
    display: flex;
    max-width: 100%;
    align-items: center;
    gap: 8px;
    padding: 4px 6px;
    font-size: var(--font-size-caption);
    color: hsl(var(--muted-foreground));
  }
  .peer-footer strong {
    color: hsl(var(--foreground));
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .peer-footer svg {
    width: 16px;
    flex-shrink: 0;
  }
  .peer-mode {
    color: hsl(var(--primary));
    background: hsl(var(--primary) / 0.1);
    border-radius: 4px;
    padding: 1px 5px;
  }
</style>
