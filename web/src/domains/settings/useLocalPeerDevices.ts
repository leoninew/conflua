import { computed, onScopeDispose, ref, watch, type ComputedRef, type Ref } from "vue";
import { useI18n } from "vue-i18n";

import { useDesktopPeerSwitcher } from "@/domains/remote/desktopPeerSwitcher";
import { formatEndpointTitle, type UnifiedDeviceRow } from "@/domains/settings/unifiedDeviceTypes";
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
import { useToastsStore } from "@/stores/toasts";

export function useLocalPeerDevices(options: {
  enabled: ComputedRef<boolean>;
  standalone: Ref<boolean>;
}) {
  const { t } = useI18n();
  const peerSwitcher = useDesktopPeerSwitcher();
  const toasts = useToastsStore();

  const targets = ref<RemotePeerTargetView[]>([]);
  const loading = ref(false);
  const loadError = ref<MessageDescriptor | null>(null);
  const switchingDeviceId = ref<string | null>(null);
  const actionError = ref<string | null>(null);

  let activeRequest: AbortController | undefined;
  const switchController = new AbortController();

  const rows = computed<UnifiedDeviceRow[]>(() => {
    const peerRows: UnifiedDeviceRow[] = targets.value.map((endpoint) => {
      const isCurrent = endpoint.targetId === activePeer.value?.targetId;
      const address = formatEndpointTitle(endpoint.baseUrl, endpoint.mode, endpoint.instanceId);
      return {
        id: endpoint.targetId,
        label: endpoint.label,
        icon: "monitor-cloud",
        isLocalSelf: false,
        channels: [
          {
            id: endpoint.targetId,
            mode: endpoint.mode,
            title: address,
            active: isCurrent,
            authorized: endpoint.status === "authorized",
            peer: endpoint,
          },
        ],
        address,
        isCurrent,
        canSwitch: !isCurrent,
        canRefresh: false,
        canRename: true,
        canRemove: true,
        removeDisabled: isCurrent,
        statusBadge: endpoint.status,
        source: "local-peer",
        peer: endpoint,
        instanceId: endpoint.instanceId || undefined,
      };
    });
    if (!options.standalone.value) {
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
      canRefresh: false,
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
        peerSwitcher.localLabel.value = directory.localLabel;
        const active = directory.targets.find(
          (item) => item.targetId === activePeer.value?.targetId,
        );
        if (active) {
          syncActiveDesktopPeer(active);
        }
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
    peerSwitcher.managing.value = true;
  }

  function selectLocalSelf(): void {
    peerSwitcher.select(undefined);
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
        toasts.error({ key: "remote.offlineNotice", params: { instanceId: device.label } });
        return;
      }
      if (state === "authorized") {
        peerSwitcher.select(target);
      } else {
        peerSwitcher.openPairing(target, false);
      }
    } catch (caught) {
      if (!signal.aborted) {
        const described = describeApiError(caught, "peers.failed");
        actionError.value = translateMessage(described);
        toasts.error(described);
      }
    } finally {
      if (switchingDeviceId.value === device.id) {
        switchingDeviceId.value = null;
      }
    }
  }

  async function renameDevice(device: UnifiedDeviceRow, nextLabel: string): Promise<void> {
    if (!device.peer) {
      return;
    }
    const updated = await renamePeer(device.peer.targetId, nextLabel);
    const targetInstanceId = updated.instanceId.trim();
    targets.value = targets.value.map((item) => {
      if (item.targetId === updated.targetId) {
        return updated;
      }
      if (targetInstanceId && item.instanceId.trim() === targetInstanceId) {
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
    switchController.abort();
  });

  return {
    rows,
    loading,
    loadError,
    switchingDeviceId,
    actionError,
    loadPeers,
    openAddDialog,
    selectLocalSelf,
    switchDevice,
    renameDevice,
    removeDevice,
  };
}
