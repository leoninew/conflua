import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { computed, effectScope, ref } from "vue";

import { desktopPeer } from "../../fixtures/desktopPeer";

const listPeerDirectoryMock = vi.fn();
const checkPeerAccessMock = vi.fn();
const openAddDialogMock = vi.fn();
const openPairingMock = vi.fn();
const selectMock = vi.fn();
const notifyPeersChangedMock = vi.fn();
const pushMock = vi.fn();
const resolveMock = vi.fn((target: unknown) => {
  if (typeof target === "string") {
    return { href: target };
  }
  const route = target as { name?: string; path?: string };
  return { href: route.path ?? (route.name === "room" ? "/" : `/${route.name ?? ""}`) };
});
const checkEntryAssetsChangedMock = vi.fn();
const triggerServiceWorkerUpdateMock = vi.fn();
const resetInstanceStoresMock = vi.fn();
const assignMock = vi.fn();

vi.mock("vue-router", async () => {
  const actual = await vi.importActual<Record<string, unknown>>("vue-router");
  return {
    ...actual,
    useRouter: () => ({ push: pushMock, resolve: resolveMock }),
  };
});

vi.mock("@/domains/remote/assetVersionProbe", () => ({
  checkEntryAssetsChanged: (...args: unknown[]) => checkEntryAssetsChangedMock(...args),
  triggerServiceWorkerUpdate: (...args: unknown[]) => triggerServiceWorkerUpdateMock(...args),
}));

vi.mock("@/stores/remoteSession", () => ({
  resetInstanceStores: (...args: unknown[]) => resetInstanceStoresMock(...args),
}));

vi.mock("vue-i18n", async () => {
  const actual = await vi.importActual<Record<string, unknown>>("vue-i18n");
  return {
    ...actual,
    useI18n: () => ({ t: (key: string) => key }),
  };
});

const liveStatusesRef = ref<Record<string, "checking" | "online" | "offline">>({});
const setLiveStatusMock = vi.fn((targetId: string, status: "checking" | "online" | "offline") => {
  liveStatusesRef.value = { ...liveStatusesRef.value, [targetId]: status };
});
const pruneLiveStatusesMock = vi.fn();
const probeTargetStatusMock = vi.fn(async (targetId: string, signal?: AbortSignal) => {
  setLiveStatusMock(targetId, "checking");
  try {
    const { state, target } = (await checkPeerAccessMock(targetId, signal)) as {
      state: string;
      target: ReturnType<typeof desktopPeer>;
    };
    if (signal?.aborted) {
      return null;
    }
    setLiveStatusMock(targetId, state === "offline" ? "offline" : "online");
    return target;
  } catch {
    if (!signal?.aborted) {
      setLiveStatusMock(targetId, "offline");
    }
    return null;
  }
});

vi.mock("@/domains/remote/desktopPeerSwitcher", () => ({
  useDesktopPeerSwitcher: () => ({
    available: ref(true),
    localLabel: ref("LOCAL-PC"),
    targets: ref([]),
    liveStatuses: liveStatusesRef,
    peersRevision: ref(0),
    managing: ref(false),
    addNavigateOnSuccess: ref(true),
    pairing: ref(undefined),
    pairingAutoStart: ref(false),
    pairingNavigateOnSuccess: ref(true),
    setLiveStatus: setLiveStatusMock,
    pruneLiveStatuses: pruneLiveStatusesMock,
    probeTargetStatus: probeTargetStatusMock,
    notifyPeersChanged: notifyPeersChangedMock,
    openAddDialog: openAddDialogMock,
    openPairing: openPairingMock,
    closePairing: vi.fn(),
    select: selectMock,
  }),
}));

vi.mock("@/services/remotePeersApi", async () => {
  const actual = await vi.importActual<Record<string, unknown>>("@/services/remotePeersApi");
  return {
    ...actual,
    listPeerDirectory: (...args: unknown[]) => listPeerDirectoryMock(...args),
    checkPeerAccess: (...args: unknown[]) => checkPeerAccessMock(...args),
  };
});

import { useLocalPeerDevices } from "@/domains/settings/useLocalPeerDevices";
import { translateMessage } from "@/i18n";
import { ApiClientError } from "@/services/api";
import { resetRemoteContextForTest, selectDesktopPeer } from "@/services/remoteContext";
import { useToastsStore } from "@/stores/toasts";

