import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createRenderer, effectScope, h, ref } from "vue";

import type { ValidDeviceAddress } from "@/domains/remote/DeviceAddressDialog.vue";
import { ApiClientError } from "@/services/api";
import { resetRemoteContextForTest, selectDesktopPeer } from "@/services/remoteContext";
import { useToastsStore } from "@/stores/toasts";
import { desktopPeer } from "../../fixtures/desktopPeer";

const preparePeerMock = vi.fn();
const deletePeerMock = vi.fn();
const requestPeerPairingMock = vi.fn();
const pollPeerPairingMock = vi.fn();
const claimPeerPairingMock = vi.fn();
const listPeerDirectoryMock = vi.fn();

vi.mock("@/services/remotePeersApi", async () => {
  const actual = await vi.importActual<Record<string, unknown>>("@/services/remotePeersApi");
  return {
    ...actual,
    preparePeer: (...args: unknown[]) => preparePeerMock(...args),
    deletePeer: (...args: unknown[]) => deletePeerMock(...args),
    requestPeerPairing: (...args: unknown[]) => requestPeerPairingMock(...args),
    pollPeerPairing: (...args: unknown[]) => pollPeerPairingMock(...args),
    claimPeerPairing: (...args: unknown[]) => claimPeerPairingMock(...args),
    listPeerDirectory: (...args: unknown[]) => listPeerDirectoryMock(...args),
  };
});

import {
  useDesktopPeerAddController,
  useDesktopPeerModalsController,
  useDesktopPeerPairingController,
} from "@/domains/remote/desktopPeerModals";
import { provideDesktopPeerSwitcher } from "@/domains/remote/desktopPeerSwitcher";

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

