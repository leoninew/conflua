import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const { checkMock, invokeMock, relaunchMock } = vi.hoisted(() => ({
  checkMock: vi.fn(),
  invokeMock: vi.fn(),
  relaunchMock: vi.fn(),
}));

vi.mock("@tauri-apps/plugin-updater", () => ({
  check: checkMock,
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

vi.mock("@tauri-apps/plugin-process", () => ({
  relaunch: relaunchMock,
}));

import {
  APP_UPDATE_STATE_EVENT,
  parseAppUpdateSnapshot,
  type AppUpdateSnapshot,
} from "@/services/appUpdateTypes";
import {
  cancelTauriUpdateDownload,
  checkTauriUpdate,
  downloadTauriUpdate,
  getTauriUpdateState,
  installTauriUpdate,
  openTauriUpdateDownload,
  resetTauriUpdaterForTest,
  type TauriPendingUpdate,
  type TauriUpdaterDownloadEvent,
} from "@/services/shell/tauriUpdater";

function createEventWindow(options?: {
  withInternals?: boolean;
  updaterMode?: "tauri" | "bridge";
  open?: (url?: string | URL, target?: string, features?: string) => unknown;
}) {
  const listeners = new Map<string, Set<(event: Event) => void>>();
  return {
    __confluaDesktopShell: {
      kind: "tauri",
      apiVersion: 1,
      token: "tok-upd",
      updaterMode: options?.updaterMode ?? "tauri",
    },
    ...(options?.withInternals === false ? {} : { __TAURI_INTERNALS__: {} }),
    open: options?.open,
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
    dispatchEvent(event: Event) {
      for (const listener of listeners.get(event.type) ?? []) {
        listener(event);
      }
      return true;
    },
  };
}

function makePendingUpdate(overrides: Partial<TauriPendingUpdate> = {}): TauriPendingUpdate {
  return {
    currentVersion: "0.149.0",
    version: "0.150.0",
    date: "2026-12-23T08:00:00Z",
    body: "Release notes for 0.150.0",
    rawJson: {
      releaseUrl: "https://github.com/leoninew/conflua/releases/tag/v0.150.0",
      name: "Conflua v0.150.0",
    },
    download: vi.fn(async () => {}),
    install: vi.fn(async () => {}),
    close: vi.fn(async () => {}),
    ...overrides,
  };
}

describe("tauriUpdater", () => {
  beforeEach(() => {
    checkMock.mockReset();
    invokeMock.mockReset();
    relaunchMock.mockReset();
    resetTauriUpdaterForTest();
  });

  afterEach(() => {
    resetTauriUpdaterForTest();
    vi.unstubAllGlobals();
  });

  it("handles check available, up_to_date, network error, and signature verification error", async () => {
    const win = createEventWindow();
    vi.stubGlobal("window", win);
    const emitted: AppUpdateSnapshot[] = [];
    win.addEventListener(APP_UPDATE_STATE_EVENT, (event) => {
      const parsed = parseAppUpdateSnapshot((event as CustomEvent).detail);
      if (parsed) {
        emitted.push(parsed);
      }
    });

    expect(getTauriUpdateState().status).toBe("idle");

    // 1. Update available
    const firstUpdate = makePendingUpdate();
    checkMock.mockResolvedValueOnce(firstUpdate);
    const available = await checkTauriUpdate();
    expect(available.status).toBe("available");
    expect(available.currentVersion).toBe("0.149.0");
    expect(available.latestVersion).toBe("0.150.0");
    expect(available.releaseTag).toBe("v0.150.0");
    expect(available.releaseName).toBe("Conflua v0.150.0");
    expect(available.releaseUrl).toBe("https://github.com/leoninew/conflua/releases/tag/v0.150.0");
    expect(available.releaseNotes).toBe("Release notes for 0.150.0");
    expect(available.canApplyInPlace).toBe(true);
    expect(emitted.map((item) => item.status)).toEqual(["checking", "available"]);

    // 2. Up to date (also releases prior Update resource)
    checkMock.mockResolvedValueOnce(null);
    const upToDate = await checkTauriUpdate();
    expect(upToDate.status).toBe("up_to_date");
    expect(upToDate.latestVersion).toBeNull();
    expect(firstUpdate.close).toHaveBeenCalledTimes(1);

    // 3. Network error
    checkMock.mockRejectedValueOnce(new Error("network connection refused"));
    const netErr = await checkTauriUpdate();
    expect(netErr.status).toBe("error");
    expect(netErr.errorCode).toBe("network_error");
    expect(netErr.errorMessage).toContain("network");

    // 4. Signature / minisign verification failure
    checkMock.mockRejectedValueOnce(new Error("minisign signature verification failed for pubkey"));
    const sigErr = await checkTauriUpdate();
    expect(sigErr.status).toBe("error");
    expect(sigErr.errorCode).toBe("verification_failed");
    expect(sigErr.errorMessage).toContain("signature");
  });

  it("tracks download Started/Progress/Finished bytes and emits APP_UPDATE_STATE_EVENT", async () => {
    const win = createEventWindow();
    vi.stubGlobal("window", win);
    const emitted: AppUpdateSnapshot[] = [];
    win.addEventListener(APP_UPDATE_STATE_EVENT, (event) => {
      const parsed = parseAppUpdateSnapshot((event as CustomEvent).detail);
      if (parsed) {
        emitted.push(parsed);
      }
    });

    const pending = makePendingUpdate({
      download: vi.fn(async (onEvent?: (event: TauriUpdaterDownloadEvent) => void) => {
        onEvent?.({ event: "Started", data: { contentLength: 2000 } });
        onEvent?.({ event: "Progress", data: { chunkLength: 500 } });
        onEvent?.({ event: "Progress", data: { chunkLength: 1500 } });
        onEvent?.({ event: "Finished" });
      }),
    });
    checkMock.mockResolvedValueOnce(pending);
    await checkTauriUpdate();
    emitted.length = 0;

    const result = await downloadTauriUpdate();
    expect(result.status).toBe("ready_to_install");
    expect(result.downloadedBytes).toBe(2000);
    expect(result.totalBytes).toBe(2000);
    expect(result.progress).toBe(100);
    expect(emitted.map((item) => [item.status, item.downloadedBytes, item.progress])).toEqual([
      ["downloading", 0, 0],
      ["downloading", 0, 0],
      ["downloading", 500, 25],
      ["downloading", 2000, 100],
      ["verifying", 2000, 100],
      ["ready_to_install", 2000, 100],
    ]);

    // Signature failure during download maps strictly to verification_failed
    resetTauriUpdaterForTest();
    const badSig = makePendingUpdate({
      download: vi.fn(async () => {
        throw new Error("Invalid signature while verifying update archive");
      }),
    });
    checkMock.mockResolvedValueOnce(badSig);
    await checkTauriUpdate();
    const failed = await downloadTauriUpdate();
    expect(failed.status).toBe("error");
    expect(failed.errorCode).toBe("verification_failed");
    expect(failed.errorMessage).toContain("signature");

    // Truncated/unexpected-EOF stream error maps to download_interrupted rather than verification_failed
    resetTauriUpdaterForTest();
    const interrupted = makePendingUpdate({
      download: vi.fn(async () => {
        throw new Error("error decoding response body: unexpected EOF");
      }),
    });
    checkMock.mockResolvedValueOnce(interrupted);
    await checkTauriUpdate();
    const interruptedResult = await downloadTauriUpdate();
    expect(interruptedResult.status).toBe("error");
    expect(interruptedResult.errorCode).toBe("download_interrupted");
    expect(interruptedResult.errorMessage).toContain("unexpected EOF");
  });

  it("isolates late download progress events and resolution after cancel()", async () => {
    const win = createEventWindow();
    vi.stubGlobal("window", win);

    let emitEvent: ((event: TauriUpdaterDownloadEvent) => void) | undefined;
    let finishDownload!: () => void;
    const pending = makePendingUpdate({
      download: vi.fn(
        (onEvent?: (event: TauriUpdaterDownloadEvent) => void) =>
          new Promise<void>((resolve) => {
            emitEvent = onEvent;
            finishDownload = resolve;
          }),
      ),
    });
    checkMock.mockResolvedValueOnce(pending);
    await checkTauriUpdate();

    const downloadPromise = downloadTauriUpdate();
    await vi.waitFor(() => expect(emitEvent).toBeDefined());
    emitEvent?.({ event: "Started", data: { contentLength: 1000 } });
    emitEvent?.({ event: "Progress", data: { chunkLength: 400 } });
    expect(getTauriUpdateState().status).toBe("downloading");
    expect(getTauriUpdateState().progress).toBe(40);

    // Cancel advances generation and returns to available
    const cancelled = cancelTauriUpdateDownload();
    expect(cancelled.status).toBe("available");
    expect(cancelled.downloadedBytes).toBe(0);
    expect(cancelled.progress).toBeNull();

    // Late progress and resolution from previous generation are ignored
    emitEvent?.({ event: "Progress", data: { chunkLength: 600 } });
    emitEvent?.({ event: "Finished" });
    finishDownload();
    await downloadPromise;

    expect(getTauriUpdateState().status).toBe("available");
    expect(getTauriUpdateState().downloadedBytes).toBe(0);
  });

  it("executes install strictly in order: installing event -> prepare_update_install -> install -> relaunch", async () => {
    const openSpy = vi.fn();
    const win = createEventWindow({ open: openSpy });
    vi.stubGlobal("window", win);

    const order: string[] = [];
    win.addEventListener(APP_UPDATE_STATE_EVENT, (event) => {
      const detail = (event as CustomEvent).detail as AppUpdateSnapshot;
      if (detail.status === "installing") {
        order.push("event:installing");
      }
    });
    invokeMock.mockImplementation(async (command: string) => {
      order.push(`invoke:${command}`);
    });
    relaunchMock.mockImplementation(async () => {
      order.push("relaunch");
    });

    const pending = makePendingUpdate({
      download: vi.fn(async (onEvent?: (event: TauriUpdaterDownloadEvent) => void) => {
        onEvent?.({ event: "Started", data: { contentLength: 100 } });
        onEvent?.({ event: "Progress", data: { chunkLength: 100 } });
        onEvent?.({ event: "Finished" });
      }),
      install: vi.fn(async () => {
        order.push("update.install");
      }),
    });
    checkMock.mockResolvedValueOnce(pending);
    await checkTauriUpdate();
    expect(openTauriUpdateDownload()).toEqual({ ok: true });
    expect(openSpy).toHaveBeenCalledWith(
      "https://github.com/leoninew/conflua/releases/tag/v0.150.0",
      "_blank",
      "noopener,noreferrer",
    );

    await downloadTauriUpdate();

    // Failure in prepare_update_install sets error state and allows retry
    invokeMock.mockRejectedValueOnce(new Error("sidecar shutdown timed out"));
    const failedInstall = await installTauriUpdate();
    expect(failedInstall.status).toBe("error");
    expect(failedInstall.errorCode).toBe("timeout");
    expect(pending.install).not.toHaveBeenCalled();
    expect(relaunchMock).not.toHaveBeenCalled();

    // Retry succeeds in exact required sequence
    order.length = 0;
    await installTauriUpdate();
    expect(order).toEqual([
      "event:installing",
      "invoke:prepare_update_install",
      "update.install",
      "relaunch",
    ]);
  });

  it("falls back to releaseTag and releases index URL when releaseUrl is missing", async () => {
    const openSpy = vi.fn();
    vi.stubGlobal("window", createEventWindow({ open: openSpy }));

    // No releaseUrl and no releaseTag (idle state) -> /releases
    expect(openTauriUpdateDownload()).toEqual({ ok: true });
    expect(openSpy).toHaveBeenLastCalledWith(
      "https://github.com/leoninew/conflua/releases",
      "_blank",
      "noopener,noreferrer",
    );

    // Non-http releaseUrl with explicit releaseTag -> /releases/tag/<encodedTag>
    checkMock.mockResolvedValueOnce(
      makePendingUpdate({
        version: "0.151.0",
        rawJson: {
          releaseUrl: "javascript:alert(1)",
          releaseTag: "v0.151.0+hotfix",
        },
      }),
    );
    await checkTauriUpdate();
    expect(openTauriUpdateDownload()).toEqual({ ok: true });
    expect(openSpy).toHaveBeenLastCalledWith(
      "https://github.com/leoninew/conflua/releases/tag/v0.151.0%2Bhotfix",
      "_blank",
      "noopener,noreferrer",
    );

    // Missing rawJson -> derived v<version> tag URL
    checkMock.mockResolvedValueOnce(
      makePendingUpdate({
        version: "0.152.0",
        rawJson: undefined,
      }),
    );
    await checkTauriUpdate();
    expect(openTauriUpdateDownload()).toEqual({ ok: true });
    expect(openSpy).toHaveBeenLastCalledWith(
      "https://github.com/leoninew/conflua/releases/tag/v0.152.0",
      "_blank",
      "noopener,noreferrer",
    );

    // Up to date clears tag -> back to /releases
    checkMock.mockResolvedValueOnce(null);
    await checkTauriUpdate();
    expect(openTauriUpdateDownload()).toEqual({ ok: true });
    expect(openSpy).toHaveBeenLastCalledWith(
      "https://github.com/leoninew/conflua/releases",
      "_blank",
      "noopener,noreferrer",
    );
  });

  it("refuses Tauri updater calls when __TAURI_INTERNALS__ is missing", async () => {
    vi.stubGlobal("window", createEventWindow({ withInternals: false }));

    await expect(checkTauriUpdate()).rejects.toThrow(/Tauri shell runtime/i);
    await expect(downloadTauriUpdate()).rejects.toThrow(/Tauri shell runtime/i);
    await expect(installTauriUpdate()).rejects.toThrow(/Tauri shell runtime/i);
    expect(checkMock).not.toHaveBeenCalled();
    expect(invokeMock).not.toHaveBeenCalled();
    expect(relaunchMock).not.toHaveBeenCalled();
    expect(openTauriUpdateDownload()).toEqual({ ok: false });
  });
});
