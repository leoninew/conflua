import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { formatAppVersion } from "@/services/appMeta";
import {
  cancelAppUpdateDownload,
  checkForAppUpdate,
  downloadAppUpdate,
  initAppUpdate,
  installAppUpdate,
  openAppUpdateDownload,
  resetAppUpdateForTest,
  useAppUpdate,
} from "@/services/appUpdate";
import {
  APP_UPDATE_STATE_EVENT,
  hasActionableUpdate,
  parseAppUpdateSnapshot,
  type AppUpdateSnapshot,
} from "@/services/appUpdateTypes";
import { resetRemoteContextForTest } from "@/services/remoteContext";
import type * as desktopBridgeModule from "@/services/shell/desktopBridge";

const desktopBridgeMocks = vi.hoisted(() => ({
  bridge: undefined as desktopBridgeModule.DesktopShellBridge | undefined,
}));

vi.mock("@/services/shell/desktopBridge", async (importOriginal) => {
  const actual = await importOriginal<typeof desktopBridgeModule>();
  return {
    ...actual,
    getDesktopShellBridge: () =>
      typeof window !== "undefined" &&
      window.__confluaDesktopShell?.kind === "tauri" &&
      desktopBridgeMocks.bridge
        ? desktopBridgeMocks.bridge
        : actual.getDesktopShellBridge(),
  };
});

function makeSnapshot(overrides: Partial<AppUpdateSnapshot> = {}): AppUpdateSnapshot {
  return {
    platform: "android",
    status: "idle",
    currentVersion: "0.139.0",
    latestVersion: null,
    releaseTag: null,
    releaseName: null,
    releaseUrl: null,
    releaseNotes: null,
    publishedAt: null,
    assetName: null,
    assetSize: null,
    downloadedBytes: 0,
    totalBytes: null,
    progress: null,
    downloadedPath: null,
    canApplyInPlace: true,
    errorCode: null,
    errorMessage: null,
    checkedAt: null,
    ...overrides,
  };
}

function createEventWindow(extras: Record<string, unknown>) {
  const listeners = new Map<string, Set<(event: Event) => void>>();
  return {
    addEventListener(type: string, listener: (event: Event) => void) {
      let set = listeners.get(type);
      if (!set) {
        set = new Set();
        listeners.set(type, set);
      }
      set.add(listener);
    },
    removeEventListener(type: string, listener: (event: Event) => void) {
      listeners.get(type)?.delete(listener);
    },
    dispatchEvent(event: { type: string; detail?: unknown }) {
      const set = listeners.get(event.type);
      if (!set) {
        return true;
      }
      for (const listener of set) {
        listener(event as unknown as Event);
      }
      return true;
    },
    ...extras,
  };
}

