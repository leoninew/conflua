import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ref } from "vue";

const pushMock = vi.fn();
const resolveMock = vi.fn((target: unknown) => {
  if (typeof target === "string") {
    return { href: target };
  }
  const route = target as { name?: string; path?: string; query?: Record<string, string> };
  const base = route.path ?? (route.name === "room" ? "/" : `/${route.name ?? ""}`);
  const params = route.query ? new URLSearchParams(route.query).toString() : "";
  return { href: params ? `${base}?${params}` : base };
});
const checkGateAccessMock = vi.fn();
const checkLanAccessMock = vi.fn();
const trySilentAndroidDeviceAuthMock = vi.fn();
const checkEntryAssetsChangedMock = vi.fn();
const triggerServiceWorkerUpdateMock = vi.fn();
const resetInstanceStoresMock = vi.fn();
const markSkipMobileWebColdSplashMock = vi.fn();
const assignMock = vi.fn();

vi.mock("vue-router", async () => {
  const actual = await vi.importActual<Record<string, unknown>>("vue-router");
  return {
    ...actual,
    useRouter: () => ({ push: pushMock, resolve: resolveMock }),
  };
});

vi.mock("vue-i18n", () => ({
  useI18n: () => ({
    t: (key: string, params?: Record<string, unknown>) =>
      params ? `${key}:${JSON.stringify(params)}` : key,
  }),
}));

vi.mock("@/services/pairingApi", async () => {
  const actual = await vi.importActual<Record<string, unknown>>("@/services/pairingApi");
  return {
    ...actual,
    checkGateAccess: (...args: unknown[]) => checkGateAccessMock(...args),
    checkLanAccess: (...args: unknown[]) => checkLanAccessMock(...args),
  };
});

vi.mock("@/domains/remote/assetVersionProbe", () => ({
  checkEntryAssetsChanged: (...args: unknown[]) => checkEntryAssetsChangedMock(...args),
  triggerServiceWorkerUpdate: (...args: unknown[]) => triggerServiceWorkerUpdateMock(...args),
}));

vi.mock("@/stores/remoteSession", () => ({
  resetInstanceStores: (...args: unknown[]) => resetInstanceStoresMock(...args),
}));

vi.mock("@/domains/remote/remoteNavigation", async () => {
  const actual = await vi.importActual<Record<string, unknown>>(
    "@/domains/remote/remoteNavigation",
  );
  return {
    ...actual,
    markSkipMobileWebColdSplash: (...args: unknown[]) => markSkipMobileWebColdSplashMock(...args),
    trySilentAndroidDeviceAuth: (...args: unknown[]) => trySilentAndroidDeviceAuthMock(...args),
  };
});

import { useWebClientDevices } from "@/domains/settings/useWebClientDevices";
import { ApiClientError } from "@/services/api";
import {
  enableLanMode,
  enableRemoteMode,
  markAuthorized,
  resetRemoteContextForTest,
  useRemoteContext,
} from "@/services/remoteContext";
import { useToastsStore } from "@/stores/toasts";

