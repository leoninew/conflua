import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope, nextTick, ref } from "vue";

import {
  DIRECTORY_PICKER_MOBILE_QUERY,
  useDirectoryPicker,
  useDirectoryPickerViewport,
} from "@/domains/room/directoryPicker";
import { createAppI18n } from "@/i18n";
import { ApiClientError } from "@/services/api";
import type { DirectoryListing, FetchDirectoriesOptions } from "@/services/filesystemApi";
import { handleMobileBack, useBackHandler } from "@/services/mobileBack";
import {
  enableRemoteMode,
  resetRemoteContextForTest,
  selectDesktopPeer,
  selectInstance,
} from "@/services/remoteContext";
import { desktopPeer } from "../../fixtures/desktopPeer";

function flushPromises(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

function makeListing(overrides: Partial<DirectoryListing> = {}): DirectoryListing {
  const currentPath = overrides.currentPath ?? "D:/SourceCodes/mywork";
  const defaultRawCurrentPath = /^[a-zA-Z]:/.test(currentPath)
    ? currentPath.replaceAll("/", "\\")
    : currentPath;
  return {
    currentPath,
    rawCurrentPath: defaultRawCurrentPath,
    parentPath: "D:/SourceCodes",
    homePath: "C:/Users/leon",
    roots: [
      { name: "C:", path: "C:/" },
      { name: "D:", path: "D:/" },
    ],
    entries: [
      { name: "conflua", path: "D:/SourceCodes/mywork/conflua", hidden: false },
      { name: "gate", path: "D:/SourceCodes/mywork/gate", hidden: false },
    ],
    truncated: false,
    fallbackFrom: null,
    ...overrides,
  };
}

describe("DirectoryPickerDialog controller and viewport", () => {
  beforeEach(() => {
    resetRemoteContextForTest();
  });

  afterEach(() => {
    resetRemoteContextForTest();
    vi.unstubAllGlobals();
  });

  it("loads initialPath, navigates, filters, toggles hidden, retries errors, and confirms selection", async () => {
    const open = ref(false);
    const initialPath = ref<string | undefined>("D:/SourceCodes/mywork");
    const onClose = vi.fn();
    const onSelect = vi.fn();

    const fetchMock = vi
      .fn<(options: FetchDirectoriesOptions) => Promise<DirectoryListing>>()
      .mockResolvedValueOnce(
        makeListing({
          fallbackFrom: "D:/SourceCodes/missing",
          truncated: true,
        }),
      )
      .mockResolvedValueOnce(
        makeListing({
          currentPath: "D:/SourceCodes/mywork/conflua",
          parentPath: "D:/SourceCodes/mywork",
          entries: [{ name: "web", path: "D:/SourceCodes/mywork/conflua/web", hidden: false }],
        }),
      )
      .mockResolvedValueOnce(
        makeListing({
          currentPath: "D:/SourceCodes/mywork/conflua",
          parentPath: "D:/SourceCodes/mywork",
          entries: [
            { name: ".git", path: "D:/SourceCodes/mywork/conflua/.git", hidden: true },
            { name: "web", path: "D:/SourceCodes/mywork/conflua/web", hidden: false },
          ],
        }),
      )
      .mockRejectedValueOnce(
        new ApiClientError("Forbidden", "http_error", {
          code: "directory_permission_denied",
          status: 403,
          requestId: "req_perm",
        }),
      )
      .mockResolvedValueOnce(
        makeListing({
          currentPath: "D:/SourceCodes/mywork/conflua",
          parentPath: "D:/SourceCodes/mywork",
          entries: [{ name: "web", path: "D:/SourceCodes/mywork/conflua/web", hidden: false }],
        }),
      )
      .mockResolvedValueOnce(
        makeListing({
          currentPath: "D:/SourceCodes",
          parentPath: "D:/",
          entries: [{ name: "mywork", path: "D:/SourceCodes/mywork", hidden: false }],
        }),
      );

    const scope = effectScope();
    try {
      const picker = scope.run(() =>
        useDirectoryPicker({
          open: () => open.value,
          initialPath: () => initialPath.value,
          quickPaths: () => ["C:/Users/leon", "D:/", "D:/Projects", "E:/Workspace"],
          occupiedPaths: () => ["d:\\sourcecodes\\mywork\\conflua"],
          onClose,
          onSelect,
          fetch: fetchMock,
        }),
      )!;

      open.value = true;
      await nextTick();
      await flushPromises();

      expect(fetchMock).toHaveBeenCalledWith(
        expect.objectContaining({ path: "D:/SourceCodes/mywork", includeHidden: false }),
      );
      expect(picker.listing.value?.fallbackFrom).toBe("D:/SourceCodes/missing");
      expect(picker.listing.value?.truncated).toBe(true);
      expect(picker.currentDisplayPath.value).toBe("D:\\SourceCodes\\mywork");
      expect(picker.breadcrumbs.value).toEqual([
        { label: "D:", path: "D:/" },
        { label: "SourceCodes", path: "D:/SourceCodes" },
        { label: "mywork", path: "D:/SourceCodes/mywork" },
      ]);
      expect(picker.isOccupied("D:/SourceCodes/mywork/conflua")).toBe(true);
      expect(picker.isOccupied("D:/SourceCodes/mywork/gate")).toBe(false);
      // Deduplicates against homePath and roots
      expect(picker.extraQuickPaths.value).toEqual([
        { label: "Projects", path: "D:/Projects" },
        { label: "Workspace", path: "E:/Workspace" },
      ]);

      // Search filters locally
      picker.searchQuery.value = "conf";
      expect(picker.filteredEntries.value.map((entry) => entry.name)).toEqual(["conflua"]);

      // Navigating into subfolder clears searchQuery
      picker.navigateTo("D:/SourceCodes/mywork/conflua");
      await flushPromises();
      expect(picker.searchQuery.value).toBe("");
      expect(picker.listing.value?.currentPath).toBe("D:/SourceCodes/mywork/conflua");

      // Toggling includeHidden refetches current path with includeHidden=true
      picker.includeHidden.value = true;
      await flushPromises();
      expect(fetchMock).toHaveBeenLastCalledWith(
        expect.objectContaining({
          path: "D:/SourceCodes/mywork/conflua",
          includeHidden: true,
        }),
      );
      expect(picker.listing.value?.entries.map((entry) => entry.name)).toEqual([".git", "web"]);

      // Failed navigation sets localized error descriptor while preserving previous listing
      picker.navigateTo("C:/System Volume Information");
      await flushPromises();
      expect(picker.error.value).toEqual({
        key: "errors.directory_permission_denied",
        requestId: "req_perm",
      });
      expect(picker.listing.value?.currentPath).toBe("D:/SourceCodes/mywork/conflua");
      const i18n = createAppI18n("zh-CN");
      expect(i18n.global.t(picker.error.value!.key)).toContain("没有权限");

      // Refresh clears error and reloads current path
      picker.refresh();
      await flushPromises();
      expect(picker.error.value).toBeNull();
      expect(fetchMock).toHaveBeenLastCalledWith(
        expect.objectContaining({
          path: "D:/SourceCodes/mywork/conflua",
          includeHidden: true,
        }),
      );

      // Going up loads parent
      picker.goUp();
      await flushPromises();
      expect(picker.listing.value?.currentPath).toBe("D:/SourceCodes");
      expect(picker.currentDisplayPath.value).toBe("D:\\SourceCodes");

      // Confirm emits raw host path
      picker.confirmSelection();
      expect(onSelect).toHaveBeenCalledWith("D:\\SourceCodes");
    } finally {
      scope.stop();
    }
  });

  it("aborts in-flight requests and closes when desktop peer or remote Gate instance switches", async () => {
    let capturedSignal: AbortSignal | undefined;
    let resolveListing!: (value: DirectoryListing) => void;
    const fetchMock = vi.fn(
      (options: FetchDirectoriesOptions) =>
        new Promise<DirectoryListing>((resolve) => {
          capturedSignal = options.signal;
          resolveListing = resolve;
        }),
    );

    // 1. Desktop peer switch
    const peerOpen = ref(false);
    const peerClose = vi.fn(() => {
      peerOpen.value = false;
    });
    const peerSelect = vi.fn();
    const peerScope = effectScope();
    try {
      const picker = peerScope.run(() =>
        useDirectoryPicker({
          open: () => peerOpen.value,
          initialPath: () => "",
          onClose: peerClose,
          onSelect: peerSelect,
          fetch: fetchMock,
        }),
      )!;

      peerOpen.value = true;
      await nextTick();
      expect(picker.loading.value).toBe(true);
      expect(capturedSignal?.aborted).toBe(false);

      selectDesktopPeer(desktopPeer({ targetId: "peer-other" }));
      expect(capturedSignal?.aborted).toBe(true);
      expect(peerClose).toHaveBeenCalledOnce();
      expect(picker.loading.value).toBe(false);

      // Late resolution from previous host is ignored
      resolveListing(makeListing({ currentPath: "D:/stale-host-path" }));
      await flushPromises();
      expect(picker.listing.value).toBeNull();
      expect(peerSelect).not.toHaveBeenCalled();
    } finally {
      peerScope.stop();
    }

    // 2. Remote Gate instance switch
    resetRemoteContextForTest();
    enableRemoteMode("inst-1111");
    const gateOpen = ref(false);
    const gateClose = vi.fn(() => {
      gateOpen.value = false;
    });
    const gateScope = effectScope();
    try {
      gateScope.run(() =>
        useDirectoryPicker({
          open: () => gateOpen.value,
          initialPath: () => "",
          onClose: gateClose,
          onSelect: vi.fn(),
          fetch: fetchMock,
        }),
      );

      gateOpen.value = true;
      await nextTick();
      selectInstance("inst-2222");
      expect(gateClose).toHaveBeenCalledOnce();
    } finally {
      gateScope.stop();
    }
  });

  it("switches between AppSheet (<= 720px) and AppDialog (> 720px) and respects LIFO mobile back stack", () => {
    const listeners = new Set<() => void>();
    const mediaState = {
      matches: true,
      addEventListener: vi.fn((_event: string, listener: () => void) => listeners.add(listener)),
      removeEventListener: vi.fn((_event: string, listener: () => void) =>
        listeners.delete(listener),
      ),
    };
    vi.stubGlobal("window", {
      matchMedia: vi.fn((query: string) => {
        expect(query).toBe(DIRECTORY_PICKER_MOBILE_QUERY);
        return mediaState;
      }),
    });

    const outerOpen = ref(true);
    const innerOpen = ref(false);
    const outerClose = vi.fn(() => {
      outerOpen.value = false;
    });
    const innerClose = vi.fn(() => {
      innerOpen.value = false;
    });

    const scope = effectScope();
    try {
      const viewport = scope.run(() => useDirectoryPickerViewport())!;
      expect(viewport.mobile.value).toBe(true);
      expect(viewport.hostKind.value).toBe("sheet");

      mediaState.matches = false;
      for (const listener of listeners) {
        listener();
      }
      expect(viewport.mobile.value).toBe(false);
      expect(viewport.hostKind.value).toBe("dialog");

      // Outer dialog opens first, then inner directory picker opens on top
      scope.run(() => {
        useBackHandler(() => outerOpen.value, outerClose);
        useBackHandler(() => innerOpen.value, innerClose);
      });
      innerOpen.value = true;

      // First back press closes only inner directory picker
      expect(handleMobileBack()).toBe(true);
      expect(innerClose).toHaveBeenCalledOnce();
      expect(innerOpen.value).toBe(false);
      expect(outerClose).not.toHaveBeenCalled();
      expect(outerOpen.value).toBe(true);

      // Second back press closes outer dialog
      expect(handleMobileBack()).toBe(true);
      expect(outerClose).toHaveBeenCalledOnce();
      expect(outerOpen.value).toBe(false);
    } finally {
      scope.stop();
    }

    expect(mediaState.removeEventListener).toHaveBeenCalledOnce();
  });
});
