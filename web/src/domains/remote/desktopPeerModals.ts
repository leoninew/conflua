import { computed, onScopeDispose, ref, type Ref } from "vue";

import type { ValidDeviceAddress } from "@/domains/remote/DeviceAddressDialog.vue";
import { useDesktopPeerSwitcher } from "@/domains/remote/desktopPeerSwitcher";
import type { MessageDescriptor } from "@/i18n";
import { describeApiError } from "@/services/api";
import type { PairingTicket } from "@/services/pairingApi";
import { activePeer, onRemoteRevoked } from "@/services/remoteContext";
import {
  claimPeerPairing,
  deletePeer,
  pollPeerPairing,
  preparePeer,
  requestPeerPairing,
  type RemotePeerTargetView,
} from "@/services/remotePeersApi";
import { useToastsStore } from "@/stores/toasts";

export function useDesktopPeerAddController(callbacks: {
  onConnected: (target: RemotePeerTargetView) => void;
  onPair: (target: RemotePeerTargetView) => void;
}) {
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
      const { state, target } = await preparePeer(
        {
          mode: parsed.mode,
          baseUrl: parsed.origin,
          label,
          ...(parsed.mode === "gate" ? { serverDeviceId: parsed.serverDeviceId } : {}),
        },
        signal,
      );
      if (signal.aborted) {
        return;
      }
      if (state === "authorized") {
        callbacks.onConnected(target);
        return;
      }
      callbacks.onPair(target);
    } catch (caught) {
      if (!signal.aborted) {
        error.value = describeApiError(caught, "peers.failed");
      }
    } finally {
      busy.value = false;
    }
  }

  return {
    busy,
    error,
    save,
  };
}

export function useDesktopPeerPairingController(options: {
  target: Ref<RemotePeerTargetView>;
  onSelect: (target: RemotePeerTargetView | undefined) => void;
  onClose: () => void;
}) {
  const isRevokedActivePeer = computed(
    () => activePeer.value?.targetId === options.target.value.targetId,
  );
  const ticket = ref<PairingTicket>();
  const error = ref<MessageDescriptor>();
  const requesting = ref(false);
  let controller: AbortController | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;

  function stop(): void {
    controller?.abort();
    clearTimeout(timer);
    requesting.value = false;
  }

  function leave(local: boolean): void {
    stop();
    const targetId = options.target.value.targetId;
    if (!local && targetId.startsWith("draft-")) {
      void deletePeer(targetId).catch(() => {});
    }
    if (local) {
      options.onSelect(undefined);
    } else {
      options.onClose();
    }
  }

  function start(): void {
    stop();
    controller = new AbortController();
    ticket.value = undefined;
    error.value = undefined;
    requesting.value = true;
    const { signal } = controller;
    const id = options.target.value.targetId;
    const label = options.target.value.label;
    async function refresh(previous?: PairingTicket) {
      try {
        const next = previous
          ? await pollPeerPairing(id, previous.requestId, signal)
          : await requestPeerPairing(id, signal);
        if (signal.aborted) {
          return;
        }
        ticket.value = next;
        if (next.status === "approved") {
          const target = await claimPeerPairing(id, next.requestId, signal);
          if (!signal.aborted) {
            options.onSelect(target);
          }
        } else if (next.status === "rejected") {
          error.value = { key: "remote.rejectedNotice" };
        } else if (next.status === "offline") {
          error.value = {
            key: "remote.offlineNotice",
            params: { serverDeviceId: label },
          };
        } else if (next.status === "expired" || Date.parse(next.expiresAt) <= Date.now()) {
          error.value = { key: "remote.expiredNotice" };
        } else {
          timer = setTimeout(() => void refresh(next), 1500);
        }
      } catch (caught) {
        if (!signal.aborted) {
          error.value = describeApiError(caught, "peers.failed");
        }
      } finally {
        if (!signal.aborted) {
          requesting.value = false;
        }
      }
    }
    void refresh();
  }

  onScopeDispose(stop);

  return {
    isRevokedActivePeer,
    ticket,
    error,
    requesting,
    start,
    leave,
    stop,
  };
}

export function useDesktopPeerModalsController() {
  const toasts = useToastsStore();
  const switcher = useDesktopPeerSwitcher();
  const {
    localLabel,
    managing,
    localAddressesOpen,
    addNavigateOnSuccess,
    pairing,
    pairingAutoStart,
    pairingNavigateOnSuccess,
    pairingDestination,
    notifyPeersChanged,
    closeLocalAddresses,
    openPairing,
    closePairing,
    select,
  } = switcher;

  function handleAddClosed(): void {
    managing.value = false;
    addNavigateOnSuccess.value = true;
  }

  function handleAddPair(target: RemotePeerTargetView): void {
    openPairing(target, true, { navigateOnSuccess: addNavigateOnSuccess.value });
  }

  function handleAddConnected(target: RemotePeerTargetView): void {
    if (addNavigateOnSuccess.value) {
      select(target);
      return;
    }
    managing.value = false;
    addNavigateOnSuccess.value = true;
    notifyPeersChanged();
    toasts.success({ key: "peers.saved" });
  }

  function handlePairingSelected(target: RemotePeerTargetView | undefined): void {
    const destination = target ? pairingDestination.value : undefined;
    if (!target || pairingNavigateOnSuccess.value) {
      if (destination) {
        select(target, destination);
      } else {
        select(target);
      }
      return;
    }
    closePairing();
    toasts.success({ key: "peers.saved" });
  }

  onScopeDispose(
    onRemoteRevoked(() => {
      if (activePeer.value && !pairing.value) {
        openPairing(activePeer.value, false, { navigateOnSuccess: true });
      }
    }),
  );

  return {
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
  };
}
