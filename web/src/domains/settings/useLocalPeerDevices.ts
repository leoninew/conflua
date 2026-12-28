import { computed, onScopeDispose, ref, watch, type ComputedRef, type Ref } from "vue";
import { useI18n } from "vue-i18n";
import { useRouter, type RouteLocationRaw } from "vue-router";

import {
  checkEntryAssetsChanged,
  triggerServiceWorkerUpdate,
} from "@/domains/remote/assetVersionProbe";
import {
  buildUnreachableToastMessage,
  describePeerSwitchError,
} from "@/domains/remote/connectionsError";
import { useDesktopPeerSwitcher } from "@/domains/remote/desktopPeerSwitcher";
import {
  formatEndpointTitle,
  normalizeEndpointOrigin,
  type DeviceLiveStatus,
  type UnifiedDeviceRow,
} from "@/domains/settings/unifiedDeviceTypes";
import { translateMessage, type MessageDescriptor } from "@/i18n";
import { describeApiError } from "@/services/api";
import { removeDeviceCacheStorage } from "@/services/cacheStorage";
import { activePeer, syncActiveDesktopPeer } from "@/services/remoteContext";
import {
  checkPeerAccess,
  deletePeer,
  listPeerDirectory,
  renamePeer,
  type RemotePeerTargetView,
} from "@/services/remotePeersApi";
import { resetInstanceStores } from "@/stores/remoteSession";
import { useToastsStore } from "@/stores/toasts";

