import { inject, provide, ref, watch, type InjectionKey, type Ref } from "vue";
import { listPeers, type RemotePeerTargetView } from "@/services/remotePeersApi";

interface DesktopPeerSwitcherState {
  available: Ref<boolean>;
  managing: Ref<boolean>;
  removing: Ref<RemotePeerTargetView | undefined>;
  pairing: Ref<RemotePeerTargetView | undefined>;
  pairingAutoStart: Ref<boolean>;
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
  const managing = ref(false);
  const removing = ref<RemotePeerTargetView>();
  const pairing = ref<RemotePeerTargetView>();
  const pairingAutoStart = ref(false);
  watch(
    [enabled, desktopShell],
    async ([local, desktop], _, onCleanup) => {
      available.value = local && desktop;
      if (!local || desktop) {
        return;
      }
      const controller = new AbortController();
      onCleanup(() => controller.abort());
      try {
        await listPeers(controller.signal);
        if (!controller.signal.aborted) {
          available.value = true;
        }
      } catch {
        return;
      }
    },
    { immediate: true },
  );
  provide(key, {
    available,
    managing,
    removing,
    pairing,
    pairingAutoStart,
    openPairing(target, autoStart = false) {
      managing.value = false;
      removing.value = undefined;
      pairing.value = target;
      pairingAutoStart.value = autoStart;
    },
    closePairing() {
      pairing.value = undefined;
      pairingAutoStart.value = false;
    },
    select(target) {
      managing.value = false;
      removing.value = undefined;
      pairing.value = undefined;
      pairingAutoStart.value = false;
      switchTarget(target);
    },
  });
}

export function useDesktopPeerSwitcher() {
  const state = inject(key);
  if (!state) {
    throw new Error("Missing desktop peer switcher provider");
  }
  return state;
}
