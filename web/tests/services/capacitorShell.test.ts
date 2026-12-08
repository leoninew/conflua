import { afterEach, describe, expect, it, vi } from "vitest";

import {
  addAndroidHost,
  canManageAndroidHostsInline,
  canOpenAndroidServerSwitcher,
  getAndroidShellInfo,
  isAndroidShell,
  openAndroidHostManager,
  openAndroidServerSwitcher,
  removeAndroidHost,
  renameAndroidHost,
  reportAndroidHostLabel,
  selectAndroidHost,
  setAndroidGateOrigin,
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
    expect(canOpenAndroidServerSwitcher()).toBe(false);
    expect(openAndroidServerSwitcher()).toBe(false);
    expect(openAndroidHostManager("manage")).toBe(false);
    expect(getAndroidShellInfo()).toBeNull();
    expect(syncAndroidAppearance("dark", "zh-CN")).toBe(false);
    expect(reportAndroidHostLabel("WORK-DESK")).toBe(false);
  });

  it("invokes the legacy zero-argument hook with the native shell as its receiver", () => {
    const shell = { openServerSwitcher: vi.fn() };
    vi.stubGlobal("window", { __confluaAndroidShell: shell });
    expect(isAndroidShell()).toBe(true);
    expect(canOpenAndroidServerSwitcher()).toBe(true);
    expect(openAndroidServerSwitcher()).toBe(true);
    expect(shell.openServerSwitcher.mock.calls).toEqual([[]]);
    expect(shell.openServerSwitcher.mock.contexts).toEqual([shell]);
  });

  it("prefers V2 openHostManager with mode, parses JSON getShellInfo, and forwards appearance/label", () => {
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
    expect(canOpenAndroidServerSwitcher()).toBe(true);
    expect(openAndroidHostManager("manage")).toBe(true);
    expect(shell.openHostManager).toHaveBeenCalledWith("manage");
    expect(shell.openServerSwitcher).not.toHaveBeenCalled();

    expect(openAndroidServerSwitcher()).toBe(true);
    expect(shell.openHostManager).toHaveBeenLastCalledWith("switch");

    expect(getAndroidShellInfo()).toEqual({
      apiVersion: 2,
      platform: "android",
      appVersion: "1.2.0",
      deviceLabel: "Conflua Android (Pixel 9)",
      activeHost: {
        id: "host-1",
        label: "HOME-PC",
        mode: "lan",
        origin: "http://192.168.1.20:9082",
      },
      hostCount: 3,
      canScanQr: false,
    });

    expect(syncAndroidAppearance("dark", "en")).toBe(true);
    expect(shell.syncAppearance).toHaveBeenCalledWith("dark", "en");

    expect(reportAndroidHostLabel("  WORK-DESK-01  ")).toBe(true);
    expect(shell.reportHostLabel).toHaveBeenCalledWith("WORK-DESK-01");
    expect(reportAndroidHostLabel("   ")).toBe(false);
    expect(canManageAndroidHostsInline()).toBe(false);
  });

  it("supports incremental V2 gateOrigin, hosts list, and inline CRUD mutations", () => {
    const updatedInfo = {
      apiVersion: 2,
      platform: "android",
      appVersion: "1.3.0",
      deviceLabel: "Conflua Android (Pixel 9)",
      gateOrigin: "https://gate.team.example",
      defaultGateOrigin: "https://conflua.preflite.cn",
      activeHost: {
        id: "host-1",
        label: "WORK-PC",
        mode: "gate",
        origin: "https://gate.team.example",
        instanceId: "work-01",
      },
      hosts: [
        {
          id: "host-1",
          label: "WORK-PC",
          mode: "gate",
          origin: "https://gate.team.example",
          instanceId: "work-01",
          lastUsedAt: 1700000000,
          labelCustomized: true,
        },
      ],
      hostCount: 1,
      canScanQr: false,
    };
    const shell = {
      getShellInfo: vi.fn(() => JSON.stringify(updatedInfo)),
      setGateOrigin: vi.fn(() => JSON.stringify({ ok: true, shellInfo: updatedInfo })),
      addHost: vi.fn(() => JSON.stringify({ ok: true, shellInfo: updatedInfo })),
      selectHost: vi.fn(() => JSON.stringify({ ok: true, shellInfo: updatedInfo })),
      renameHost: vi.fn(() => JSON.stringify({ ok: true, shellInfo: updatedInfo })),
      removeHost: vi.fn(() => JSON.stringify({ ok: false, error: "cannot_remove_active" })),
    };
    vi.stubGlobal("window", { __confluaAndroidShell: shell });

    expect(canManageAndroidHostsInline()).toBe(true);
    expect(getAndroidShellInfo()).toEqual(updatedInfo);
    expect(setAndroidGateOrigin("https://gate.team.example", true)).toEqual({
      ok: true,
      shellInfo: updatedInfo,
    });
    expect(shell.setGateOrigin).toHaveBeenCalledWith("https://gate.team.example", true);
    expect(addAndroidHost("work-01", "WORK-PC", true).ok).toBe(true);
    expect(shell.addHost).toHaveBeenCalledWith("work-01", "WORK-PC", true);
    expect(selectAndroidHost("host-1").ok).toBe(true);
    expect(renameAndroidHost("host-1", "NEW-PC").ok).toBe(true);
    expect(removeAndroidHost("host-1")).toEqual({
      ok: false,
      error: "cannot_remove_active",
    });
  });

  it("ignores an Android hook in a desktop WebView", () => {
    const open = vi.fn();
    const openHostManager = vi.fn();
    vi.stubGlobal("window", {
      pywebview: {},
      __confluaAndroidShell: { openServerSwitcher: open, openHostManager },
    });
    expect(isAndroidShell()).toBe(false);
    expect(canOpenAndroidServerSwitcher()).toBe(false);
    expect(openAndroidServerSwitcher()).toBe(false);
    expect(openAndroidHostManager("add")).toBe(false);
    expect(open).not.toHaveBeenCalled();
    expect(openHostManager).not.toHaveBeenCalled();
  });

  it("returns false or null when native hooks throw or return malformed JSON", () => {
    vi.stubGlobal("window", {
      __confluaAndroidShell: {
        openServerSwitcher() {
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
    expect(canOpenAndroidServerSwitcher()).toBe(true);
    expect(openAndroidServerSwitcher()).toBe(false);
    expect(getAndroidShellInfo()).toBeNull();
    expect(syncAndroidAppearance("system", "zh-CN")).toBe(false);
    expect(reportAndroidHostLabel("WORK")).toBe(false);
  });
});
