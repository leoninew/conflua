import { afterEach, describe, expect, it, vi } from "vitest";
import { createRenderer, h, nextTick, ref, type Ref } from "vue";
import {
  provideDesktopPeerSwitcher,
  useDesktopPeerSwitcher,
} from "@/domains/remote/desktopPeerSwitcher";
import { apiClient } from "@/services/api";
import { desktopPeer } from "../../fixtures/desktopPeer";

const noopNode = () => ({});
const { createApp } = createRenderer({
  patchProp: () => {},
  insert: () => {},
  remove: () => {},
  createElement: noopNode,
  createText: noopNode,
  createComment: noopNode,
  setText: () => {},
  setElementText: () => {},
  parentNode: () => null,
  nextSibling: () => null,
});

function mountSwitcherHost(enabled: Ref<boolean>, desktopShell: Ref<boolean>) {
  let state!: ReturnType<typeof useDesktopPeerSwitcher>;
  const child = {
    setup() {
      state = useDesktopPeerSwitcher();
      return () => null;
    },
  };
  const app = createApp({
    setup() {
      provideDesktopPeerSwitcher(enabled, desktopShell, vi.fn());
      return () => h(child);
    },
  });
  app.mount({});
  return { state, unmount: () => app.unmount() };
}

function flushPromises() {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

describe("provideDesktopPeerSwitcher", () => {
  afterEach(() => vi.restoreAllMocks());

  it("loads the local host label in desktop shell and clears it when local mode disables", async () => {
    const view = desktopPeer();
    const get = vi
      .spyOn(apiClient, "get")
      .mockResolvedValue({ data: { targets: [view], localLabel: "WORK-PC" } });
    const enabled = ref(true);
    const desktopShell = ref(true);
    const { state, unmount } = mountSwitcherHost(enabled, desktopShell);

    expect(state.available.value).toBe(true);
    await flushPromises();
    expect(get).toHaveBeenCalledWith("/local/remote-peers", expect.any(Object));
    expect(state.localLabel.value).toBe("WORK-PC");
    expect(state.targets.value).toEqual([view]);

    enabled.value = false;
    await nextTick();
    expect(state.available.value).toBe(false);
    expect(state.localLabel.value).toBe("");
    expect(state.targets.value).toEqual([]);
    unmount();
  });

  it("refreshes cached peer targets when notifyPeersChanged is called", async () => {
    const initial = desktopPeer({ targetId: "peer-1", label: "Office Mac" });
    const updated = desktopPeer({ targetId: "peer-2", label: "Home PC" });
    const get = vi
      .spyOn(apiClient, "get")
      .mockResolvedValueOnce({ data: { targets: [initial], localLabel: "WORK-PC" } })
      .mockResolvedValueOnce({ data: { targets: [initial, updated], localLabel: "WORK-PC-2" } });
    const enabled = ref(true);
    const desktopShell = ref(false);
    const { state, unmount } = mountSwitcherHost(enabled, desktopShell);

    await flushPromises();
    expect(state.available.value).toBe(true);
    expect(state.targets.value).toEqual([initial]);

    state.notifyPeersChanged();
    await nextTick();
    expect(state.available.value).toBe(true);
    await flushPromises();

    expect(get).toHaveBeenCalledTimes(2);
    expect(state.localLabel.value).toBe("WORK-PC-2");
    expect(state.targets.value).toEqual([initial, updated]);
    unmount();
  });

  it("enables the switcher in a local browser only when /local/remote-peers responds", async () => {
    const get = vi
      .spyOn(apiClient, "get")
      .mockResolvedValueOnce({ data: { targets: [], localLabel: "BROWSER-HOST" } });
    const enabled = ref(true);
    const desktopShell = ref(false);
    const { state, unmount } = mountSwitcherHost(enabled, desktopShell);

    expect(state.available.value).toBe(false);
    await flushPromises();
    expect(get).toHaveBeenCalledOnce();
    expect(state.available.value).toBe(true);
    expect(state.localLabel.value).toBe("BROWSER-HOST");
    unmount();
  });

  it("tracks navigateOnSuccess across openAddDialog, openPairing, closePairing, and select", async () => {
    const view = desktopPeer({ targetId: "draft-1", status: "unpaired", hasGrant: false });
    vi.spyOn(apiClient, "get").mockResolvedValue({ data: { targets: [], localLabel: "HOST" } });
    const enabled = ref(true);
    const desktopShell = ref(true);
    const { state, unmount } = mountSwitcherHost(enabled, desktopShell);
    await flushPromises();

    state.openAddDialog({ navigateOnSuccess: false });
    expect(state.managing.value).toBe(true);
    expect(state.addNavigateOnSuccess.value).toBe(false);

    state.openPairing(view, true, { navigateOnSuccess: state.addNavigateOnSuccess.value });
    expect(state.managing.value).toBe(false);
    expect(state.pairing.value).toEqual(view);
    expect(state.pairingAutoStart.value).toBe(true);
    expect(state.pairingNavigateOnSuccess.value).toBe(false);

    state.closePairing();
    expect(state.pairing.value).toBeUndefined();
    expect(state.pairingAutoStart.value).toBe(false);
    expect(state.pairingNavigateOnSuccess.value).toBe(true);

    state.openAddDialog();
    expect(state.managing.value).toBe(true);
    expect(state.addNavigateOnSuccess.value).toBe(true);

    state.select(view);
    expect(state.managing.value).toBe(false);
    expect(state.addNavigateOnSuccess.value).toBe(true);
    expect(state.pairingNavigateOnSuccess.value).toBe(true);
    unmount();
  });

  it("toggles localAddressesOpen mutually exclusively with add, pairing, select, and local disable", async () => {
    const view = desktopPeer({ targetId: "peer-1", label: "Studio" });
    vi.spyOn(apiClient, "get").mockResolvedValue({ data: { targets: [view], localLabel: "HOST" } });
    const enabled = ref(true);
    const desktopShell = ref(true);
    const { state, unmount } = mountSwitcherHost(enabled, desktopShell);
    await flushPromises();

    expect(state.localAddressesOpen.value).toBe(false);

    state.openAddDialog({ navigateOnSuccess: false });
    state.openLocalAddresses();
    expect(state.localAddressesOpen.value).toBe(true);
    expect(state.managing.value).toBe(false);
    expect(state.pairing.value).toBeUndefined();

    state.openAddDialog();
    expect(state.localAddressesOpen.value).toBe(false);
    expect(state.managing.value).toBe(true);

    state.openLocalAddresses();
    state.openPairing(view, true);
    expect(state.localAddressesOpen.value).toBe(false);
    expect(state.pairing.value).toEqual(view);

    state.openLocalAddresses();
    expect(state.localAddressesOpen.value).toBe(true);
    expect(state.pairing.value).toBeUndefined();

    state.select(view);
    expect(state.localAddressesOpen.value).toBe(false);

    state.openLocalAddresses();
    state.closeLocalAddresses();
    expect(state.localAddressesOpen.value).toBe(false);

    state.openLocalAddresses();
    enabled.value = false;
    await nextTick();
    expect(state.localAddressesOpen.value).toBe(false);
    unmount();
  });

  it("probes shared peer liveStatuses, restores prior status on abort, and prunes removed targets", async () => {
    const peerA = desktopPeer({ targetId: "peer-a", label: "Office PC" });
    const peerB = desktopPeer({ targetId: "peer-b", label: "Home PC" });
    const get = vi
      .spyOn(apiClient, "get")
      .mockResolvedValueOnce({ data: { targets: [peerA, peerB], localLabel: "HOST" } })
      .mockResolvedValueOnce({ data: { state: "authorized", target: peerA } })
      .mockResolvedValueOnce({ data: { state: "offline", target: peerB } });

    const enabled = ref(true);
    const desktopShell = ref(true);
    const { state, unmount } = mountSwitcherHost(enabled, desktopShell);
    await flushPromises();

    await state.probeTargetStatus("peer-a");
    expect(state.liveStatuses.value["peer-a"]).toBe("online");

    await state.probeTargetStatus("peer-b");
    expect(state.liveStatuses.value["peer-b"]).toBe("offline");

    // Aborted re-probe restores the previous known status instead of getting stuck in "checking".
    const abortController = new AbortController();
    get.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          abortController.signal.addEventListener("abort", () => {
            resolve({ data: { state: "offline", target: peerA } });
          });
        }),
    );
    const inflight = state.probeTargetStatus("peer-a", abortController.signal);
    expect(state.liveStatuses.value["peer-a"]).toBe("checking");
    abortController.abort();
    await inflight;
    expect(state.liveStatuses.value["peer-a"]).toBe("online");

    // Pruning removes stale peer statuses; disabling clears all liveStatuses.
    state.pruneLiveStatuses(["peer-a"]);
    expect(state.liveStatuses.value).toEqual({ "peer-a": "online" });

    enabled.value = false;
    await nextTick();
    expect(state.liveStatuses.value).toEqual({});
    unmount();
  });
});
