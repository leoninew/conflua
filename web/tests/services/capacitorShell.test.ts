import { afterEach, describe, expect, it, vi } from "vitest";
import { computed } from "vue";

import {
  ANDROID_CLIENT_PREFERENCES_CHANGED_EVENT,
  ANDROID_DEVICE_PROJECT_SWITCH_RESULT_EVENT,
  ANDROID_DEVICE_STATUSES_CHANGED_EVENT,
  canOpenAndroidLocalHub,
  canSyncAndroidDeviceEndpointState,
  canUseAndroidDeviceProjects,
  connectAndroidDeviceProject,
  getAndroidClientPreferences,
  getAndroidDeviceIdentity,
  getAndroidDeviceProjectsIndex,
  getAndroidShellInfo,
  isAndroidShell,
  notifyAndroidAppReady,
  onAndroidClientPreferencesChanged,
  onAndroidDeviceProjectSwitchResult,
  onAndroidDeviceStatusesChanged,
  openAndroidClientSettings,
  openAndroidConnections,
  openAndroidConnectionsWithNotice,
  parseAndroidClientPreferencesChanged,
  parseAndroidDeviceProjectSwitchResult,
  parseAndroidDeviceStatusesChanged,
  probeAndroidDeviceStatuses,
  signAndroidDeviceAuthChallenge,
  signAndroidDevicePairingProof,
  syncAndroidClientPreferences,
  syncAndroidDeviceEndpointState,
  syncAndroidDeviceProjects,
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
    expect(canOpenAndroidLocalHub()).toBe(false);
    expect(canSyncAndroidDeviceEndpointState()).toBe(false);
    expect(notifyAndroidAppReady()).toBe(false);
  });

  it("ignores an Android hook in a desktop WebView", () => {
    vi.stubGlobal("window", {
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
      __confluaAndroidShell: { getShellInfo: () => JSON.stringify({ platform: "android" }) },
    });
    expect(isAndroidShell()).toBe(false);
    expect(getAndroidShellInfo()).toBeNull();
  });

  it("returns false or null when native hooks throw or return malformed JSON and notifies readiness", () => {
    const notifyAppReady = vi.fn();
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo() {
          return "{broken json";
        },
        syncClientPreferences() {
          throw new Error("sync failed");
        },
        notifyAppReady,
      },
    });
    expect(isAndroidShell()).toBe(true);
    expect(getAndroidShellInfo()).toBeNull();
    expect(
      syncAndroidClientPreferences({
        theme: "system",
        language: "system",
        locale: "zh-CN",
        autoReadAloud: false,
        deviceLabel: "",
      }),
    ).toBe(false);
    expect(notifyAndroidAppReady()).toBe(true);
    expect(notifyAppReady).toHaveBeenCalledTimes(1);
  });

  it("reads clientPreferences from shellInfo and syncs clientPreferences via v6 bridge", () => {
    const syncClientPreferences = vi.fn();
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo: () =>
          JSON.stringify({
            apiVersion: 6,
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

    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ platform: "android" }),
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
    ).toBe(false);
  });

  it("parses shellInfo, syncs endpoint state, and invalidates computed getAndroidShellInfo on updates", () => {
    let currentLabel = "Old Name";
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
    const listeners = new Map<string, Set<(event: Event) => void>>();
    const shell = {
      getShellInfo: vi.fn(() =>
        JSON.stringify({
          apiVersion: 6,
          platform: "android",
          appVersion: "1.5.0",
          deviceLabel: "Pixel 9",
          defaultBootstrapOrigin: "https://conflua.preflite.cn",
          activeDeviceId: "dev-1",
          activeEndpointId: "ep-lan",
          devices: [
            {
              id: "dev-1",
              serverDeviceId: "pc-studio-01",
              label: currentLabel,
              labelCustomized: true,
              lastUsedAt: 1700000001,
              endpoints: [endpointLan, endpointGate],
            },
          ],
          deviceCount: 1,
          canScanQr: false,
        }),
      ),
      syncDeviceEndpointState: vi.fn(
        (_mode: string, _origin: string, _id: string, label: string) => {
          if (label) {
            currentLabel = label;
          }
          return JSON.stringify({ ok: true });
        },
      ),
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

    expect(
      syncAndroidDeviceEndpointState(
        "lan",
        "http://192.168.1.20:9082",
        "pc-studio-01",
        "Studio Desk",
        "authorized",
      ).ok,
    ).toBe(true);
    expect(activeLabel.value).toBe("Studio Desk");

    const off = onAndroidClientPreferencesChanged(() => {});
    currentLabel = "Updated By Native";
    for (const fn of listeners.get(ANDROID_CLIENT_PREFERENCES_CHANGED_EVENT) ?? []) {
      fn({
        detail: {
          theme: "dark",
          language: "en",
          locale: "en",
          autoReadAloud: false,
          deviceLabel: "Pixel 9",
        },
      } as CustomEvent);
    }
    expect(activeLabel.value).toBe("Updated By Native");
    off();
  });

  it("exposes local hub bridge methods and handles preference change events", () => {
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ apiVersion: 6, platform: "android", devices: [] }),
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
        getShellInfo: () => JSON.stringify({ apiVersion: 6, platform: "android", devices: [] }),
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

    // Tauri desktop shell ignores Android local hub hooks
    vi.stubGlobal("window", {
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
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

    // Missing apiVersion in shellInfo defaults to current contract 6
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

    // Tauri desktop shell ignores Android identity hooks
    vi.stubGlobal("window", {
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ apiVersion: 6, platform: "android", devices: [] }),
        getDeviceIdentity,
      },
    });
    expect(getAndroidDeviceIdentity()).toBeNull();
  });

  it("handles Android device project index bridge and degrades gracefully on older shells", () => {
    // Older Android shell without the 3 new project shuttle methods
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ apiVersion: 6, platform: "android", devices: [] }),
      },
    });
    expect(canUseAndroidDeviceProjects()).toBe(false);
    expect(
      syncAndroidDeviceProjects("dev-1", [
        {
          id: "r1",
          name: "Conflua",
          workspacePath: "/work/conflua",
          repositoryKey: "github.com/preflite/conflua",
        },
      ]),
    ).toEqual({ ok: false, error: "unavailable" });
    expect(getAndroidDeviceProjectsIndex()).toBeNull();
    expect(connectAndroidDeviceProject("dev-2", "r2", "github.com/preflite/conflua")).toEqual({
      ok: false,
      error: "unavailable",
    });

    const syncDeviceProjects = vi.fn(() => JSON.stringify({ ok: true }));
    const getDeviceProjectsIndex = vi.fn(() =>
      JSON.stringify({
        ok: true,
        devices: [
          {
            deviceId: "dev-1",
            serverDeviceId: "pc-1",
            label: "Home PC",
            isActive: true,
            projects: [
              {
                id: "r1",
                name: "Conflua",
                workspacePath: "D:/work/conflua",
                repositoryKey: "github.com/preflite/conflua",
              },
              { id: "r-invalid", name: "NoRepo", workspacePath: "D:/tmp", repositoryKey: "" },
            ],
          },
        ],
      }),
    );
    const connectDeviceProject = vi.fn(() =>
      JSON.stringify({ ok: true, pending: true, requestId: "device-req-1" }),
    );
    const listeners = new Map<string, Set<(event: Event) => void>>();
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ apiVersion: 6, platform: "android", devices: [] }),
        syncDeviceProjects,
        getDeviceProjectsIndex,
        connectDeviceProject,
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

    expect(canUseAndroidDeviceProjects()).toBe(true);
    expect(
      syncAndroidDeviceProjects("dev-1", [
        {
          id: "r1",
          name: "Conflua",
          workspacePath: "D:/work/conflua",
          repositoryKey: "github.com/preflite/conflua",
        },
        { id: "r-empty", name: "Local", workspacePath: "D:/local", repositoryKey: "  " },
      ]),
    ).toEqual({ ok: true });
    expect(syncDeviceProjects).toHaveBeenCalledWith(
      "dev-1",
      JSON.stringify([
        {
          id: "r1",
          name: "Conflua",
          workspacePath: "D:/work/conflua",
          repositoryKey: "github.com/preflite/conflua",
        },
      ]),
    );

    expect(getAndroidDeviceProjectsIndex()).toEqual({
      ok: true,
      devices: [
        {
          deviceId: "dev-1",
          serverDeviceId: "pc-1",
          label: "Home PC",
          isActive: true,
          projects: [
            {
              id: "r1",
              name: "Conflua",
              workspacePath: "D:/work/conflua",
              repositoryKey: "github.com/preflite/conflua",
            },
          ],
        },
      ],
    });

    expect(connectAndroidDeviceProject("dev-2", "r2", "github.com/preflite/conflua")).toEqual({
      ok: true,
      pending: true,
      requestId: "device-req-1",
    });
    expect(connectDeviceProject).toHaveBeenCalledWith("dev-2", "r2", "github.com/preflite/conflua");

    const events: unknown[] = [];
    const off = onAndroidDeviceProjectSwitchResult((detail) => events.push(detail));
    for (const fn of listeners.get(ANDROID_DEVICE_PROJECT_SWITCH_RESULT_EVENT) ?? []) {
      fn({
        detail: {
          requestId: "device-req-1",
          ok: false,
          deviceId: "dev-2",
          error: "device_offline",
          message: "Offline",
        },
      } as CustomEvent);
    }
    expect(events).toEqual([
      {
        requestId: "device-req-1",
        ok: false,
        deviceId: "dev-2",
        error: "device_offline",
        message: "Offline",
      },
    ]);
    expect(parseAndroidDeviceProjectSwitchResult(null)).toBeNull();
    off();
    expect(listeners.get(ANDROID_DEVICE_PROJECT_SWITCH_RESULT_EVENT)?.size).toBe(0);
  });

  it("parses Android device liveStatus, triggers passive status probe, and subscribes to status events", () => {
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ apiVersion: 6, platform: "android", devices: [] }),
      },
    });
    expect(probeAndroidDeviceStatuses()).toBe(false);

    const listeners = new Map<string, Set<(event: Event) => void>>();
    const probeDeviceStatuses = vi.fn(() => JSON.stringify({ ok: true }));
    const getDeviceProjectsIndex = vi.fn(() =>
      JSON.stringify({
        ok: true,
        devices: [
          {
            deviceId: "dev-1",
            serverDeviceId: "pc-1",
            label: "Home PC",
            isActive: false,
            liveStatus: "offline",
            projects: [],
          },
          {
            deviceId: "dev-2",
            serverDeviceId: "pc-2",
            label: "Lab PC",
            isActive: false,
            liveStatus: "bogus",
            projects: [],
          },
        ],
      }),
    );
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ apiVersion: 6, platform: "android", devices: [] }),
        getDeviceProjectsIndex,
        probeDeviceStatuses,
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

    expect(getAndroidDeviceProjectsIndex()).toEqual({
      ok: true,
      devices: [
        {
          deviceId: "dev-1",
          serverDeviceId: "pc-1",
          label: "Home PC",
          isActive: false,
          liveStatus: "offline",
          projects: [],
        },
        {
          deviceId: "dev-2",
          serverDeviceId: "pc-2",
          label: "Lab PC",
          isActive: false,
          projects: [],
        },
      ],
    });
    expect(probeAndroidDeviceStatuses()).toBe(true);
    expect(probeDeviceStatuses).toHaveBeenCalledTimes(1);

    const statusEvents: unknown[] = [];
    const off = onAndroidDeviceStatusesChanged((detail) => statusEvents.push(detail));
    for (const fn of listeners.get(ANDROID_DEVICE_STATUSES_CHANGED_EVENT) ?? []) {
      fn({
        detail: JSON.stringify({
          statuses: { "dev-1": "offline", "dev-2": "checking", "dev-3": "invalid", " ": "online" },
        }),
      } as CustomEvent);
    }
    expect(statusEvents).toEqual([
      {
        statuses: { "dev-1": "offline", "dev-2": "checking" },
      },
    ]);
    expect(parseAndroidDeviceStatusesChanged({})).toBeNull();
    off();
    expect(listeners.get(ANDROID_DEVICE_STATUSES_CHANGED_EVENT)?.size).toBe(0);
  });
});
