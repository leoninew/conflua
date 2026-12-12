import { afterEach, describe, expect, it, vi } from "vitest";
import { computed } from "vue";

import {
  ANDROID_CLIENT_PREFERENCES_CHANGED_EVENT,
  ANDROID_DEVICE_ACTION_RESULT_EVENT,
  addAndroidDeviceAddress,
  canManageAndroidDevices,
  canOpenAndroidLocalHub,
  canSyncAndroidDeviceEndpointState,
  connectAndroidDevice,
  connectAndroidDeviceEndpoint,
  getAndroidClientPreferences,
  getAndroidDeviceIdentity,
  getAndroidShellInfo,
  isAndroidShell,
  notifyAndroidAppReady,
  onAndroidClientPreferencesChanged,
  onAndroidDeviceActionResult,
  openAndroidClientSettings,
  openAndroidConnections,
  openAndroidConnectionsWithNotice,
  parseAndroidClientPreferencesChanged,
  parseAndroidDeviceActionResult,
  reloadAndroidActiveDevice,
  removeAndroidDevice,
  removeAndroidDeviceEndpoint,
  renameAndroidDevice,
  signAndroidDeviceAuthChallenge,
  signAndroidDevicePairingProof,
  syncAndroidAppearance,
  syncAndroidClientPreferences,
  syncAndroidDeviceEndpointState,
} from "@/services/capacitorShell";

