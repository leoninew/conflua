import { afterEach, describe, expect, it, vi } from "vitest";
import { effectScope, ref } from "vue";

import {
  isDesktopDirectoryPickerAvailable,
  isDesktopFilePickerAvailable,
  pickDesktopDirectory,
  pickDesktopFile,
  useDesktopPathPickerCapabilities,
  useDesktopPathPickerField,
} from "@/services/desktopPathPicker";
import { resetRemoteContextForTest, selectDesktopPeer } from "@/services/remoteContext";
import type * as desktopBridgeModule from "@/services/shell/desktopBridge";
import { desktopPeer } from "../fixtures/desktopPeer";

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

describe("desktopPathPicker bridge and composables", () => {
  afterEach(() => {
    desktopBridgeMocks.bridge = undefined;
    resetRemoteContextForTest();
    vi.unstubAllGlobals();
  });

  it("reports unavailable and rejects picker calls in pure Web mode", async () => {
    vi.stubGlobal("window", {});

    expect(isDesktopDirectoryPickerAvailable()).toBe(false);
    expect(isDesktopFilePickerAvailable()).toBe(false);

    const scope = effectScope();
    try {
      const capabilities = scope.run(() => useDesktopPathPickerCapabilities())!;
      expect(capabilities.canPickDirectory.value).toBe(false);
      expect(capabilities.canPickFile.value).toBe(false);
    } finally {
      scope.stop();
    }

    await expect(pickDesktopDirectory("D:/repo")).rejects.toThrow(/unavailable/i);
    await expect(pickDesktopFile("codex")).rejects.toThrow(/unavailable/i);

    vi.stubGlobal("window", undefined);
    expect(isDesktopDirectoryPickerAvailable()).toBe(false);
    expect(isDesktopFilePickerAvailable()).toBe(false);
  });

  it("calls desktop shell pick_directory and pick_file with this-binding and strictly validates responses", async () => {
    const api = {
      pick_directory: vi.fn(function (this: unknown, initialPath?: string): Promise<unknown> {
        expect(this).toBe(api);
        return Promise.resolve({ status: "selected", path: `${initialPath || "C:"}/picked` });
      }),
      pick_file: vi.fn(function (this: unknown): Promise<unknown> {
        expect(this).toBe(api);
        return Promise.resolve({ status: "selected", path: "C:/Tools/codex.exe" });
      }),
    };
    desktopBridgeMocks.bridge = api;
    vi.stubGlobal("window", {
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
    });

    expect(isDesktopDirectoryPickerAvailable()).toBe(true);
    expect(isDesktopFilePickerAvailable()).toBe(true);

    await expect(pickDesktopDirectory("D:/work")).resolves.toBe("D:/work/picked");
    expect(api.pick_directory).toHaveBeenCalledWith("D:/work");

    await expect(pickDesktopDirectory()).resolves.toBe("C:/picked");
    expect(api.pick_directory).toHaveBeenLastCalledWith("");

    await expect(pickDesktopFile("codex")).resolves.toBe("C:/Tools/codex.exe");
    expect(api.pick_file).toHaveBeenCalledWith("codex");

    api.pick_directory.mockResolvedValueOnce({ status: "cancelled", path: null });
    await expect(pickDesktopDirectory("D:/work")).resolves.toBeNull();

    api.pick_file.mockResolvedValueOnce({ status: "cancelled", path: null });
    await expect(pickDesktopFile("codex")).resolves.toBeNull();

    for (const invalid of [
      null,
      undefined,
      "D:/work",
      [],
      {},
      { status: "error", path: null },
      { status: "selected" },
      { status: "selected", path: null },
      { status: "selected", path: "" },
      { status: "selected", path: "   " },
      { status: "selected", path: 42 },
      { status: "cancelled" },
      { status: "cancelled", path: "" },
      { status: "cancelled", path: "D:/work" },
    ]) {
      api.pick_directory.mockResolvedValueOnce(invalid);
      await expect(pickDesktopDirectory("D:/work")).rejects.toThrow();

      api.pick_file.mockResolvedValueOnce(invalid);
      await expect(pickDesktopFile("codex")).rejects.toThrow();
    }

    api.pick_file.mockRejectedValueOnce(new Error("native dialog failure"));
    await expect(pickDesktopFile("codex")).rejects.toThrow("native dialog failure");

    // Controlling a remote peer disables target-scoped native pickers for remote rooms,
    // while keeping local-scoped file picking available inside local Settings
    selectDesktopPeer(desktopPeer({ targetId: "peer-1", status: "authorized" }));
    expect(isDesktopDirectoryPickerAvailable()).toBe(false);
    expect(isDesktopFilePickerAvailable()).toBe(false);
    expect(isDesktopFilePickerAvailable({ local: true })).toBe(true);
    api.pick_file.mockResolvedValueOnce({ status: "selected", path: "C:/Tools/codex.exe" });
    await expect(pickDesktopFile("codex", { local: true })).resolves.toBe("C:/Tools/codex.exe");
  });

  it("tracks partial bridge availability and refreshes via Tauri ready microtask with cleanup on dispose", async () => {
    vi.stubGlobal("window", {
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
    });
    desktopBridgeMocks.bridge = { pick_directory: vi.fn() };

    const scope = effectScope();
    const capabilities = scope.run(() => useDesktopPathPickerCapabilities())!;

    // Partial bridge before microtask fires: directory only
    expect(capabilities.canPickDirectory.value).toBe(true);
    expect(capabilities.canPickFile.value).toBe(false);

    // Full bridge available when Tauri ready microtask runs
    desktopBridgeMocks.bridge = { pick_directory: vi.fn(), pick_file: vi.fn() };
    await Promise.resolve();
    expect(capabilities.canPickDirectory.value).toBe(true);
    expect(capabilities.canPickFile.value).toBe(true);

    scope.stop();

    // Mutating after dispose does not update stopped capabilities
    desktopBridgeMocks.bridge = undefined;
    capabilities.refresh();
    expect(capabilities.canPickDirectory.value).toBe(true);
    expect(capabilities.canPickFile.value).toBe(true);

    // Disposing before the ready microtask fires cancels the refresh
    desktopBridgeMocks.bridge = { pick_directory: vi.fn() };
    const cancelledScope = effectScope();
    const cancelledCapabilities = cancelledScope.run(() => useDesktopPathPickerCapabilities())!;
    expect(cancelledCapabilities.canPickFile.value).toBe(false);
    desktopBridgeMocks.bridge = { pick_directory: vi.fn(), pick_file: vi.fn() };
    cancelledScope.stop();
    await Promise.resolve();
    expect(cancelledCapabilities.canPickFile.value).toBe(false);
  });

  it("manages busy state, unlocks before onSelected commit, preserves input on cancel/error, and blocks pure Web mode", async () => {
    const available = ref(false);
    const externalDisabled = ref(false);
    const inputPath = ref("codex");
    const savedPaths: string[] = [];
    const errors: unknown[] = [];
    let resolvePick!: (value: string | null) => void;
    let rejectPick!: (reason?: unknown) => void;

    const pick = vi.fn(
      () =>
        new Promise<string | null>((resolve, reject) => {
          resolvePick = resolve;
          rejectPick = reject;
        }),
    );

    const scope = effectScope();
    try {
      const field = scope.run(() =>
        useDesktopPathPickerField({
          available,
          disabled: () => externalDisabled.value,
          pick,
          getInitialPath: () => inputPath.value,
          onSelected: async (selected) => {
            // Must already be unlocked so commitPath / disabled guards allow saving
            expect(field.picking.value).toBe(false);
            inputPath.value = selected;
            savedPaths.push(selected);
          },
          onError: (caught) => {
            errors.push(caught);
          },
        }),
      )!;

      // Pure Web degradation: browse is a no-op when capability is unavailable
      await expect(field.browse()).resolves.toBe(false);
      expect(pick).not.toHaveBeenCalled();

      // Enable desktop capability; external disabled state also blocks browsing
      available.value = true;
      externalDisabled.value = true;
      await expect(field.browse()).resolves.toBe(false);
      expect(pick).not.toHaveBeenCalled();
      externalDisabled.value = false;

      // Trigger browse
      const firstBrowse = field.browse();
      expect(field.picking.value).toBe(true);
      expect(pick).toHaveBeenCalledWith("codex");

      // Concurrent trigger while dialog is open is ignored
      await expect(field.browse()).resolves.toBe(false);
      expect(pick).toHaveBeenCalledTimes(1);

      resolvePick("C:/Program Files/codex/codex.exe");
      await expect(firstBrowse).resolves.toBe(true);
      expect(field.picking.value).toBe(false);
      expect(inputPath.value).toBe("C:/Program Files/codex/codex.exe");
      expect(savedPaths).toEqual(["C:/Program Files/codex/codex.exe"]);

      // Cancel preserves existing input and skips save
      const cancelledBrowse = field.browse();
      expect(field.picking.value).toBe(true);
      resolvePick(null);
      await expect(cancelledBrowse).resolves.toBe(false);
      expect(field.picking.value).toBe(false);
      expect(inputPath.value).toBe("C:/Program Files/codex/codex.exe");
      expect(savedPaths).toEqual(["C:/Program Files/codex/codex.exe"]);
      expect(errors).toEqual([]);

      // Error preserves existing input and reports error
      const failedBrowse = field.browse();
      expect(field.picking.value).toBe(true);
      rejectPick(new Error("dialog failed"));
      await expect(failedBrowse).resolves.toBe(false);
      expect(field.picking.value).toBe(false);
      expect(inputPath.value).toBe("C:/Program Files/codex/codex.exe");
      expect(errors).toHaveLength(1);
    } finally {
      scope.stop();
    }
  });

  it("ignores stale resolutions when context changes or scope unmounts mid-pick", async () => {
    const available = ref(true);
    const context = ref("room-1");
    const inputPath = ref("D:/room-1");
    const onSelected = vi.fn();
    const onError = vi.fn();
    let resolvePick!: (value: string | null) => void;

    const scope = effectScope();
    const field = scope.run(() =>
      useDesktopPathPickerField({
        available,
        pick: () =>
          new Promise<string | null>((resolve) => {
            resolvePick = resolve;
          }),
        getInitialPath: () => inputPath.value,
        getContext: () => context.value,
        onSelected,
        onError,
      }),
    )!;

    const pending = field.browse();
    context.value = "room-2";
    resolvePick("D:/picked-late");
    await expect(pending).resolves.toBe(false);
    expect(field.picking.value).toBe(false);
    expect(onSelected).not.toHaveBeenCalled();

    const pendingBeforeUnmount = field.browse();
    scope.stop();
    resolvePick("D:/picked-after-unmount");
    await expect(pendingBeforeUnmount).resolves.toBe(false);
    expect(onSelected).not.toHaveBeenCalled();
    expect(onError).not.toHaveBeenCalled();
  });
});
