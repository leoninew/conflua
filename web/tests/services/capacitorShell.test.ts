import { afterEach, describe, expect, it, vi } from "vitest";

import {
  ANDROID_GATEWAY_SWITCH_RESULT_EVENT,
  addAndroidGateway,
  canManageAndroidGatewaysInline,
  canOpenAndroidGatewayManager,
  canOpenAndroidServerSwitcher,
  consumeAndroidInitialDeviceSelection,
  getAndroidShellInfo,
  isAndroidShell,
  notifyAndroidAppReady,
  openAndroidGatewayManager,
  openAndroidServerSwitcher,
  parseAndroidGatewaySwitchResult,
  reloadAndroidGateway,
  removeAndroidGateway,
  renameAndroidGateway,
  reportAndroidHostLabel,
  restoreAndroidDefaultGateway,
  selectAndroidGateway,
  subscribeAndroidGatewaySwitchResult,
  syncAndroidAppearance,
} from "@/services/capacitorShell";

describe("Android shell bridge", () => {
  afterEach(() => vi.unstubAllGlobals());

  it.each([
    ["without window", undefined],
    ["in a browser", {}],
    ["with a non-callable hook", { __confluaAndroidShell: { openServerSwitcher: true } }],
    ["in Capacitor without the hook", { Capacitor: { isNativePlatform: () => true } }],
  ])("is unavailable %s", (_label, browserWindow) => {
    vi.stubGlobal("window", browserWindow);
    expect(isAndroidShell()).toBe(false);
    expect(canOpenAndroidGatewayManager()).toBe(false);
    expect(canOpenAndroidServerSwitcher()).toBe(false);
    expect(openAndroidServerSwitcher()).toBe(false);
    expect(openAndroidGatewayManager("add")).toBe(false);
    expect(getAndroidShellInfo()).toBeNull();
    expect(syncAndroidAppearance("dark", "zh-CN")).toBe(false);
    expect(reportAndroidHostLabel("WORK-DESK")).toBe(false);
    expect(canManageAndroidGatewaysInline()).toBe(false);
  });

  it("invokes the legacy zero-argument hook with the native shell as its receiver", () => {
    const shell = { openServerSwitcher: vi.fn() };
    vi.stubGlobal("window", { __confluaAndroidShell: shell });
    expect(isAndroidShell()).toBe(true);
    expect(canOpenAndroidGatewayManager()).toBe(true);
    expect(openAndroidGatewayManager("list")).toBe(true);
    expect(shell.openServerSwitcher.mock.calls).toEqual([[]]);
    expect(shell.openServerSwitcher.mock.contexts).toEqual([shell]);
  });

  it("falls back to legacy openHostManager and parses legacy V2 activeHost gracefully", () => {
    const shell = {
      openServerSwitcher: vi.fn(),
      openHostManager: vi.fn(),
      syncAppearance: vi.fn(),
      reportHostLabel: vi.fn(),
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
    expect(canOpenAndroidGatewayManager()).toBe(true);
    expect(openAndroidGatewayManager("add")).toBe(true);
    expect(shell.openHostManager).toHaveBeenCalledWith("add");
    expect(shell.openServerSwitcher).not.toHaveBeenCalled();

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

    expect(reportAndroidHostLabel("  WORK-DESK-01  ")).toBe(true);
    expect(shell.reportHostLabel).toHaveBeenCalledWith("WORK-DESK-01");
    expect(reportAndroidHostLabel("   ")).toBe(false);
    expect(canManageAndroidGatewaysInline()).toBe(false);
  });

  it("supports V3 pure-gateway getShellInfo, openGatewayManager, and inline CRUD mutations", () => {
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
      openGatewayManager: vi.fn(),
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
    expect(openAndroidGatewayManager("list")).toBe(true);
    expect(shell.openGatewayManager).toHaveBeenCalledWith("list");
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
    const open = vi.fn();
    const openGatewayManager = vi.fn();
    vi.stubGlobal("window", {
      pywebview: {},
      __confluaAndroidShell: { openServerSwitcher: open, openGatewayManager },
    });
    expect(isAndroidShell()).toBe(false);
    expect(canOpenAndroidGatewayManager()).toBe(false);
    expect(openAndroidServerSwitcher()).toBe(false);
    expect(openAndroidGatewayManager("add")).toBe(false);
    expect(open).not.toHaveBeenCalled();
    expect(openGatewayManager).not.toHaveBeenCalled();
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

  it("returns false or null when native hooks throw or return malformed JSON", () => {
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        openGatewayManager() {
          throw new Error("Activity unavailable");
        },
        getShellInfo() {
          return "{broken json";
        },
        syncAppearance() {
          throw new Error("sync failed");
        },
        reportHostLabel() {
          throw new Error("report failed");
        },
      },
    });
    expect(canOpenAndroidGatewayManager()).toBe(true);
    expect(openAndroidGatewayManager("list")).toBe(false);
    expect(getAndroidShellInfo()).toBeNull();
    expect(syncAndroidAppearance("system", "zh-CN")).toBe(false);
    expect(reportAndroidHostLabel("WORK")).toBe(false);
    expect(consumeAndroidInitialDeviceSelection()).toBe(false);
    expect(notifyAndroidAppReady()).toBe(false);
  });

  it("consumes Android cold-start device selection and notifies readiness", () => {
    let pending = true;
    const notifyAppReady = vi.fn();
    const consumeInitialDeviceSelection = vi.fn(() => {
      const value = pending;
      pending = false;
      return value;
    });
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ platform: "android" }),
        consumeInitialDeviceSelection,
        notifyAppReady,
      },
    });

    expect(consumeAndroidInitialDeviceSelection()).toBe(true);
    expect(consumeAndroidInitialDeviceSelection()).toBe(false);
    expect(notifyAndroidAppReady()).toBe(true);
    expect(notifyAppReady).toHaveBeenCalledTimes(1);
  });
});
