import { afterEach, describe, expect, it, vi } from "vitest";

import { APP_UPDATE_STATE_EVENT, type AppUpdateSnapshot } from "@/services/appUpdateTypes";
import { androidAppUpdateBridge } from "@/services/capacitorShell";
import { desktopAppUpdateBridge } from "@/services/desktopUpdate";
import {
  resolveShellAppUpdateBridge,
  subscribeShellAppUpdateEvent,
  type ShellAppUpdateBridge,
} from "@/services/shell/appUpdateBridge";
import { resetDesktopEventsForTest } from "@/services/shell/desktopEvents";

function makeSnapshot(platform: "android" | "desktop"): AppUpdateSnapshot {
  return {
    platform,
    status: "available",
    currentVersion: "0.140.0",
    latestVersion: "0.141.0",
    releaseTag: "v0.141.0",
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
  };
}

function createEventWindow(extras: Record<string, unknown> = {}) {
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
      for (const listener of listeners.get(event.type) ?? []) {
        listener(event as unknown as Event);
      }
      return true;
    },
    ...extras,
  };
}

describe("ShellAppUpdateBridge", () => {
  afterEach(() => {
    resetDesktopEventsForTest();
    vi.unstubAllGlobals();
  });

  it("resolves the first available bridge in priority order and returns null when none match", () => {
    const stub = (platform: "android" | "desktop", available: boolean): ShellAppUpdateBridge => ({
      platform,
      isAvailable: () => available,
      getState: () => null,
      checkForUpdate: () => null,
      downloadUpdate: () => null,
      cancelDownload: () => null,
      installUpdate: () => null,
      subscribeState: () => () => {},
    });

    const first = stub("android", false);
    const second = stub("desktop", true);
    expect(resolveShellAppUpdateBridge([first, second])).toBe(second);
    expect(
      resolveShellAppUpdateBridge([stub("android", false), stub("desktop", false)]),
    ).toBeNull();
  });

  it("filters APP_UPDATE_STATE_EVENT snapshots by platform and stops after unsubscribe", () => {
    const win = createEventWindow();
    vi.stubGlobal("window", win);

    const desktopReceived: AppUpdateSnapshot[] = [];
    const androidReceived: AppUpdateSnapshot[] = [];
    const unsubDesktop = subscribeShellAppUpdateEvent("desktop", (snap) =>
      desktopReceived.push(snap),
    );
    const unsubAndroid = subscribeShellAppUpdateEvent("android", (snap) =>
      androidReceived.push(snap),
    );

    win.dispatchEvent({ type: APP_UPDATE_STATE_EVENT, detail: makeSnapshot("desktop") });
    win.dispatchEvent({ type: APP_UPDATE_STATE_EVENT, detail: makeSnapshot("android") });
    win.dispatchEvent({ type: APP_UPDATE_STATE_EVENT, detail: { invalid: true } });

    expect(desktopReceived).toHaveLength(1);
    expect(desktopReceived[0].platform).toBe("desktop");
    expect(androidReceived).toHaveLength(1);
    expect(androidReceived[0].platform).toBe("android");

    unsubDesktop();
    unsubAndroid();
    win.dispatchEvent({ type: APP_UPDATE_STATE_EVENT, detail: makeSnapshot("desktop") });
    expect(desktopReceived).toHaveLength(1);
  });

  it("selects desktop bridge over android when desktop shell markers coexist", () => {
    vi.stubGlobal(
      "window",
      createEventWindow({
        __confluaDesktopShell: { kind: "tauri", apiVersion: 1, token: "tok" },
        __confluaAndroidShell: {
          getAppUpdateState: () => JSON.stringify(makeSnapshot("android")),
          checkForAppUpdate: () => JSON.stringify(makeSnapshot("android")),
          downloadAppUpdate: () => JSON.stringify(makeSnapshot("android")),
        },
      }),
    );

    expect(androidAppUpdateBridge.isAvailable()).toBe(false);
    expect(desktopAppUpdateBridge.isAvailable()).toBe(true);
    expect(resolveShellAppUpdateBridge([androidAppUpdateBridge, desktopAppUpdateBridge])).toBe(
      desktopAppUpdateBridge,
    );
  });
});