describe("Android shell bridge", () => {
  afterEach(() => vi.unstubAllGlobals());

  it.each([
    ["without window", undefined],
    ["in a browser", {}],
    ["with a non-callable hook", { __confluaAndroidShell: { getShellInfo: true } }],
    ["in Capacitor without the hook", { Capacitor: { isNativePlatform: () => true } }],
  ])("is unavailable %s", (_label, browserWindow) => {
    vi.stubGlobal("window", browserWindow);
    expect(isAndroidShell()).toBe(false);
    expect(getAndroidShellInfo()).toBeNull();
    expect(syncAndroidAppearance("dark", "zh-CN")).toBe(false);
    expect(canManageAndroidDevices()).toBe(false);
    expect(canSyncAndroidDeviceEndpointState()).toBe(false);
    expect(notifyAndroidAppReady()).toBe(false);
  });

  it("ignores an Android hook in a desktop WebView", () => {
    vi.stubGlobal("window", {
      pywebview: {},
      __confluaAndroidShell: { getShellInfo: () => JSON.stringify({ platform: "android" }) },
    });
    expect(isAndroidShell()).toBe(false);
    expect(getAndroidShellInfo()).toBeNull();
  });

  it("reloads the active Android device via native hook or falls back to window.location.reload", () => {
    const nativeReload = vi.fn();
    const locationReload = vi.fn();
    vi.stubGlobal("window", {
      __confluaAndroidShell: { reloadActiveDevice: nativeReload },
      location: { reload: locationReload },
    });
    expect(reloadAndroidActiveDevice()).toBe(true);
    expect(nativeReload).toHaveBeenCalledTimes(1);
    expect(locationReload).not.toHaveBeenCalled();

    vi.stubGlobal("window", {
      __confluaAndroidShell: {},
      location: { reload: locationReload },
    });
    expect(reloadAndroidActiveDevice()).toBe(true);
    expect(locationReload).toHaveBeenCalledTimes(1);
  });

  it("returns false or null when native hooks throw or return malformed JSON and notifies readiness", () => {
    const notifyAppReady = vi.fn();
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo() {
          return "{broken json";
        },
        syncAppearance() {
          throw new Error("sync failed");
        },
        notifyAppReady,
      },
    });
    expect(isAndroidShell()).toBe(true);
    expect(getAndroidShellInfo()).toBeNull();
    expect(syncAndroidAppearance("system", "zh-CN")).toBe(false);
    expect(notifyAndroidAppReady()).toBe(true);
    expect(notifyAppReady).toHaveBeenCalledTimes(1);
  });

  it("reads clientPreferences from shellInfo and syncs clientPreferences with fallback to syncAppearance", () => {
    const syncClientPreferences = vi.fn();
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo: () =>
          JSON.stringify({
            apiVersion: 4,
            platform: "android",
            appVersion: "0.136.0",
            deviceLabel: "Conflua Android",
            activeDeviceId: null,
            activeEndpointId: null,
            devices: [],
            deviceCount: 0,
            canScanQr: false,
            clientPreferences: {
              synced: true,
              theme: "light",
              language: "en",
              autoReadAloud: true,
              deviceLabel: "Pixel 9",
            },
          }),
        syncClientPreferences,
      },
    });
    expect(getAndroidClientPreferences()).toEqual({
      synced: true,
      theme: "light",
      language: "en",
      autoReadAloud: true,
      deviceLabel: "Pixel 9",
    });
    expect(
      syncAndroidClientPreferences({
        theme: "light",
        language: "en",
        locale: "en",
        autoReadAloud: true,
        deviceLabel: "Pixel 9",
      }),
    ).toBe(true);
    expect(syncClientPreferences).toHaveBeenCalledWith("light", "en", "en", true, "Pixel 9");

    const syncAppearance = vi.fn();
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ platform: "android" }),
        syncAppearance,
      },
    });
    expect(getAndroidClientPreferences()).toBeNull();
    expect(
      syncAndroidClientPreferences({
        theme: "dark",
        language: "zh-CN",
        locale: "zh-CN",
        autoReadAloud: false,
        deviceLabel: "",
      }),
    ).toBe(true);
    expect(syncAppearance).toHaveBeenCalledWith("dark", "zh-CN");
  });

  it("parses V4 unified device shellInfo, forwards V4 device actions, and listens to device events", () => {
    const endpointLan = {
      id: "ep-lan",
      mode: "lan" as const,
      origin: "http://192.168.1.20:9082",
      serverDeviceId: "pc-studio-01",
      lastUsedAt: 1700000001,
      authState: "authorized" as const,
    };
    const endpointGate = {
      id: "ep-gate",
      mode: "gate" as const,
      origin: "https://conflua.preflite.cn",
      serverDeviceId: "pc-studio-01",
      lastUsedAt: 1700000000,
      authState: "unpaired" as const,
    };
    const device = {
      id: "dev-1",
      serverDeviceId: "pc-studio-01",
      label: "Studio PC",
      labelCustomized: true,
      lastUsedAt: 1700000001,
      endpoints: [endpointLan, endpointGate],
    };
    const v4Info = {
      apiVersion: 4,
      platform: "android" as const,
      appVersion: "1.5.0",
      deviceLabel: "Pixel 9",
      defaultBootstrapOrigin: "https://conflua.preflite.cn",
      activeDeviceId: "dev-1",
      activeEndpointId: "ep-lan",
      devices: [device],
      deviceCount: 1,
      canScanQr: false,
    };
    const listeners = new Map<string, Set<(event: Event) => void>>();
    const shell = {
      getShellInfo: vi.fn(() => JSON.stringify(v4Info)),
      addDeviceAddress: vi.fn(() =>
        JSON.stringify({
          ok: true,
          pending: true,
          requestId: "req-add-1",
          device,
          endpoint: endpointLan,
          shellInfo: v4Info,
        }),
      ),
      connectDevice: vi.fn(() =>
        JSON.stringify({
          ok: true,
          sameOrigin: true,
          device,
          endpoint: endpointLan,
          shellInfo: v4Info,
        }),
      ),
      connectDeviceEndpoint: vi.fn(() =>
        JSON.stringify({ ok: true, pending: true, requestId: "req-ep-1", shellInfo: v4Info }),
      ),
      renameDevice: vi.fn(() => JSON.stringify({ ok: true, device, shellInfo: v4Info })),
      removeDevice: vi.fn(() => JSON.stringify({ ok: false, error: "cannot_remove_active" })),
      removeDeviceEndpoint: vi.fn(() => JSON.stringify({ ok: true, device, shellInfo: v4Info })),
      syncDeviceEndpointState: vi.fn(() => JSON.stringify({ ok: true, shellInfo: v4Info })),
      reloadActiveDevice: vi.fn(),
    };
    vi.stubGlobal("window", {
      __confluaAndroidShell: shell,
      addEventListener: (type: string, fn: (event: Event) => void) => {
        const set = listeners.get(type) ?? new Set();
        set.add(fn);
        listeners.set(type, set);
      },
      removeEventListener: (type: string, fn: (event: Event) => void) => {
        listeners.get(type)?.delete(fn);
      },
    });

    expect(canManageAndroidDevices()).toBe(true);
    expect(getAndroidShellInfo()).toEqual(v4Info);
    expect(addAndroidDeviceAddress("http://192.168.1.20:9082", "Studio PC", true)).toMatchObject({
      ok: true,
      pending: true,
      requestId: "req-add-1",
    });
    expect(connectAndroidDevice("dev-1")).toMatchObject({
      ok: true,
      sameOrigin: true,
      endpoint: endpointLan,
    });
    expect(connectAndroidDeviceEndpoint("dev-1", "ep-gate")).toMatchObject({
      ok: true,
      pending: true,
      requestId: "req-ep-1",
    });
    expect(renameAndroidDevice("dev-1", "New Studio").ok).toBe(true);
    expect(removeAndroidDevice("dev-1")).toEqual({ ok: false, error: "cannot_remove_active" });
    expect(removeAndroidDeviceEndpoint("dev-1", "ep-gate").ok).toBe(true);
    expect(
      syncAndroidDeviceEndpointState(
        "lan",
        "http://192.168.1.20:9082",
        "pc-studio-01",
        "Studio PC",
        "authorized",
      ).ok,
    ).toBe(true);
    expect(reloadAndroidActiveDevice()).toBe(true);
    expect(shell.reloadActiveDevice).toHaveBeenCalledOnce();

    const received: unknown[] = [];
    const off = onAndroidDeviceActionResult((detail) => received.push(detail));
    const detail = {
      requestId: "req-add-1",
      action: "add" as const,
      ok: true,
      reachable: false,
      device,
      endpoint: endpointLan,
    };
    for (const fn of listeners.get(ANDROID_DEVICE_ACTION_RESULT_EVENT) ?? []) {
      fn({ detail } as CustomEvent);
    }
    expect(received).toEqual([detail]);
    expect(parseAndroidDeviceActionResult(JSON.stringify(detail))).toEqual(detail);
    off();
    expect(listeners.get(ANDROID_DEVICE_ACTION_RESULT_EVENT)?.size).toBe(0);
  });

  it("invalidates computed getAndroidShellInfo after V4 mutations and action result events", () => {
    let currentLabel = "Old Name";
    const listeners = new Map<string, Set<(event: Event) => void>>();
    const shell = {
      getShellInfo: vi.fn(() =>
        JSON.stringify({
          apiVersion: 4,
          platform: "android",
          activeDeviceId: "dev-1",
          devices: [
            {
              id: "dev-1",
              serverDeviceId: "pc-01",
              label: currentLabel,
              labelCustomized: true,
              lastUsedAt: 1,
              endpoints: [
                {
                  id: "ep-1",
                  mode: "gate",
                  origin: "https://conflua.preflite.cn",
                  serverDeviceId: "pc-01",
                  lastUsedAt: 1,
                  authState: "authorized",
                },
              ],
            },
          ],
          deviceCount: 1,
        }),
      ),
      renameDevice: vi.fn((_id: string, nextLabel: string) => {
        currentLabel = nextLabel;
        return JSON.stringify({ ok: true });
      }),
      syncDeviceEndpointState: vi.fn(() => JSON.stringify({ ok: true })),
    };
    vi.stubGlobal("window", {
      __confluaAndroidShell: shell,
      addEventListener: (type: string, fn: (event: Event) => void) => {
        const set = listeners.get(type) ?? new Set();
        set.add(fn);
        listeners.set(type, set);
      },
      removeEventListener: (type: string, fn: (event: Event) => void) => {
        listeners.get(type)?.delete(fn);
      },
    });

    expect(canSyncAndroidDeviceEndpointState()).toBe(true);
    const activeLabel = computed(() => getAndroidShellInfo()?.devices?.[0]?.label);
    expect(activeLabel.value).toBe("Old Name");

    renameAndroidDevice("dev-1", "Studio Desk");
    expect(activeLabel.value).toBe("Studio Desk");

    const off = onAndroidDeviceActionResult(() => {});
    currentLabel = "Updated By Native";
    for (const fn of listeners.get(ANDROID_DEVICE_ACTION_RESULT_EVENT) ?? []) {
      fn({ detail: { action: "connect", ok: true } } as CustomEvent);
    }
    expect(activeLabel.value).toBe("Updated By Native");
    off();
  });

  it("exposes V5 local hub bridge methods, falls back safely on V4, and handles preference change events", () => {
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ apiVersion: 4, platform: "android", devices: [] }),
      },
    });
    expect(canOpenAndroidLocalHub()).toBe(false);
    expect(openAndroidConnections()).toBe(false);
    expect(openAndroidConnectionsWithNotice("pc-1", "device_offline", "Offline")).toBe(false);
    expect(openAndroidClientSettings()).toBe(false);

    const openConnections = vi.fn();
    const openConnectionsWithNotice = vi.fn();
    const openClientSettings = vi.fn();
    const listeners = new Map<string, Set<(event: Event) => void>>();
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ apiVersion: 5, platform: "android", devices: [] }),
        openConnections,
        openConnectionsWithNotice,
        openClientSettings,
      },
      addEventListener: (type: string, fn: (event: Event) => void) => {
        const set = listeners.get(type) ?? new Set();
        set.add(fn);
        listeners.set(type, set);
      },
      removeEventListener: (type: string, fn: (event: Event) => void) => {
        listeners.get(type)?.delete(fn);
      },
    });

    expect(canOpenAndroidLocalHub()).toBe(true);
    expect(openAndroidConnections()).toBe(true);
    expect(openConnections).toHaveBeenCalledTimes(1);
    expect(openAndroidConnectionsWithNotice("pc-1", "device_offline", "PC offline")).toBe(true);
    expect(openConnectionsWithNotice).toHaveBeenCalledWith("pc-1", "device_offline", "PC offline");
    expect(openAndroidClientSettings()).toBe(true);
    expect(openClientSettings).toHaveBeenCalledTimes(1);

    const received: unknown[] = [];
    const off = onAndroidClientPreferencesChanged((detail) => received.push(detail));
    const payload = {
      theme: "dark" as const,
      language: "en" as const,
      locale: "en" as const,
      autoReadAloud: true,
      deviceLabel: "  Pixel Fold  ",
    };
    for (const fn of listeners.get(ANDROID_CLIENT_PREFERENCES_CHANGED_EVENT) ?? []) {
      fn({ detail: JSON.stringify(payload) } as CustomEvent);
    }
    expect(received).toEqual([
      {
        theme: "dark",
        language: "en",
        locale: "en",
        autoReadAloud: true,
        deviceLabel: "Pixel Fold",
      },
    ]);
    expect(parseAndroidClientPreferencesChanged(null)).toBeNull();
    off();
    expect(listeners.get(ANDROID_CLIENT_PREFERENCES_CHANGED_EVENT)?.size).toBe(0);

    // Desktop pywebview ignores V5 Android local hub hooks
    vi.stubGlobal("window", {
      pywebview: {},
      __confluaAndroidShell: {
        openConnections,
        openConnectionsWithNotice,
        openClientSettings,
      },
    });
    expect(canOpenAndroidLocalHub()).toBe(false);
    expect(openAndroidConnections()).toBe(false);
  });

  it("resolves device identity and signing methods on Android shell and handles missing or invalid hooks safely", () => {
    const getDeviceIdentity = vi.fn(() =>
      JSON.stringify({
        deviceId: "and-1234abcd5678ef90",
        keyAlgorithm: "ecdsa-p256",
        publicKey: "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEtest",
      }),
    );
    const signDevicePairingProof = vi.fn(() =>
      JSON.stringify({
        deviceId: "and-1234abcd5678ef90",
        keyAlgorithm: "ecdsa-p256",
        publicKey: "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEtest",
        issuedAt: "2026-12-12T11:45:00Z",
        signature: "MEUCIQDsig",
      }),
    );
    const signDeviceAuthChallenge = vi.fn(() =>
      JSON.stringify({
        deviceId: "and-1234abcd5678ef90",
        signature: "MEQCIAauthsig",
      }),
    );

    // Pure H5 browser or shell without native identity hooks returns null
    vi.stubGlobal("window", {});
    expect(getAndroidDeviceIdentity()).toBeNull();
    expect(signAndroidDevicePairingProof("pc-01", "gate", "2026-12-12T11:45:00Z")).toBeNull();
    expect(signAndroidDeviceAuthChallenge("chl_1", "nonce_1", "pc-01", "gate")).toBeNull();

    // Missing apiVersion in shellInfo defaults to current contract 6 (not legacy 4)
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ platform: "android", devices: [] }),
        getDeviceIdentity,
        signDevicePairingProof,
        signDeviceAuthChallenge,
      },
    });
    expect(getAndroidShellInfo()?.apiVersion).toBe(6);
    expect(getAndroidDeviceIdentity()).toEqual({
      deviceId: "and-1234abcd5678ef90",
      keyAlgorithm: "ecdsa-p256",
      publicKey: "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEtest",
    });
    expect(signAndroidDevicePairingProof("pc-01", "gate", "2026-12-12T11:45:00Z")).toEqual({
      deviceId: "and-1234abcd5678ef90",
      keyAlgorithm: "ecdsa-p256",
      publicKey: "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEtest",
      issuedAt: "2026-12-12T11:45:00Z",
      signature: "MEUCIQDsig",
    });
    expect(signDevicePairingProof).toHaveBeenCalledWith("pc-01", "gate", "2026-12-12T11:45:00Z");
    expect(signAndroidDeviceAuthChallenge("chl_1", "nonce_1", "pc-01", "lan")).toEqual({
      deviceId: "and-1234abcd5678ef90",
      signature: "MEQCIAauthsig",
    });
    expect(signDeviceAuthChallenge).toHaveBeenCalledWith("chl_1", "nonce_1", "pc-01", "lan");

    // Malformed payloads or exceptions return null safely
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ apiVersion: 6, platform: "android", devices: [] }),
        getDeviceIdentity: () => "{bad json",
        signDevicePairingProof: () => {
          throw new Error("keystore locked");
        },
        signDeviceAuthChallenge: () => JSON.stringify({ deviceId: "and-1", signature: "" }),
      },
    });
    expect(getAndroidDeviceIdentity()).toBeNull();
    expect(signAndroidDevicePairingProof("pc-01", "gate", "2026-12-12T11:45:00Z")).toBeNull();
    expect(signAndroidDeviceAuthChallenge("chl_1", "nonce_1", "pc-01", "gate")).toBeNull();

    // Desktop pywebview ignores Android identity hooks
    vi.stubGlobal("window", {
      pywebview: {},
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ apiVersion: 6, platform: "android", devices: [] }),
        getDeviceIdentity,
      },
    });
    expect(getAndroidDeviceIdentity()).toBeNull();
  });
});
