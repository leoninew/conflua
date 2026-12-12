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
  import { onScopeDispose, ref } from "vue";
  import { useI18n } from "vue-i18n";

  import DeviceAddressDialog, {
    type ValidDeviceAddress,
  } from "@/domains/remote/DeviceAddressDialog.vue";
  import type { MessageDescriptor } from "@/i18n";
  import { describeApiError } from "@/services/api";
  import {
    checkPeerAccess,
    createPeer,
    type RemotePeerTargetView,
  } from "@/services/remotePeersApi";
  import { useToastsStore } from "@/stores/toasts";

  const emit = defineEmits<{
    close: [];
    pair: [target: RemotePeerTargetView];
    connected: [target: RemotePeerTargetView];
    saved: [target: RemotePeerTargetView];
  }>();

  const { t } = useI18n();
  const toasts = useToastsStore();
  const busy = ref(false);
  const error = ref<MessageDescriptor>();
  const controller = new AbortController();
  const { signal } = controller;
  onScopeDispose(() => controller.abort());

  async function save(parsed: ValidDeviceAddress, label: string): Promise<void> {
    if (busy.value) {
      return;
    }
    busy.value = true;
    error.value = undefined;
    try {
      const peer = await createPeer({
        mode: parsed.mode,
        baseUrl: parsed.origin,
        label,
        ...(parsed.mode === "gate" ? { serverDeviceId: parsed.serverDeviceId } : {}),
      });
      if (signal.aborted) {
        return;
      }
      try {
        const { state, target } = await checkPeerAccess(peer.targetId, signal);
        if (signal.aborted) {
          return;
        }
        if (state === "authorized") {
          emit("connected", target);
          return;
        }
        if (state === "offline") {
          toasts.info({ key: "peers.addedOffline" });
          emit("saved", target);
          return;
        }
        emit("pair", target);
      } catch {
        if (!signal.aborted) {
          toasts.info({ key: "peers.addedOffline" });
          emit("saved", peer);
        }
      }
    } catch (caught) {
      error.value = describeApiError(caught, "peers.failed");
    } finally {
      busy.value = false;
    }
  }
</script>
