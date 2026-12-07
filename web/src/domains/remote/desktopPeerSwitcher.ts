import { inject, provide, ref, watch, type InjectionKey, type Ref } from "vue";
import { listPeers, type RemotePeerTargetView } from "@/services/remotePeersApi";

interface DesktopPeerSwitcherState {
  available: Ref<boolean>;
  managing: Ref<boolean>;
  pairing: Ref<RemotePeerTargetView | undefined>;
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
  const pairing = ref<RemotePeerTargetView>();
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
    pairing,
    select(target) {
      managing.value = false;
      pairing.value = undefined;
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
