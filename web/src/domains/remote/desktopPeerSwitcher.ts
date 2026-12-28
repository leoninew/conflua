import { computed, inject, provide, ref, watch, type InjectionKey, type Ref } from "vue";
import type { DeviceLiveStatus } from "@/domains/settings/unifiedDeviceTypes";
import {
  activePeer,
  readCurrentPeerFromStorage,
  selectDesktopPeer,
  syncActiveDesktopPeer,
  writeCurrentPeerToStorage,
} from "@/services/remoteContext";
import {
  checkPeerAccess,
  listPeerDirectory,
  type RemotePeerTargetView,
} from "@/services/remotePeersApi";

export interface PeerSwitchDestination {
  roomId: string;
  repositoryKey?: string;
}

export interface DesktopPeerNavigationOptions {
  navigateOnSuccess?: boolean;
  roomId?: string;
  repositoryKey?: string;
}

export interface ProbeTargetStatusOptions {
  keepOfflineWhileChecking?: boolean;
}

export interface DesktopPeerSwitcherState {
  available: Ref<boolean>;
  restoring: Readonly<Ref<boolean>>;
  localLabel: Ref<string>;
  targets: Ref<RemotePeerTargetView[]>;
  liveStatuses: Ref<Record<string, DeviceLiveStatus>>;
  peersRevision: Ref<number>;
  managing: Ref<boolean>;
  localAddressesOpen: Ref<boolean>;
  addNavigateOnSuccess: Ref<boolean>;
  pairing: Ref<RemotePeerTargetView | undefined>;
  pairingAutoStart: Ref<boolean>;
  pairingNavigateOnSuccess: Ref<boolean>;
  pairingDestination: Ref<PeerSwitchDestination | undefined>;
  setLiveStatus: (targetId: string, status: DeviceLiveStatus) => void;
  pruneLiveStatuses: (validTargetIds: Iterable<string>) => void;
  probeTargetStatus: (
    targetId: string,
    signal?: AbortSignal,
    options?: ProbeTargetStatusOptions,
  ) => Promise<RemotePeerTargetView | null>;
  notifyPeersChanged: () => void;
  openAddDialog: (options?: DesktopPeerNavigationOptions) => void;
  openLocalAddresses: () => void;
  closeLocalAddresses: () => void;
  openPairing: (
    target: RemotePeerTargetView,
    autoStart?: boolean,
    options?: DesktopPeerNavigationOptions,
  ) => void;
  closePairing: () => void;
  select: (target?: RemotePeerTargetView, destination?: PeerSwitchDestination) => void;
}

const key: InjectionKey<DesktopPeerSwitcherState> = Symbol.for("conflua:desktop-peer-switcher");

