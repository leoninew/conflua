import { inject, provide, ref, watch, type InjectionKey, type Ref } from "vue";
import { listPeerDirectory, type RemotePeerTargetView } from "@/services/remotePeersApi";

interface DesktopPeerSwitcherState {
  available: Ref<boolean>;
  localLabel: Ref<string>;
  peersRevision: Ref<number>;
  managing: Ref<boolean>;
  removing: Ref<RemotePeerTargetView | undefined>;
  pairing: Ref<RemotePeerTargetView | undefined>;
  pairingAutoStart: Ref<boolean>;
  notifyPeersChanged: () => void;
  openPairing: (target: RemotePeerTargetView, autoStart?: boolean) => void;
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
  const peersRevision = ref(0);
  const managing = ref(false);
  const removing = ref<RemotePeerTargetView>();
  const pairing = ref<RemotePeerTargetView>();
  const pairingAutoStart = ref(false);
  function notifyPeersChanged() {
    peersRevision.value += 1;
  }
  watch(
    [enabled, desktopShell],
    async ([local, desktop], _, onCleanup) => {
      available.value = local && desktop;
      if (!local) {
        localLabel.value = "";
        return;
      }
      const controller = new AbortController();
      onCleanup(() => controller.abort());
      try {
        const directory = await listPeerDirectory(controller.signal);
        if (!controller.signal.aborted) {
          localLabel.value = directory.localLabel;
          available.value = true;
        }
      } catch {
        if (!controller.signal.aborted && !desktop) {
          localLabel.value = "";
        }
        return;
      }
    },
    { immediate: true },
  );
  const state: DesktopPeerSwitcherState = {
    available,
    localLabel,
    peersRevision,
    managing,
    removing,
    pairing,
    pairingAutoStart,
    notifyPeersChanged,
    openPairing(target, autoStart = false) {
      managing.value = false;
      removing.value = undefined;
      pairing.value = target;
      pairingAutoStart.value = autoStart;
      notifyPeersChanged();
    },
    closePairing() {
      pairing.value = undefined;
      pairingAutoStart.value = false;
      notifyPeersChanged();
    },
    select(target) {
      managing.value = false;
      removing.value = undefined;
      pairing.value = undefined;
      pairingAutoStart.value = false;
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
