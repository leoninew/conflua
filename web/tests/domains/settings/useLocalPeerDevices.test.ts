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
import { resetRemoteContextForTest } from "@/services/remoteContext";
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
  });

  afterEach(() => {
    resetRemoteContextForTest();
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
});