export function useLocalPeerDevices(options: {
  enabled: ComputedRef<boolean>;
  standalone: Ref<boolean>;
}) {
  const { t } = useI18n();
  const router = useRouter();
  const peerSwitcher = useDesktopPeerSwitcher();
  const toasts = useToastsStore();

  const targets = ref<RemotePeerTargetView[]>([]);
  const loading = ref(false);
  const loadError = ref<MessageDescriptor | null>(null);
  const switchingDeviceId = ref<string | null>(null);
  const refreshingDeviceId = ref<string | null>(null);
  const actionError = ref<string | null>(null);

  let activeRequest: AbortController | undefined;
  let probeController: AbortController | undefined;
  const switchController = new AbortController();

  const rows = computed<UnifiedDeviceRow[]>(() => {
    const peerRows: UnifiedDeviceRow[] = targets.value.map((endpoint) => {
      const isCurrent = endpoint.targetId === activePeer.value?.targetId;
      const address = formatEndpointTitle(endpoint.baseUrl, endpoint.mode, endpoint.serverDeviceId);
      return {
        id: endpoint.targetId,
        label: endpoint.label,
        icon: "monitor-cloud",
        isLocalSelf: false,
        channels: [
          {
            id: endpoint.targetId,
            mode: endpoint.mode,
            origin: normalizeEndpointOrigin(endpoint.baseUrl),
            title: address,
            active: isCurrent,
            authorized: endpoint.status === "authorized",
            peer: endpoint,
          },
        ],
        address,
        isCurrent,
        canSwitch: !isCurrent,
        canRefresh: true,
        canRename: true,
        canRemove: true,
        removeDisabled: isCurrent,
        statusBadge: endpoint.status,
        liveStatus: peerSwitcher.liveStatuses.value[endpoint.targetId],
        source: "local-peer",
        peer: endpoint,
        serverDeviceId: endpoint.serverDeviceId || undefined,
      };
    });
    if (!options.standalone.value && !activePeer.value) {
      return peerRows;
    }
    const localSelf: UnifiedDeviceRow = {
      id: "__local__",
      label: peerSwitcher.localLabel.value || t("peers.local"),
      icon: "monitor",
      isLocalSelf: true,
      channels: [],
      address: t("peers.local"),
      isCurrent: !activePeer.value,
      canSwitch: Boolean(activePeer.value),
      canRefresh: options.standalone.value && !activePeer.value,
      canRename: false,
      canRemove: false,
      removeDisabled: true,
      source: "local-self",
    };
    return [localSelf, ...peerRows];
  });

  async function loadPeers(): Promise<void> {
    if (!options.enabled.value) {
      targets.value = [];
      return;
    }
    activeRequest?.abort();
    const controller = new AbortController();
    activeRequest = controller;
    loading.value = true;
    loadError.value = null;
    try {
      const directory = await listPeerDirectory(controller.signal);
      if (!controller.signal.aborted) {
        targets.value = directory.targets;
        peerSwitcher.targets.value = directory.targets;
        peerSwitcher.localLabel.value = directory.localLabel;
        peerSwitcher.pruneLiveStatuses(directory.targets.map((item) => item.targetId));
        const active = directory.targets.find(
          (item) => item.targetId === activePeer.value?.targetId,
        );
        if (active) {
          syncActiveDesktopPeer(active);
        }
        void probeAllPeers();
      }
    } catch (caught) {
      if (!controller.signal.aborted) {
        loadError.value = describeApiError(caught, "peers.failed");
      }
    } finally {
      if (activeRequest === controller) {
        loading.value = false;
      }
    }
  }

  function openAddDialog(): void {
    peerSwitcher.openAddDialog({ navigateOnSuccess: options.standalone.value });
  }

  function selectLocalSelf(): void {
    peerSwitcher.select(undefined);
  }

  function setPeerLiveStatus(targetId: string, status: DeviceLiveStatus): void {
    peerSwitcher.setLiveStatus(targetId, status);
  }

  async function probeSinglePeer(targetId: string, signal?: AbortSignal): Promise<void> {
    const updated = await peerSwitcher.probeTargetStatus(targetId, signal);
    if (updated && !signal?.aborted) {
      targets.value = targets.value.map((item) =>
        item.targetId === updated.targetId ? updated : item,
      );
    }
  }

  function probeAllPeers(): void {
    probeController?.abort();
    if (!options.enabled.value || targets.value.length === 0) {
      return;
    }
    const controller = new AbortController();
    probeController = controller;
    const snapshot = [...targets.value];
    for (const peer of snapshot) {
      void probeSinglePeer(peer.targetId, controller.signal);
    }
  }

  async function switchDevice(device: UnifiedDeviceRow): Promise<void> {
    const peer = device.peer;
    if (!peer || switchingDeviceId.value) {
      return;
    }
    switchingDeviceId.value = device.id;
    actionError.value = null;
    const { signal } = switchController;
    try {
      const { state, target } = await checkPeerAccess(peer.targetId, signal);
      if (signal.aborted) {
        return;
      }
      if (state === "offline") {
        setPeerLiveStatus(peer.targetId, "offline");
        toasts.error(buildUnreachableToastMessage(device.label));
        return;
      }
      setPeerLiveStatus(peer.targetId, "online");
      if (state === "authorized") {
        peerSwitcher.select(target);
      } else {
        peerSwitcher.openPairing(target, false, { navigateOnSuccess: true });
      }
    } catch (caught) {
      if (!signal.aborted) {
        setPeerLiveStatus(peer.targetId, "offline");
        const message = describePeerSwitchError(caught, device.label);
        actionError.value = translateMessage(message);
        toasts.error(message);
      }
    } finally {
      if (switchingDeviceId.value === device.id) {
        switchingDeviceId.value = null;
      }
    }
  }

  async function refreshDevice(
    device: UnifiedDeviceRow,
    returnTarget?: RouteLocationRaw | null,
  ): Promise<void> {
    if (refreshingDeviceId.value || switchingDeviceId.value) {
      return;
    }
    actionError.value = null;

    if (device.source === "local-self") {
      if (!options.standalone.value || !device.isCurrent || activePeer.value) {
        return;
      }
      refreshingDeviceId.value = device.id;
      try {
        triggerServiceWorkerUpdate();
        const assetsChanged = await checkEntryAssetsChanged("/", {
          signal: switchController.signal,
        });
        if (switchController.signal.aborted) {
          return;
        }
        const targetRoute = returnTarget ?? { name: "room" };
        if (assetsChanged && typeof window !== "undefined") {
          window.location.assign(router.resolve(targetRoute).href);
          return;
        }
        resetInstanceStores();
        await router.push(targetRoute);
      } finally {
        if (refreshingDeviceId.value === device.id) {
          refreshingDeviceId.value = null;
        }
      }
      return;
    }

    const peer = device.peer;
    if (!peer) {
      return;
    }

    if (!device.isCurrent) {
      await probeSinglePeer(peer.targetId, switchController.signal);
      peerSwitcher.notifyPeersChanged();
      return;
    }

    refreshingDeviceId.value = device.id;
    const { signal } = switchController;
    try {
      const { state, target } = await checkPeerAccess(peer.targetId, signal);
      if (signal.aborted) {
        return;
      }
      if (state === "offline") {
        setPeerLiveStatus(peer.targetId, "offline");
        const message = buildUnreachableToastMessage(device.label);
        actionError.value = translateMessage(message);
        toasts.error(message);
        return;
      }
      setPeerLiveStatus(peer.targetId, "online");
      targets.value = targets.value.map((item) =>
        item.targetId === target.targetId ? target : item,
      );
      peerSwitcher.targets.value = peerSwitcher.targets.value.map((item) =>
        item.targetId === target.targetId ? target : item,
      );
      syncActiveDesktopPeer(target);
      peerSwitcher.notifyPeersChanged();
      if (state !== "authorized") {
        peerSwitcher.openPairing(target, false, { navigateOnSuccess: true });
        return;
      }
      resetInstanceStores();
      await router.push(returnTarget ?? { name: "room" });
    } catch (caught) {
      if (!signal.aborted) {
        setPeerLiveStatus(peer.targetId, "offline");
        const message = describePeerSwitchError(caught, device.label);
        actionError.value = translateMessage(message);
        toasts.error(message);
      }
    } finally {
      if (refreshingDeviceId.value === device.id) {
        refreshingDeviceId.value = null;
      }
    }
  }

  async function renameDevice(device: UnifiedDeviceRow, nextLabel: string): Promise<void> {
    if (!device.peer) {
      return;
    }
    const updated = await renamePeer(device.peer.targetId, nextLabel);
    const targetServerDeviceId = updated.serverDeviceId.trim();
    targets.value = targets.value.map((item) => {
      if (item.targetId === updated.targetId) {
        return updated;
      }
      if (targetServerDeviceId && item.serverDeviceId.trim() === targetServerDeviceId) {
        return { ...item, label: updated.label };
      }
      return item;
    });
    const updatedActive = targets.value.find(
      (item) => item.targetId === activePeer.value?.targetId,
    );
    if (updatedActive) {
      syncActiveDesktopPeer(updatedActive);
    }
    peerSwitcher.notifyPeersChanged();
  }

  async function removeDevice(device: UnifiedDeviceRow): Promise<void> {
    if (!device.peer) {
      return;
    }
    const targetId = device.peer.targetId;
    await deletePeer(targetId, { scope: "endpoint" });
    removeDeviceCacheStorage({ kind: "peer", id: targetId });
    targets.value = targets.value.filter((item) => item.targetId !== targetId);
    peerSwitcher.pruneLiveStatuses(targets.value.map((item) => item.targetId));
    peerSwitcher.notifyPeersChanged();
  }

  watch(
    [options.enabled, () => peerSwitcher.peersRevision.value],
    () => {
      void loadPeers();
    },
    { immediate: true },
  );

  onScopeDispose(() => {
    activeRequest?.abort();
    probeController?.abort();
    switchController.abort();
  });

  return {
    rows,
    loading,
    loadError,
    switchingDeviceId,
    refreshingDeviceId,
    actionError,
    loadPeers,
    openAddDialog,
    selectLocalSelf,
    switchDevice,
    refreshDevice,
    renameDevice,
    removeDevice,
  };
}