describe("appUpdate service", () => {
  beforeEach(() => {
    resetAppUpdateForTest();
    resetRemoteContextForTest();
  });

  afterEach(() => {
    desktopBridgeMocks.bridge = undefined;
    resetAppUpdateForTest();
    resetRemoteContextForTest();
    vi.unstubAllGlobals();
  });

  it("parses valid snapshots and rejects malformed payloads", () => {
    const parsed = parseAppUpdateSnapshot(
      JSON.stringify(
        makeSnapshot({
          platform: "desktop",
          status: "available",
          latestVersion: "0.140.0",
          progress: 140,
        }),
      ),
    );
    expect(parsed).not.toBeNull();
    expect(parsed?.platform).toBe("desktop");
    expect(parsed?.progress).toBe(100);
    expect(hasActionableUpdate(parsed)).toBe(true);

    expect(parseAppUpdateSnapshot("not json")).toBeNull();
    expect(parseAppUpdateSnapshot({ platform: "ios", status: "idle" })).toBeNull();
    expect(parseAppUpdateSnapshot({ platform: "android", status: "unknown" })).toBeNull();
  });

  it("stays unavailable in plain browser without native update bridge", async () => {
    vi.stubGlobal("window", createEventWindow({}));
    const update = useAppUpdate();
    expect(update.available.value).toBe(false);
    expect(update.hasUpdate.value).toBe(false);
    expect(await checkForAppUpdate(true)).toBeNull();
    expect(await downloadAppUpdate()).toBeNull();
  });

  it("handles Android update discovery, download, progress events, cancel, and install", async () => {
    const availableSnap = makeSnapshot({
      platform: "android",
      status: "available",
      latestVersion: "0.140.0",
      releaseTag: "v0.140.0",
      releaseUrl: "https://github.com/leoninew/conflua/releases/tag/v0.140.0",
      assetName: "conflua-0.140.0-android.apk",
      assetSize: 4096,
    });
    const downloadingSnap = makeSnapshot({
      ...availableSnap,
      status: "downloading",
      downloadedBytes: 0,
      totalBytes: 4096,
      progress: 0,
    });
    const installingSnap = makeSnapshot({
      ...availableSnap,
      status: "installing",
      downloadedBytes: 4096,
      totalBytes: 4096,
      progress: 100,
    });

    const getAppUpdateState = vi.fn(() => JSON.stringify(makeSnapshot()));
    const checkForAppUpdateBridge = vi.fn(() => JSON.stringify(availableSnap));
    const downloadAppUpdateBridge = vi.fn(() => JSON.stringify(downloadingSnap));
    const cancelAppUpdateDownloadBridge = vi.fn(() => JSON.stringify(availableSnap));
    const installAppUpdateBridge = vi.fn(() => JSON.stringify(installingSnap));

    const win = createEventWindow({
      __confluaAndroidShell: {
        getShellInfo: () =>
          JSON.stringify({ apiVersion: 3, platform: "android", appVersion: "0.139.0" }),
        getAppUpdateState,
        checkForAppUpdate: checkForAppUpdateBridge,
        downloadAppUpdate: downloadAppUpdateBridge,
        cancelAppUpdateDownload: cancelAppUpdateDownloadBridge,
        installAppUpdate: installAppUpdateBridge,
      },
    });
    vi.stubGlobal("window", win);

    const update = useAppUpdate();
    initAppUpdate({ checkOnStartup: true, delayMs: 0 });
    expect(update.available.value).toBe(true);
    expect(checkForAppUpdateBridge).toHaveBeenCalledWith(false);
    expect(update.hasUpdate.value).toBe(true);
    expect(update.releaseUrl.value).toBe(
      "https://github.com/leoninew/conflua/releases/tag/v0.140.0",
    );

    await downloadAppUpdate();
    expect(update.state.value?.status).toBe("downloading");

    win.dispatchEvent({
      type: APP_UPDATE_STATE_EVENT,
      detail: makeSnapshot({
        ...availableSnap,
        status: "downloading",
        downloadedBytes: 2048,
        totalBytes: 4096,
        progress: 50,
      }),
    });
    expect(update.state.value?.progress).toBe(50);

    await cancelAppUpdateDownload();
    expect(update.state.value?.status).toBe("available");

    await installAppUpdate();
    expect(update.state.value?.status).toBe("installing");
    expect(await openAppUpdateDownload()).toBe(false);
  });

  it("handles PC desktop Tauri shell update bridge and folder opening", async () => {
    const readySnap = makeSnapshot({
      platform: "desktop",
      status: "ready_to_install",
      latestVersion: "0.140.0",
      assetName: "conflua-0.140.0-windows-x64.zip",
      downloadedPath:
        "C:\\Users\\demo\\.conflua\\updates\\0.140.0\\conflua-0.140.0-windows-x64.zip",
      canApplyInPlace: true,
      progress: 100,
    });
    const app_update_get_state = vi.fn(async () => makeSnapshot({ platform: "desktop" }));
    const app_update_check = vi.fn(async () => readySnap);
    const app_update_download = vi.fn(async () => readySnap);
    const app_update_cancel = vi.fn(async () =>
      makeSnapshot({ platform: "desktop", status: "available", latestVersion: "0.140.0" }),
    );
    const app_update_install = vi.fn(async () => ({ ...readySnap, status: "installing" }));
    const app_update_open_download = vi.fn(async () => ({ ok: true }));

    desktopBridgeMocks.bridge = {
      confirm_exit: vi.fn(),
      app_update_get_state,
      app_update_check,
      app_update_download,
      app_update_cancel,
      app_update_install,
      app_update_open_download,
    };
    const win = createEventWindow({
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
    });
    vi.stubGlobal("window", win);

    const update = useAppUpdate();
    expect(update.available.value).toBe(true);
    expect(update.platform.value).toBe("desktop");

    await checkForAppUpdate(true);
    expect(app_update_check).toHaveBeenCalledWith(true);
    expect(update.state.value?.status).toBe("ready_to_install");

    expect(await openAppUpdateDownload()).toBe(true);
    expect(app_update_open_download).toHaveBeenCalledTimes(1);

    await installAppUpdate();
    expect(update.state.value?.status).toBe("installing");
    expect(update.releaseUrl.value).toBe("https://github.com/leoninew/conflua/releases");
    expect(formatAppVersion("0.149.1")).toBe("v0.149.1");
    expect(formatAppVersion("v0.149.1")).toBe("v0.149.1");
    expect(formatAppVersion("  ")).toBe("");
  });
});
