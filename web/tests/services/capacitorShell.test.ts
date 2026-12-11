import { afterEach, describe, expect, it, vi } from "vitest";

import {
  ANDROID_GATEWAY_SWITCH_RESULT_EVENT,
  addAndroidGateway,
  canManageAndroidGatewaysInline,
  consumeAndroidPendingConnectionsLanding,
  getAndroidClientPreferences,
  getAndroidShellInfo,
  isAndroidShell,
  notifyAndroidAppReady,
  parseAndroidGatewaySwitchResult,
  reloadAndroidGateway,
  removeAndroidGateway,
  renameAndroidGateway,
  restoreAndroidDefaultGateway,
  selectAndroidGateway,
  subscribeAndroidGatewaySwitchResult,
  syncAndroidAppearance,
  syncAndroidClientPreferences,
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
    expect(canManageAndroidGatewaysInline()).toBe(false);
    expect(consumeAndroidPendingConnectionsLanding()).toBe(false);
    expect(notifyAndroidAppReady()).toBe(false);
  });

  it("parses legacy V2 activeHost gracefully and forwards appearance", () => {
    const shell = {
      syncAppearance: vi.fn(),
      getShellInfo: vi.fn(() =>
        JSON.stringify({
          apiVersion: 2,
          platform: "android",
          appVersion: "1.2.0",
          deviceLabel: "Conflua Android (Pixel 9)",
          defaultGateOrigin: "https://conflua.preflite.cn",
          activeHost: {
            id: "host-1",
            label: "HOME-PC",
            mode: "lan",
            origin: "http://192.168.1.20:9082",
          },
          hostCount: 3,
          canScanQr: false,
        }),
      ),
    };
    vi.stubGlobal("window", { __confluaAndroidShell: shell });

    expect(isAndroidShell()).toBe(true);
    expect(getAndroidShellInfo()).toEqual({
      apiVersion: 2,
      platform: "android",
      appVersion: "1.2.0",
      deviceLabel: "Conflua Android (Pixel 9)",
      defaultGatewayOrigin: "https://conflua.preflite.cn",
      activeGateway: {
        id: "host-1",
        label: "HOME-PC",
        origin: "http://192.168.1.20:9082",
      },
      gatewayCount: 3,
      canScanQr: false,
    });

    expect(syncAndroidAppearance("dark", "en")).toBe(true);
    expect(shell.syncAppearance).toHaveBeenCalledWith("dark", "en");
    expect(canManageAndroidGatewaysInline()).toBe(false);
  });

  it("supports V3 pure-gateway getShellInfo and inline CRUD mutations", () => {
    const updatedInfo = {
      apiVersion: 3,
      platform: "android",
      appVersion: "1.4.0",
      deviceLabel: "Conflua Android from Pixel 9",
      defaultGatewayOrigin: "https://conflua.preflite.cn",
      activeGateway: {
        id: "gw-1",
        label: "Team Gate",
        origin: "https://gate.team.example",
        lastUsedAt: 1700000000,
        labelCustomized: true,
      },
      gateways: [
        {
          id: "gw-1",
          label: "Team Gate",
          origin: "https://gate.team.example",
          lastUsedAt: 1700000000,
          labelCustomized: true,
        },
      ],
      gatewayCount: 1,
      canScanQr: false,
    };
    const shell = {
      getShellInfo: vi.fn(() => JSON.stringify(updatedInfo)),
      addGateway: vi.fn(() =>
        JSON.stringify({ ok: true, gateway: updatedInfo.activeGateway, shellInfo: updatedInfo }),
      ),
      selectGateway: vi.fn(() => JSON.stringify({ ok: true, shellInfo: updatedInfo })),
      renameGateway: vi.fn(() => JSON.stringify({ ok: true, shellInfo: updatedInfo })),
      removeGateway: vi.fn(() => JSON.stringify({ ok: false, error: "cannot_remove_active" })),
      restoreDefaultGateway: vi.fn(() => JSON.stringify({ ok: true, shellInfo: updatedInfo })),
    };
    vi.stubGlobal("window", { __confluaAndroidShell: shell });

    expect(canManageAndroidGatewaysInline()).toBe(true);
    expect(getAndroidShellInfo()).toEqual(updatedInfo);

    const added = addAndroidGateway("https://gate.team.example", "Team Gate", true);
    expect(added).toEqual({
      ok: true,
      gateway: updatedInfo.activeGateway,
      shellInfo: updatedInfo,
    });
    expect(shell.addGateway).toHaveBeenCalledWith("https://gate.team.example", "Team Gate", true);
    expect(selectAndroidGateway("gw-1").ok).toBe(true);
    expect(renameAndroidGateway("gw-1", "Renamed Gate").ok).toBe(true);
    expect(removeAndroidGateway("gw-1")).toEqual({
      ok: false,
      error: "cannot_remove_active",
    });
    expect(restoreAndroidDefaultGateway(false).ok).toBe(true);
    expect(shell.restoreDefaultGateway).toHaveBeenCalledWith(false);
  });

  it("supports stayOnConnections for both addAndroidGateway and selectAndroidGateway with fallback", () => {
    const addGateway = vi.fn(() => JSON.stringify({ ok: true }));
    const addGatewayAndStayOnConnections = vi.fn(() =>
      JSON.stringify({ ok: true, pending: true, requestId: "req-add-stay-1" }),
    );
    const selectGateway = vi.fn(() => JSON.stringify({ ok: true }));
    const selectGatewayAndStayOnConnections = vi.fn(() =>
      JSON.stringify({ ok: true, pending: true, requestId: "req-select-stay-1" }),
    );
    let pendingLanding = true;
    const consumePendingConnectionsLanding = vi.fn(() => {
      const value = pendingLanding;
      pendingLanding = false;
      return value;
    });
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ platform: "android" }),
        addGateway,
        addGatewayAndStayOnConnections,
        selectGateway,
        selectGatewayAndStayOnConnections,
        consumePendingConnectionsLanding,
      },
    });

    expect(
      addAndroidGateway("https://gate.team.example", "Team Gate", true, {
        stayOnConnections: true,
      }),
    ).toEqual({
      ok: true,
      pending: true,
      requestId: "req-add-stay-1",
    });
    expect(addGatewayAndStayOnConnections).toHaveBeenCalledWith(
      "https://gate.team.example",
      "Team Gate",
      true,
    );
    expect(addGateway).not.toHaveBeenCalled();

    expect(selectAndroidGateway("gw-2", { stayOnConnections: true })).toEqual({
      ok: true,
      pending: true,
      requestId: "req-select-stay-1",
    });
    expect(selectGatewayAndStayOnConnections).toHaveBeenCalledWith("gw-2");
    expect(selectGateway).not.toHaveBeenCalled();

    expect(consumeAndroidPendingConnectionsLanding()).toBe(true);
    expect(consumeAndroidPendingConnectionsLanding()).toBe(false);

    // Falls back to addGateway/selectGateway when stayOnConnections hooks are absent
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ platform: "android" }),
        addGateway,
        selectGateway,
      },
    });
    expect(
      addAndroidGateway("https://gate.team.example", "Team Gate", true, {
        stayOnConnections: true,
      }),
    ).toEqual({ ok: true });
    expect(addGateway).toHaveBeenCalledWith("https://gate.team.example", "Team Gate", true);
    expect(selectAndroidGateway("gw-3", { stayOnConnections: true })).toEqual({ ok: true });
    expect(selectGateway).toHaveBeenCalledWith("gw-3");
    expect(consumeAndroidPendingConnectionsLanding()).toBe(false);
  });

  it("parses pending async gateway switch responses and subscribes to switch result events", () => {
    const shell = {
      selectGateway: vi.fn(() =>
        JSON.stringify({
          ok: true,
          pending: true,
          requestId: "req-42",
          gateway: { id: "gw-2", label: "Offline Gate", origin: "https://down.example" },
        }),
      ),
    };
    const listeners = new Map<string, Set<(event: Event) => void>>();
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

    expect(selectAndroidGateway("gw-2")).toEqual({
      ok: true,
      pending: true,
      requestId: "req-42",
      gateway: { id: "gw-2", label: "Offline Gate", origin: "https://down.example" },
    });

    const received: unknown[] = [];
    const unsubscribe = subscribeAndroidGatewaySwitchResult((detail) => {
      received.push(detail);
    });
    const payload = {
      requestId: "req-42",
      id: "gw-2",
      origin: "https://down.example",
      ok: false,
      error: "gateway_timeout",
      message: "Connection timed out",
    };
    for (const handler of listeners.get(ANDROID_GATEWAY_SWITCH_RESULT_EVENT) ?? []) {
      handler({ detail: payload } as CustomEvent);
    }
    expect(received).toEqual([payload]);
    expect(parseAndroidGatewaySwitchResult(JSON.stringify(payload))).toEqual(payload);
    expect(parseAndroidGatewaySwitchResult("{bad json")).toBeNull();
    unsubscribe();
    expect(listeners.get(ANDROID_GATEWAY_SWITCH_RESULT_EVENT)?.size).toBe(0);
  });

  it("ignores an Android hook in a desktop WebView", () => {
    vi.stubGlobal("window", {
      pywebview: {},
      __confluaAndroidShell: { getShellInfo: () => JSON.stringify({ platform: "android" }) },
    });
    expect(isAndroidShell()).toBe(false);
    expect(getAndroidShellInfo()).toBeNull();
  });

  it("reloads the active Android gateway via native hook or falls back to window.location.reload", () => {
    const nativeReload = vi.fn();
    const locationReload = vi.fn();
    vi.stubGlobal("window", {
      __confluaAndroidShell: { reloadGateway: nativeReload },
      location: { reload: locationReload },
    });
    expect(reloadAndroidGateway()).toBe(true);
    expect(nativeReload).toHaveBeenCalledTimes(1);
    expect(locationReload).not.toHaveBeenCalled();

    vi.stubGlobal("window", {
      __confluaAndroidShell: {},
      location: { reload: locationReload },
    });
    expect(reloadAndroidGateway()).toBe(true);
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
    expect(consumeAndroidPendingConnectionsLanding()).toBe(false);
    expect(notifyAndroidAppReady()).toBe(true);
    expect(notifyAppReady).toHaveBeenCalledTimes(1);
  });

  it("reads clientPreferences from shellInfo and syncs clientPreferences with fallback to syncAppearance", () => {
    const syncClientPreferences = vi.fn();
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo: () =>
          JSON.stringify({
            apiVersion: 3,
            platform: "android",
            appVersion: "0.136.0",
            deviceLabel: "Conflua Android",
            activeGateway: null,
            gatewayCount: 1,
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
});