function flushPromises() {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

const sampleLanAddress: ValidDeviceAddress = {
  ok: true,
  mode: "lan",
  origin: "http://192.168.1.50:9082",
  url: "http://192.168.1.50:9082",
};

describe("DesktopPeerDialog, DesktopPeerPairingModal, and DesktopPeerModals controllers", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    resetRemoteContextForTest();
    preparePeerMock.mockReset();
    deletePeerMock.mockReset();
    deletePeerMock.mockResolvedValue(undefined);
    requestPeerPairingMock.mockReset();
    pollPeerPairingMock.mockReset();
    claimPeerPairingMock.mockReset();
    listPeerDirectoryMock.mockReset();
    listPeerDirectoryMock.mockResolvedValue({ targets: [], localLabel: "LOCAL-PC" });
  });

  afterEach(() => {
    resetRemoteContextForTest();
    vi.restoreAllMocks();
  });

  it("keeps add dialog open with inline error when preparePeer fails and emits connected or pair on success", async () => {
    const onConnected = vi.fn();
    const onPair = vi.fn();
    const scope = effectScope();
    try {
      const dialog = scope.run(() => useDesktopPeerAddController({ onConnected, onPair }))!;

      preparePeerMock.mockRejectedValueOnce(
        new ApiClientError("Peer offline", "http_error", { code: "peer_offline", status: 503 }),
      );
      await dialog.save(sampleLanAddress, "Offline Host");
      expect(preparePeerMock).toHaveBeenCalledWith(
        { mode: "lan", baseUrl: "http://192.168.1.50:9082", label: "Offline Host" },
        expect.any(AbortSignal),
      );
      expect(onConnected).not.toHaveBeenCalled();
      expect(onPair).not.toHaveBeenCalled();
      expect(dialog.error.value).toEqual({ key: "errors.peer_offline" });
      expect(dialog.busy.value).toBe(false);

      const authorizedPeer = desktopPeer({ targetId: "peer-1", status: "authorized" });
      preparePeerMock.mockResolvedValueOnce({ state: "authorized", target: authorizedPeer });
      await dialog.save(sampleLanAddress, "Studio");
      expect(dialog.error.value).toBeUndefined();
      expect(onConnected).toHaveBeenCalledWith(authorizedPeer);

      const draftPeer = desktopPeer({
        targetId: "draft-1",
        status: "unpaired",
        hasGrant: false,
      });
      preparePeerMock.mockResolvedValueOnce({ state: "unpaired", target: draftPeer });
      await dialog.save(sampleLanAddress, "Lab");
      expect(onPair).toHaveBeenCalledWith(draftPeer);
    } finally {
      scope.stop();
    }
  });

  it("distinguishes closing an add-device draft from returning to local on a revoked active peer", async () => {
    const activeTarget = desktopPeer({ targetId: "peer-active", label: "Active Host" });
    const draftTarget = desktopPeer({
      targetId: "draft-temp-1",
      label: "New Host",
      status: "unpaired",
      hasGrant: false,
    });
    selectDesktopPeer(activeTarget);

    const onSelect = vi.fn();
    const onClose = vi.fn();
    const scope = effectScope();
    try {
      const draftPairing = scope.run(() =>
        useDesktopPeerPairingController({
          target: ref(draftTarget),
          onSelect,
          onClose,
        }),
      )!;
      expect(draftPairing.isRevokedActivePeer.value).toBe(false);

      draftPairing.leave(draftPairing.isRevokedActivePeer.value);
      await flushPromises();
      expect(onClose).toHaveBeenCalledOnce();
      expect(onSelect).not.toHaveBeenCalled();
      expect(deletePeerMock).toHaveBeenCalledWith("draft-temp-1");

      deletePeerMock.mockClear();
      onSelect.mockClear();
      onClose.mockClear();

      const revokedActive = desktopPeer({
        targetId: "peer-active",
        label: "Active Host",
        status: "revoked",
        hasGrant: false,
      });
      const activePairing = scope.run(() =>
        useDesktopPeerPairingController({
          target: ref(revokedActive),
          onSelect,
          onClose,
        }),
      )!;
      expect(activePairing.isRevokedActivePeer.value).toBe(true);

      activePairing.leave(activePairing.isRevokedActivePeer.value);
      await flushPromises();
      expect(onSelect).toHaveBeenCalledWith(undefined);
      expect(onClose).not.toHaveBeenCalled();
      expect(deletePeerMock).not.toHaveBeenCalled();
    } finally {
      scope.stop();
    }
  });

  it("claims draft pairing into persisted target without calling deletePeer", async () => {
    const draftTarget = desktopPeer({
      targetId: "draft-claim-1",
      label: "Lab PC",
      status: "unpaired",
      hasGrant: false,
    });
    const persistedTarget = desktopPeer({
      targetId: "peer-persisted-1",
      label: "Lab PC",
      status: "authorized",
    });
    requestPeerPairingMock.mockResolvedValueOnce({
      requestId: "req-1",
      serverDeviceId: "lab-pc",
      status: "approved",
      confirmCode: "123456",
      expiresAt: "2099-01-01T00:00:00Z",
    });
    claimPeerPairingMock.mockResolvedValueOnce(persistedTarget);

    const onSelect = vi.fn();
    const onClose = vi.fn();
    const scope = effectScope();
    try {
      const pairing = scope.run(() =>
        useDesktopPeerPairingController({
          target: ref(draftTarget),
          onSelect,
          onClose,
        }),
      )!;
      pairing.start();
      await flushPromises();

      expect(claimPeerPairingMock).toHaveBeenCalledWith(
        "draft-claim-1",
        "req-1",
        expect.any(AbortSignal),
      );
      expect(onSelect).toHaveBeenCalledWith(persistedTarget);
      expect(deletePeerMock).not.toHaveBeenCalled();
    } finally {
      scope.stop();
    }
  });

  it("navigates when opened from chat switcher, but stays on settings page when navigateOnSuccess is false", async () => {
    const switchTarget = vi.fn();
    const toasts = useToastsStore();
    let switcher!: ReturnType<typeof provideDesktopPeerSwitcher>;
    let modals!: ReturnType<typeof useDesktopPeerModalsController>;

    const child = {
      setup() {
        modals = useDesktopPeerModalsController();
        return () => null;
      },
    };
    const app = createApp({
      setup() {
        switcher = provideDesktopPeerSwitcher(ref(true), ref(true), switchTarget);
        return () => h(child);
      },
    });
    app.mount({});
    await flushPromises();

    // 1. Settings entry (navigateOnSuccess=false), already authorized
    const authorizedPeer = desktopPeer({ targetId: "peer-1", label: "Studio" });
    switcher.openAddDialog({ navigateOnSuccess: false });
    const revBefore = switcher.peersRevision.value;
    modals.handleAddConnected(authorizedPeer);

    expect(switchTarget).not.toHaveBeenCalled();
    expect(switcher.managing.value).toBe(false);
    expect(switcher.peersRevision.value).toBeGreaterThan(revBefore);
    expect(toasts.items.at(-1)).toMatchObject({ tone: "success", message: { key: "peers.saved" } });

    // 2. Settings entry (navigateOnSuccess=false), draft -> pair -> claimed
    const draftPeer = desktopPeer({
      targetId: "draft-2",
      label: "Lab PC",
      status: "unpaired",
      hasGrant: false,
    });
    const persistedPeer = desktopPeer({
      targetId: "peer-persisted-2",
      label: "Lab PC",
      status: "authorized",
    });
    switcher.openAddDialog({ navigateOnSuccess: false });
    modals.handleAddPair(draftPeer);
    expect(switcher.pairing.value).toEqual(draftPeer);
    expect(switcher.pairingNavigateOnSuccess.value).toBe(false);

    modals.handlePairingSelected(persistedPeer);
    expect(switchTarget).not.toHaveBeenCalled();
    expect(switcher.pairing.value).toBeUndefined();
    expect(toasts.items.at(-1)).toMatchObject({ tone: "success", message: { key: "peers.saved" } });

    // 3. Chat entry (navigateOnSuccess=true), draft -> pair -> claimed navigates
    const persistedChatPeer = desktopPeer({
      targetId: "peer-persisted-3",
      label: "Chat Target",
      status: "authorized",
    });
    switcher.openAddDialog({ navigateOnSuccess: true });
    modals.handleAddPair(draftPeer);
    expect(switcher.pairingNavigateOnSuccess.value).toBe(true);

    modals.handlePairingSelected(persistedChatPeer);
    expect(switchTarget).toHaveBeenCalledWith(persistedChatPeer);

    // 4. Returning to local (undefined target) always navigates back to local
    switchTarget.mockClear();
    switcher.openPairing(draftPeer, false, { navigateOnSuccess: false });
    modals.handlePairingSelected(undefined);
    expect(switchTarget).toHaveBeenCalledWith(undefined);

    // 4b. Shuttle pairing forwards roomId + repositoryKey destination on completion
    switchTarget.mockClear();
    switcher.openPairing(draftPeer, false, {
      navigateOnSuccess: true,
      roomId: "room-shuttle-9",
      repositoryKey: "github.com/preflite/conflua",
    });
    modals.handlePairingSelected(persistedChatPeer);
    expect(switchTarget).toHaveBeenCalledWith(persistedChatPeer, {
      roomId: "room-shuttle-9",
      repositoryKey: "github.com/preflite/conflua",
    });
    expect(switcher.pairingDestination.value).toBeUndefined();

    // 5. Local connection addresses modal opens and closes via modals controller without switching targets
    switchTarget.mockClear();
    expect(modals.localLabel.value).toBe("LOCAL-PC");
    expect(modals.localAddressesOpen.value).toBe(false);
    switcher.openLocalAddresses();
    expect(modals.localAddressesOpen.value).toBe(true);
    expect(modals.managing.value).toBe(false);
    expect(modals.pairing.value).toBeUndefined();
    modals.closeLocalAddresses();
    expect(modals.localAddressesOpen.value).toBe(false);
    expect(switchTarget).not.toHaveBeenCalled();

    app.unmount();
  });
});