describe("useWebClientDevices", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    resetRemoteContextForTest();
    pushMock.mockReset();
    resolveMock.mockClear();
    checkGateAccessMock.mockReset();
    checkLanAccessMock.mockReset();
    trySilentAndroidDeviceAuthMock.mockReset();
    trySilentAndroidDeviceAuthMock.mockResolvedValue(false);
    checkEntryAssetsChangedMock.mockReset();
    checkEntryAssetsChangedMock.mockResolvedValue(false);
    triggerServiceWorkerUpdateMock.mockReset();
    resetInstanceStoresMock.mockReset();
    markSkipMobileWebColdSplashMock.mockReset();
    assignMock.mockReset();
    vi.stubGlobal("window", {
      location: { origin: "https://gate.example", hostname: "gate.example", assign: assignMock },
    });
  });

  afterEach(() => {
    resetRemoteContextForTest();
    vi.unstubAllGlobals();
  });

  it("stays on connections with a toast and preserves active session when target Gate device is offline", async () => {
    enableRemoteMode("healthy-01");
    markAuthorized("healthy-01");
    const remote = useRemoteContext();
    const toasts = useToastsStore();

    checkGateAccessMock.mockResolvedValue({ state: "offline", serverDeviceId: "offline-02" });

    const client = useWebClientDevices({ standalone: ref(true) });
    await client.switchGateInstance("offline-02", "Office Mac");

    expect(pushMock).not.toHaveBeenCalled();
    expect(remote.serverDeviceId.value).toBe("healthy-01");
    expect(remote.authState.value).toBe("authorized");
    expect(toasts.items).toHaveLength(1);
    expect(toasts.items[0].tone).toBe("error");
    expect(toasts.items[0].message).toEqual({
      key: "remote.unreachableToast",
      params: { device: "Office Mac" },
    });
  });

  it("stays on connections and reports not-found without mutating active session", async () => {
    enableRemoteMode("healthy-01");
    markAuthorized("healthy-01");
    const remote = useRemoteContext();
    const toasts = useToastsStore();

    checkGateAccessMock.mockRejectedValue(
      new ApiClientError("Not found", "http_error", {
        code: "device_not_found",
        status: 404,
      }),
    );

    const client = useWebClientDevices({ standalone: ref(true) });
    await client.switchGateInstance("ghost-99", "Ghost");

    expect(pushMock).not.toHaveBeenCalled();
    expect(remote.serverDeviceId.value).toBe("healthy-01");
    expect(remote.authState.value).toBe("authorized");
    expect(toasts.items[0].message).toEqual({
      key: "remote.unreachableToast",
      params: { device: "Ghost" },
    });
  });

  it("switches to pairing only when target is reachable and unpaired, or directly to room when authorized", async () => {
    enableRemoteMode("healthy-01");
    markAuthorized("healthy-01");
    const remote = useRemoteContext();
    const client = useWebClientDevices({ standalone: ref(true) });

    checkGateAccessMock.mockResolvedValueOnce({ state: "unpaired", serverDeviceId: "new-03" });
    await client.switchGateInstance("new-03", "Lab PC");
    expect(remote.serverDeviceId.value).toBe("new-03");
    expect(remote.authState.value).toBe("unpaired");
    expect(pushMock).toHaveBeenCalledWith({
      name: "remote-pair",
      query: { device: "new-03" },
    });

    pushMock.mockReset();
    checkGateAccessMock.mockResolvedValueOnce({ state: "authorized", serverDeviceId: "ready-04" });
    await client.switchGateInstance("ready-04", "Studio");
    expect(remote.serverDeviceId.value).toBe("ready-04");
    expect(remote.authState.value).toBe("authorized");
    expect(pushMock).toHaveBeenCalledWith({
      name: "room",
      query: { device: "ready-04" },
    });
  });

  it("rejects offline or not_found Gate devices during submitAdd without saving or closing", async () => {
    enableRemoteMode("healthy-01");
    markAuthorized("healthy-01");
    const remote = useRemoteContext();
    const client = useWebClientDevices({ standalone: ref(false) });

    checkGateAccessMock.mockResolvedValueOnce({ state: "offline", serverDeviceId: "off-01" });
    const offlineOk = await client.submitAdd(
      {
        ok: true,
        mode: "gate",
        origin: "https://gate.example",
        serverDeviceId: "off-01",
        url: "https://gate.example/remote/pair?device=off-01",
      },
      "Offline Box",
    );
    expect(offlineOk).toBe(false);
    expect(client.addError.value).toBe('remote.offlineNotice:{"serverDeviceId":"off-01"}');
    expect(remote.knownInstances.value.map((item) => item.serverDeviceId)).toEqual(["healthy-01"]);
    expect(pushMock).not.toHaveBeenCalled();

    checkGateAccessMock.mockRejectedValueOnce(
      new ApiClientError("Not found", "http_error", { code: "device_not_found", status: 404 }),
    );
    const missingOk = await client.submitAdd(
      {
        ok: true,
        mode: "gate",
        origin: "https://gate.example",
        serverDeviceId: "ghost-02",
        url: "https://gate.example/remote/pair?device=ghost-02",
      },
      "Ghost Box",
    );
    expect(missingOk).toBe(false);
    expect(client.addError.value).toBe(
      'remote.instanceNotFoundNotice:{"serverDeviceId":"ghost-02"}',
    );
    expect(remote.knownInstances.value.map((item) => item.serverDeviceId)).toEqual(["healthy-01"]);
    expect(pushMock).not.toHaveBeenCalled();
  });

  it("saves authorized Gate device and stays on settings page when standalone is false, or navigates when true", async () => {
    enableRemoteMode("healthy-01");
    markAuthorized("healthy-01");
    const remote = useRemoteContext();
    const toasts = useToastsStore();

    const settingsClient = useWebClientDevices({ standalone: ref(false) });
    checkGateAccessMock.mockResolvedValueOnce({ state: "authorized", serverDeviceId: "studio-02" });
    const addedInSettings = await settingsClient.submitAdd(
      {
        ok: true,
        mode: "gate",
        origin: "https://gate.example",
        serverDeviceId: "studio-02",
        url: "https://gate.example/remote/pair?device=studio-02",
      },
      "Studio Mac",
    );
    expect(addedInSettings).toBe(true);
    expect(pushMock).not.toHaveBeenCalled();
    expect(remote.serverDeviceId.value).toBe("healthy-01");
    expect(remote.knownInstances.value).toEqual([
      expect.objectContaining({ serverDeviceId: "healthy-01" }),
      expect.objectContaining({ serverDeviceId: "studio-02", label: "Studio Mac" }),
    ]);
    expect(toasts.items.at(-1)).toMatchObject({ tone: "success", message: { key: "peers.saved" } });

    const standaloneClient = useWebClientDevices({ standalone: ref(true) });
    checkGateAccessMock.mockResolvedValueOnce({ state: "authorized", serverDeviceId: "lab-03" });
    const addedStandalone = await standaloneClient.submitAdd(
      {
        ok: true,
        mode: "gate",
        origin: "https://gate.example",
        serverDeviceId: "lab-03",
        url: "https://gate.example/remote/pair?device=lab-03",
      },
      "Lab PC",
    );
    expect(addedStandalone).toBe(true);
    expect(remote.serverDeviceId.value).toBe("lab-03");
    expect(pushMock).toHaveBeenCalledWith({ name: "room", query: { device: "lab-03" } });
  });

  it("defers saving unpaired Gate device until markAuthorized and preserves pending label", async () => {
    enableRemoteMode("healthy-01");
    markAuthorized("healthy-01");
    const remote = useRemoteContext();
    const client = useWebClientDevices({ standalone: ref(false) });

    checkGateAccessMock.mockResolvedValueOnce({ state: "unpaired", serverDeviceId: "new-05" });
    const ok = await client.submitAdd(
      {
        ok: true,
        mode: "gate",
        origin: "https://gate.example",
        serverDeviceId: "new-05",
        url: "https://gate.example/remote/pair?device=new-05",
      },
      "Build Server",
    );
    expect(ok).toBe(true);
    expect(remote.knownInstances.value.map((item) => item.serverDeviceId)).toEqual(["healthy-01"]);
    expect(pushMock).toHaveBeenCalledWith({ name: "remote-pair", query: { device: "new-05" } });

    // Completing pairing later persists the device with the pending label.
    markAuthorized("new-05");
    expect(remote.knownInstances.value).toEqual([
      expect.objectContaining({ serverDeviceId: "healthy-01" }),
      expect.objectContaining({ serverDeviceId: "new-05", label: "Build Server" }),
    ]);
  });

  it("completes silent Android device auth on unpaired Gate device without redirecting to /remote/pair", async () => {
    enableRemoteMode("healthy-01");
    markAuthorized("healthy-01");
    const remote = useRemoteContext();
    const toasts = useToastsStore();

    checkGateAccessMock.mockResolvedValueOnce({ state: "unpaired", serverDeviceId: "silent-06" });
    trySilentAndroidDeviceAuthMock.mockImplementationOnce(async (id: string) => {
      markAuthorized(id);
      return true;
    });

    const client = useWebClientDevices({ standalone: ref(false) });
    const ok = await client.submitAdd(
      {
        ok: true,
        mode: "gate",
        origin: "https://gate.example",
        serverDeviceId: "silent-06",
        url: "https://gate.example/remote/pair?device=silent-06",
      },
      "Silent Host",
    );
    expect(ok).toBe(true);
    expect(pushMock).not.toHaveBeenCalled();
    expect(remote.knownInstances.value).toEqual([
      expect.objectContaining({ serverDeviceId: "healthy-01" }),
      expect.objectContaining({ serverDeviceId: "silent-06", label: "Silent Host" }),
    ]);
    expect(toasts.items.at(-1)).toMatchObject({ tone: "success", message: { key: "peers.saved" } });
  });

  it("refreshes active Gate device in-place: same-version resets stores and returns, new assets hard-reloads without splash", async () => {
    enableRemoteMode("healthy-01");
    markAuthorized("healthy-01");
    const client = useWebClientDevices({ standalone: ref(true) });
    const activeRow = client.rows.value.find((item) => item.id === "healthy-01")!;
    const returnTarget = { path: "/channel/c1", query: { device: "healthy-01" }, hash: "" };

    checkGateAccessMock.mockResolvedValueOnce({
      state: "authorized",
      serverDeviceId: "healthy-01",
    });
    checkEntryAssetsChangedMock.mockResolvedValueOnce(false);
    await client.refreshActiveDevice(activeRow, returnTarget);

    expect(triggerServiceWorkerUpdateMock).toHaveBeenCalledTimes(1);
    expect(resetInstanceStoresMock).toHaveBeenCalledTimes(1);
    expect(pushMock).toHaveBeenCalledWith(returnTarget);
    expect(assignMock).not.toHaveBeenCalled();
    expect(client.refreshingDeviceId.value).toBeNull();

    pushMock.mockReset();
    resetInstanceStoresMock.mockReset();
    checkGateAccessMock.mockResolvedValueOnce({
      state: "authorized",
      serverDeviceId: "healthy-01",
    });
    checkEntryAssetsChangedMock.mockResolvedValueOnce(true);
    await client.refreshActiveDevice(activeRow, returnTarget);

    expect(markSkipMobileWebColdSplashMock).toHaveBeenCalledTimes(1);
    expect(assignMock).toHaveBeenCalledWith("/channel/c1?device=healthy-01");
    expect(pushMock).not.toHaveBeenCalled();
    expect(resetInstanceStoresMock).not.toHaveBeenCalled();
  });

  it("keeps active Gate device on connections when offline and routes to pairing when revoked", async () => {
    enableRemoteMode("healthy-01");
    markAuthorized("healthy-01");
    const toasts = useToastsStore();
    const client = useWebClientDevices({ standalone: ref(true) });
    const activeRow = client.rows.value.find((item) => item.id === "healthy-01")!;

    checkGateAccessMock.mockResolvedValueOnce({ state: "offline", serverDeviceId: "healthy-01" });
    await client.refreshActiveDevice(activeRow);

    expect(client.rows.value[0].liveStatus).toBe("offline");
    expect(toasts.items.at(-1)).toMatchObject({
      tone: "error",
      message: { key: "remote.unreachableToast" },
    });
    expect(pushMock).not.toHaveBeenCalled();
    expect(resetInstanceStoresMock).not.toHaveBeenCalled();

    checkGateAccessMock.mockResolvedValueOnce({ state: "revoked", serverDeviceId: "healthy-01" });
    await client.refreshActiveDevice(activeRow);

    expect(pushMock).toHaveBeenCalledWith({
      name: "remote-pair",
      query: { device: "healthy-01" },
    });
    expect(resetInstanceStoresMock).not.toHaveBeenCalled();
  });

  it("refreshes active LAN device across authorized, cross-version, offline, and unpaired paths", async () => {
    enableLanMode("lan-01", "Home LAN");
    markAuthorized("lan-01", "Home LAN");
    const toasts = useToastsStore();
    const client = useWebClientDevices({ standalone: ref(true) });
    const activeRow = client.rows.value[0];

    checkLanAccessMock.mockResolvedValueOnce({
      state: "authorized",
      serverDeviceId: "lan-01",
      label: "Home LAN",
    });
    checkEntryAssetsChangedMock.mockResolvedValueOnce(false);
    await client.refreshActiveDevice(activeRow, { path: "/room/r1" });
    expect(resetInstanceStoresMock).toHaveBeenCalledTimes(1);
    expect(pushMock).toHaveBeenCalledWith({ path: "/room/r1" });

    pushMock.mockReset();
    resetInstanceStoresMock.mockReset();
    checkLanAccessMock.mockResolvedValueOnce({
      state: "authorized",
      serverDeviceId: "lan-01",
      label: "Home LAN",
    });
    checkEntryAssetsChangedMock.mockResolvedValueOnce(true);
    await client.refreshActiveDevice(activeRow);
    expect(markSkipMobileWebColdSplashMock).toHaveBeenCalledTimes(1);
    expect(assignMock).toHaveBeenCalledWith("/");

    checkLanAccessMock.mockResolvedValueOnce({
      state: "offline",
      serverDeviceId: "lan-01",
      label: "Home LAN",
    });
    await client.refreshActiveDevice(activeRow);
    expect(client.rows.value[0].liveStatus).toBe("offline");
    expect(toasts.items.at(-1)?.tone).toBe("error");

    checkLanAccessMock.mockResolvedValueOnce({
      state: "unpaired",
      serverDeviceId: "lan-01",
      label: "Home LAN",
    });
    await client.refreshActiveDevice(activeRow);
    expect(pushMock).toHaveBeenCalledWith({ name: "remote-pair" });
  });

  it("probes LAN reachability even when serverDeviceId is not yet populated", async () => {
    const toasts = useToastsStore();
    const client = useWebClientDevices({ standalone: ref(true) });
    const activeRow = client.rows.value[0];

    checkLanAccessMock.mockRejectedValueOnce(new Error("network down"));
    await client.refreshActiveDevice(activeRow);
    expect(client.rows.value[0].liveStatus).toBe("offline");
    expect(toasts.items.at(-1)?.tone).toBe("error");
    expect(pushMock).not.toHaveBeenCalled();

    checkLanAccessMock.mockResolvedValueOnce({
      state: "authorized",
      serverDeviceId: "lan-recovered",
      label: "Recovered LAN",
    });
    await client.refreshActiveDevice(activeRow);
    expect(resetInstanceStoresMock).toHaveBeenCalledTimes(1);
    expect(pushMock).toHaveBeenCalledWith({ name: "room" });
  });

  it("ignores duplicate refreshActiveDevice calls while a refresh is already running", async () => {
    enableRemoteMode("healthy-01");
    markAuthorized("healthy-01");
    const client = useWebClientDevices({ standalone: ref(true) });
    const activeRow = client.rows.value[0];

    let resolveGate!: (value: { state: string; serverDeviceId: string }) => void;
    checkGateAccessMock.mockReturnValueOnce(
      new Promise((resolve) => {
        resolveGate = resolve;
      }),
    );

    const first = client.refreshActiveDevice(activeRow);
    expect(client.refreshingDeviceId.value).toBe("healthy-01");
    await client.refreshActiveDevice(activeRow);
    expect(checkGateAccessMock).toHaveBeenCalledTimes(1);

    resolveGate({ state: "authorized", serverDeviceId: "healthy-01" });
    await first;
    expect(client.refreshingDeviceId.value).toBeNull();
  });
});
