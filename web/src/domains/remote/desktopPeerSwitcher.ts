import { inject, provide, ref, watch, type InjectionKey, type Ref } from "vue";
import { listPeerDirectory, type RemotePeerTargetView } from "@/services/remotePeersApi";

export interface DesktopPeerNavigationOptions {
  navigateOnSuccess?: boolean;
}

interface DesktopPeerSwitcherState {
  available: Ref<boolean>;
  localLabel: Ref<string>;
  targets: Ref<RemotePeerTargetView[]>;
  peersRevision: Ref<number>;
  managing: Ref<boolean>;
  addNavigateOnSuccess: Ref<boolean>;
  removing: Ref<RemotePeerTargetView | undefined>;
  pairing: Ref<RemotePeerTargetView | undefined>;
  pairingAutoStart: Ref<boolean>;
  pairingNavigateOnSuccess: Ref<boolean>;
  notifyPeersChanged: () => void;
  openAddDialog: (options?: DesktopPeerNavigationOptions) => void;
  openPairing: (
    target: RemotePeerTargetView,
    autoStart?: boolean,
    options?: DesktopPeerNavigationOptions,
  ) => void;
  closePairing: () => void;
  select: (target?: RemotePeerTargetView) => void;
}

const key: InjectionKey<DesktopPeerSwitcherState> = Symbol("desktop peer switcher");

export function provideDesktopPeerSwitcher(
  enabled: Readonly<Ref<boolean>>,
  desktopShell: Readonly<Ref<boolean>>,
  switchTarget: DesktopPeerSwitcherState["select"],
) {
  const available = ref(false);
  const localLabel = ref("");
  const targets = ref<RemotePeerTargetView[]>([]);
  const peersRevision = ref(0);
  const managing = ref(false);
  const addNavigateOnSuccess = ref(true);
  const removing = ref<RemotePeerTargetView>();
  const pairing = ref<RemotePeerTargetView>();
  const pairingAutoStart = ref(false);
  const pairingNavigateOnSuccess = ref(true);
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
        return;
      }
      const controller = new AbortController();
      onCleanup(() => controller.abort());
      try {
        const directory = await listPeerDirectory(controller.signal);
        if (!controller.signal.aborted) {
          localLabel.value = directory.localLabel;
          targets.value = directory.targets;
          available.value = true;
        }
      } catch {
        if (!controller.signal.aborted && !desktop) {
          localLabel.value = "";
          targets.value = [];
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
      }
    } catch {
      return;
    }
  });
  const state: DesktopPeerSwitcherState = {
    available,
    localLabel,
    targets,
    peersRevision,
    managing,
    addNavigateOnSuccess,
    removing,
    pairing,
    pairingAutoStart,
    pairingNavigateOnSuccess,
    notifyPeersChanged,
    openAddDialog(options) {
      removing.value = undefined;
      pairing.value = undefined;
      pairingAutoStart.value = false;
      pairingNavigateOnSuccess.value = true;
      addNavigateOnSuccess.value = options?.navigateOnSuccess ?? true;
      managing.value = true;
    },
    openPairing(target, autoStart = false, options) {
      managing.value = false;
      removing.value = undefined;
      pairing.value = target;
      pairingAutoStart.value = autoStart;
      pairingNavigateOnSuccess.value = options?.navigateOnSuccess ?? true;
      notifyPeersChanged();
    },
    closePairing() {
      pairing.value = undefined;
      pairingAutoStart.value = false;
      pairingNavigateOnSuccess.value = true;
      notifyPeersChanged();
    },
    select(target) {
      managing.value = false;
      addNavigateOnSuccess.value = true;
      removing.value = undefined;
      pairing.value = undefined;
      pairingAutoStart.value = false;
      pairingNavigateOnSuccess.value = true;
      notifyPeersChanged();
      switchTarget(target);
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