describe("useLocalPeerDevices", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    resetRemoteContextForTest();
    listPeerDirectoryMock.mockReset();
    listPeerDirectoryMock.mockResolvedValue({ targets: [], localLabel: "LOCAL-PC" });
    checkPeerAccessMock.mockReset();
    liveStatusesRef.value = {};
    setLiveStatusMock.mockClear();
    pruneLiveStatusesMock.mockClear();
    probeTargetStatusMock.mockClear();
    openAddDialogMock.mockReset();
    openPairingMock.mockReset();
    selectMock.mockReset();
    notifyPeersChangedMock.mockReset();
    pushMock.mockReset();
    resolveMock.mockClear();
    checkEntryAssetsChangedMock.mockReset();
    checkEntryAssetsChangedMock.mockResolvedValue(false);
    triggerServiceWorkerUpdateMock.mockReset();
    resetInstanceStoresMock.mockReset();
    assignMock.mockReset();
    vi.stubGlobal("window", {
      location: { origin: "http://127.0.0.1:9082", assign: assignMock },
    });
  });

  afterEach(() => {
    resetRemoteContextForTest();
    vi.unstubAllGlobals();
  });

  it("passes navigateOnSuccess=false from settings page and true from standalone connections page", () => {
    const scope = effectScope();
    try {
      const standalone = ref(false);
      const localPeers = scope.run(() =>
        useLocalPeerDevices({
          enabled: computed(() => true),
          standalone,
        }),
      )!;

      localPeers.openAddDialog();
      expect(openAddDialogMock).toHaveBeenLastCalledWith({ navigateOnSuccess: false });

      standalone.value = true;
      localPeers.openAddDialog();
      expect(openAddDialogMock).toHaveBeenLastCalledWith({ navigateOnSuccess: true });
    } finally {
      scope.stop();
    }
  });

  it("opens pairing with navigateOnSuccess=true when switching to an unpaired peer", async () => {
    const target = desktopPeer({ targetId: "peer-9", status: "unpaired", hasGrant: false });
    listPeerDirectoryMock.mockResolvedValue({ targets: [target], localLabel: "LOCAL-PC" });
    checkPeerAccessMock.mockResolvedValue({ state: "unpaired", target });

    const scope = effectScope();
    try {
      const localPeers = scope.run(() =>
        useLocalPeerDevices({
          enabled: computed(() => true),
          standalone: ref(false),
        }),
      )!;

      await localPeers.loadPeers();
      const row = localPeers.rows.value.find((item) => item.id === target.targetId)!;
      await localPeers.switchDevice(row);

      expect(openPairingMock).toHaveBeenCalledWith(target, false, { navigateOnSuccess: true });
    } finally {
      scope.stop();
    }
  });

  it("shows peer_device_changed guidance on stale LAN drift while keeping Gate endpoint switchable", async () => {
    const lanTarget = desktopPeer({
      targetId: "peer-lan",
      mode: "lan",
      baseUrl: "http://192.168.1.20:8100",
      serverDeviceId: "studio-pc",
      label: "Studio PC",
    });
    const gateTarget = desktopPeer({
      targetId: "peer-gate",
      mode: "gate",
      baseUrl: "https://gate.example.com",
      serverDeviceId: "studio-pc",
      label: "Studio PC",
    });
    listPeerDirectoryMock.mockResolvedValue({
      targets: [lanTarget, gateTarget],
      localLabel: "LOCAL-PC",
    });

    const scope = effectScope();
    try {
      const localPeers = scope.run(() =>
        useLocalPeerDevices({
          enabled: computed(() => true),
          standalone: ref(false),
        }),
      )!;
      const toasts = useToastsStore();

      await localPeers.loadPeers();
      const lanRow = localPeers.rows.value.find((item) => item.id === lanTarget.targetId)!;
      const gateRow = localPeers.rows.value.find((item) => item.id === gateTarget.targetId)!;

      const changedError = new ApiClientError("Device changed", "http_error", {
        code: "peer_device_changed",
        status: 409,
        requestId: "req-409",
      });
      checkPeerAccessMock.mockRejectedValueOnce(changedError);
      await localPeers.switchDevice(lanRow);

      expect(liveStatusesRef.value[lanTarget.targetId]).toBe("offline");
      expect(localPeers.actionError.value).toBe(
        translateMessage({ key: "errors.peer_device_changed", requestId: "req-409" }),
      );
      expect(toasts.items.at(-1)?.message).toEqual({
        key: "errors.peer_device_changed",
        requestId: "req-409",
      });

      checkPeerAccessMock.mockRejectedValueOnce(new Error("connect failed"));
      await localPeers.switchDevice(lanRow);

      expect(localPeers.actionError.value).toBe(
        translateMessage({
          key: "remote.unreachableToast",
          params: { device: lanTarget.label },
        }),
      );
      expect(toasts.items.at(-1)?.message).toEqual({
        key: "remote.unreachableToast",
        params: { device: lanTarget.label },
      });

      checkPeerAccessMock.mockResolvedValueOnce({ state: "authorized", target: gateTarget });
      await localPeers.switchDevice(gateRow);

      expect(liveStatusesRef.value[gateTarget.targetId]).toBe("online");
      expect(localPeers.actionError.value).toBeNull();
      expect(selectMock).toHaveBeenCalledWith(gateTarget);
    } finally {
      scope.stop();
    }
  });

  it("refreshes active desktop peer in-place while keeping inactive peer refresh as probe-only", async () => {
    const activeTarget = desktopPeer({
      targetId: "peer-active",
      label: "Active PC",
      status: "authorized",
    });
    const inactiveTarget = desktopPeer({
      targetId: "peer-other",
      label: "Other PC",
      status: "authorized",
    });
    selectDesktopPeer(activeTarget);
    listPeerDirectoryMock.mockResolvedValue({
      targets: [activeTarget, inactiveTarget],
      localLabel: "LOCAL-PC",
    });

    const scope = effectScope();
    try {
      const localPeers = scope.run(() =>
        useLocalPeerDevices({
          enabled: computed(() => true),
          standalone: ref(false),
        }),
      )!;
      const toasts = useToastsStore();

      await localPeers.loadPeers();
      const activeRow = localPeers.rows.value.find((item) => item.id === activeTarget.targetId)!;
      const inactiveRow = localPeers.rows.value.find(
        (item) => item.id === inactiveTarget.targetId,
      )!;
      const localRow = localPeers.rows.value.find((item) => item.id === "__local__")!;
      expect(localRow.canRefresh).toBe(false);

      // Inactive peer: probe-only
      checkPeerAccessMock.mockResolvedValueOnce({ state: "authorized", target: inactiveTarget });
      await localPeers.refreshDevice(inactiveRow);
      expect(notifyPeersChangedMock).toHaveBeenCalledTimes(1);
      expect(resetInstanceStoresMock).not.toHaveBeenCalled();
      expect(pushMock).not.toHaveBeenCalled();

      // Active peer authorized: reset stores and return to workspace
      notifyPeersChangedMock.mockClear();
      checkPeerAccessMock.mockResolvedValueOnce({ state: "authorized", target: activeTarget });
      await localPeers.refreshDevice(activeRow, { path: "/room/r1" });
      expect(liveStatusesRef.value[activeTarget.targetId]).toBe("online");
      expect(notifyPeersChangedMock).toHaveBeenCalledTimes(1);
      expect(resetInstanceStoresMock).toHaveBeenCalledTimes(1);
      expect(pushMock).toHaveBeenCalledWith({ path: "/room/r1" });
      expect(localPeers.refreshingDeviceId.value).toBeNull();

      // Active peer peer_device_changed: stay on page with error and toast
      resetInstanceStoresMock.mockReset();
      pushMock.mockReset();
      checkPeerAccessMock.mockRejectedValueOnce(
        new ApiClientError("Device changed", "http_error", {
          code: "peer_device_changed",
          status: 409,
          requestId: "req-99",
        }),
      );
      await localPeers.refreshDevice(activeRow);
      expect(liveStatusesRef.value[activeTarget.targetId]).toBe("offline");
      expect(localPeers.actionError.value).toBe(
        translateMessage({ key: "errors.peer_device_changed", requestId: "req-99" }),
      );
      expect(toasts.items.at(-1)?.tone).toBe("error");
      expect(resetInstanceStoresMock).not.toHaveBeenCalled();
      expect(pushMock).not.toHaveBeenCalled();

      // Active peer unpaired: open pairing
      checkPeerAccessMock.mockResolvedValueOnce({
        state: "unpaired",
        target: { ...activeTarget, status: "unpaired", hasGrant: false },
      });
      await localPeers.refreshDevice(activeRow);
      expect(openPairingMock).toHaveBeenCalledWith(
        expect.objectContaining({ targetId: "peer-active", status: "unpaired" }),
        false,
        { navigateOnSuccess: true },
      );
      expect(resetInstanceStoresMock).not.toHaveBeenCalled();
    } finally {
      scope.stop();
    }
  });

  it("refreshes standalone current local device with asset probe and SPA fallback", async () => {
    listPeerDirectoryMock.mockResolvedValue({ targets: [], localLabel: "LOCAL-PC" });
    const scope = effectScope();
    try {
      const localPeers = scope.run(() =>
        useLocalPeerDevices({
          enabled: computed(() => true),
          standalone: ref(true),
        }),
      )!;
      await localPeers.loadPeers();
      const localRow = localPeers.rows.value.find((item) => item.id === "__local__")!;
      expect(localRow.isCurrent).toBe(true);
      expect(localRow.canRefresh).toBe(true);

      checkEntryAssetsChangedMock.mockResolvedValueOnce(false);
      await localPeers.refreshDevice(localRow, { path: "/channel/main" });
      expect(triggerServiceWorkerUpdateMock).toHaveBeenCalledTimes(1);
      expect(resetInstanceStoresMock).toHaveBeenCalledTimes(1);
      expect(pushMock).toHaveBeenCalledWith({ path: "/channel/main" });
      expect(assignMock).not.toHaveBeenCalled();

      pushMock.mockReset();
      resetInstanceStoresMock.mockReset();
      checkEntryAssetsChangedMock.mockResolvedValueOnce(true);
      await localPeers.refreshDevice(localRow, { path: "/channel/main" });
      expect(assignMock).toHaveBeenCalledWith("/channel/main");
      expect(pushMock).not.toHaveBeenCalled();
      expect(resetInstanceStoresMock).not.toHaveBeenCalled();
    } finally {
      scope.stop();
    }
  });
});