export function provideDesktopPeerSwitcher(
  enabled: Readonly<Ref<boolean>>,
  desktopShell: Readonly<Ref<boolean>>,
  switchTarget: DesktopPeerSwitcherState["select"],
) {
  const available = ref(false);
  const pendingRestoreTargetId = ref<string | undefined>(
    activePeer.value ? undefined : readCurrentPeerFromStorage(),
  );
  const restoring = computed(() => enabled.value && Boolean(pendingRestoreTargetId.value));
  const localLabel = ref("");
  const targets = ref<RemotePeerTargetView[]>([]);
  const liveStatuses = ref<Record<string, DeviceLiveStatus>>({});
  const peersRevision = ref(0);
  const managing = ref(false);
  const localAddressesOpen = ref(false);
  const addNavigateOnSuccess = ref(true);
  const pairing = ref<RemotePeerTargetView>();
  const pairingAutoStart = ref(false);
  const pairingNavigateOnSuccess = ref(true);
  const pairingDestination = ref<PeerSwitchDestination>();
  function setLiveStatus(targetId: string, status: DeviceLiveStatus) {
    liveStatuses.value = {
      ...liveStatuses.value,
      [targetId]: status,
    };
  }
  function restoreIfStillChecking(targetId: string, previous: DeviceLiveStatus | undefined) {
    if (liveStatuses.value[targetId] !== "checking") {
      return;
    }
    if (previous && previous !== "checking") {
      setLiveStatus(targetId, previous);
      return;
    }
    const next = { ...liveStatuses.value };
    delete next[targetId];
    liveStatuses.value = next;
  }
  function pruneLiveStatuses(validTargetIds: Iterable<string>) {
    const valid = new Set(validTargetIds);
    const current = liveStatuses.value;
    const keys = Object.keys(current);
    if (keys.every((id) => valid.has(id))) {
      return;
    }
    const next: Record<string, DeviceLiveStatus> = {};
    for (const id of keys) {
      if (valid.has(id)) {
        next[id] = current[id];
      }
    }
    liveStatuses.value = next;
  }
  async function probeTargetStatus(
    targetId: string,
    signal?: AbortSignal,
    options?: ProbeTargetStatusOptions,
  ): Promise<RemotePeerTargetView | null> {
    const previous = liveStatuses.value[targetId];
    const keepOffline = options?.keepOfflineWhileChecking && previous === "offline";
    if (!keepOffline) {
      setLiveStatus(targetId, "checking");
    }
    try {
      const { state: accessState, target } = await checkPeerAccess(targetId, signal);
      if (signal?.aborted) {
        restoreIfStillChecking(targetId, previous);
        return null;
      }
      targets.value = targets.value.map((item) =>
        item.targetId === target.targetId ? target : item,
      );
      if (target.targetId === activePeer.value?.targetId) {
        syncActiveDesktopPeer(target);
      }
      setLiveStatus(targetId, accessState === "offline" ? "offline" : "online");
      return target;
    } catch {
      if (signal?.aborted) {
        restoreIfStillChecking(targetId, previous);
        return null;
      }
      setLiveStatus(targetId, "offline");
      return null;
    }
  }
  function notifyPeersChanged() {
    peersRevision.value += 1;
  }
  watch(
    [enabled, desktopShell],
    async ([local, desktop], _, onCleanup) => {
      available.value = local && desktop;
      if (!local) {
        localLabel.value = "";
        targets.value = [];
        liveStatuses.value = {};
        localAddressesOpen.value = false;
        return;
      }
      const controller = new AbortController();
      onCleanup(() => controller.abort());
      const restoreTargetId = pendingRestoreTargetId.value;
      try {
        const directory = await listPeerDirectory(controller.signal);
        if (!controller.signal.aborted) {
          localLabel.value = directory.localLabel;
          targets.value = directory.targets;
          pruneLiveStatuses(directory.targets.map((item) => item.targetId));
          available.value = true;
          if (restoreTargetId && pendingRestoreTargetId.value === restoreTargetId) {
            if (!activePeer.value) {
              const matched = directory.targets.find(
                (item) => item.targetId === restoreTargetId && item.status === "authorized",
              );
              if (matched) {
                selectDesktopPeer(matched);
              } else {
                writeCurrentPeerToStorage(undefined);
              }
            }
            pendingRestoreTargetId.value = undefined;
          }
        }
      } catch {
        if (!controller.signal.aborted) {
          if (restoreTargetId && pendingRestoreTargetId.value === restoreTargetId) {
            writeCurrentPeerToStorage(undefined);
            pendingRestoreTargetId.value = undefined;
          }
          if (!desktop) {
            localLabel.value = "";
            targets.value = [];
            liveStatuses.value = {};
          }
        }
        return;
      }
    },
    { immediate: true },
  );
  watch(peersRevision, async (_, __, onCleanup) => {
    if (!enabled.value) {
      return;
    }
    const controller = new AbortController();
    onCleanup(() => controller.abort());
    try {
      const directory = await listPeerDirectory(controller.signal);
      if (!controller.signal.aborted) {
        localLabel.value = directory.localLabel;
        targets.value = directory.targets;
        pruneLiveStatuses(directory.targets.map((item) => item.targetId));
      }
    } catch {
      return;
    }
  });
  const state: DesktopPeerSwitcherState = {
    available,
    restoring,
    localLabel,
    targets,
    liveStatuses,
    peersRevision,
    managing,
    localAddressesOpen,
    addNavigateOnSuccess,
    pairing,
    pairingAutoStart,
    pairingNavigateOnSuccess,
    pairingDestination,
    setLiveStatus,
    pruneLiveStatuses,
    probeTargetStatus,
    notifyPeersChanged,
    openAddDialog(options) {
      localAddressesOpen.value = false;
      pairing.value = undefined;
      pairingAutoStart.value = false;
      pairingNavigateOnSuccess.value = true;
      pairingDestination.value = undefined;
      addNavigateOnSuccess.value = options?.navigateOnSuccess ?? true;
      managing.value = true;
    },
    openLocalAddresses() {
      managing.value = false;
      addNavigateOnSuccess.value = true;
      pairing.value = undefined;
      pairingAutoStart.value = false;
      pairingNavigateOnSuccess.value = true;
      pairingDestination.value = undefined;
      localAddressesOpen.value = true;
    },
    closeLocalAddresses() {
      localAddressesOpen.value = false;
    },
    openPairing(target, autoStart = false, options) {
      managing.value = false;
      localAddressesOpen.value = false;
      pairing.value = target;
      pairingAutoStart.value = autoStart;
      pairingNavigateOnSuccess.value = options?.navigateOnSuccess ?? true;
      const roomId = options?.roomId?.trim();
      const repositoryKey = options?.repositoryKey?.trim();
      pairingDestination.value = roomId
        ? { roomId, ...(repositoryKey ? { repositoryKey } : {}) }
        : undefined;
      notifyPeersChanged();
    },
    closePairing() {
      pairing.value = undefined;
      pairingAutoStart.value = false;
      pairingNavigateOnSuccess.value = true;
      pairingDestination.value = undefined;
      notifyPeersChanged();
    },
    select(target, destination) {
      pendingRestoreTargetId.value = undefined;
      managing.value = false;
      localAddressesOpen.value = false;
      addNavigateOnSuccess.value = true;
      pairing.value = undefined;
      pairingAutoStart.value = false;
      pairingNavigateOnSuccess.value = true;
      pairingDestination.value = undefined;
      notifyPeersChanged();
      if (destination) {
        switchTarget(target, destination);
      } else {
        switchTarget(target);
      }
    },
  };
  provide(key, state);
  return state;
}

export function useOptionalDesktopPeerSwitcher() {
  return inject(key, undefined);
}

export function useDesktopPeerSwitcher() {
  const state = inject(key);
  if (!state) {
    throw new Error("Missing desktop peer switcher provider");
  }
  return state;
}
