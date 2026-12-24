import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope, nextTick, ref } from "vue";

import { useRoomWorkspaceDirectoryPicker } from "@/domains/room/directoryPicker";
import type { MessageDescriptor } from "@/i18n";
import type { Room } from "@/services/roomApi";
import { resetRemoteContextForTest, selectDesktopPeer } from "@/services/remoteContext";
import type * as desktopBridgeModule from "@/services/shell/desktopBridge";
import { useRoomsStore } from "@/stores/rooms";
import { desktopPeer } from "../../fixtures/desktopPeer";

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

function flushPromises(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

describe("RoomSetupDialog workspace directory picker integration", () => {
  beforeEach(() => {
    resetRemoteContextForTest();
  });

  afterEach(() => {
    desktopBridgeMocks.bridge = undefined;
    resetRemoteContextForTest();
    vi.unstubAllGlobals();
  });

  function setupHarness(options: { editingRoom?: Room; existingRooms?: Room[] } = {}) {
    const pinia = createPinia();
    setActivePinia(pinia);
    const roomsStore = useRoomsStore();
    roomsStore.rooms = options.existingRooms ?? [
      {
        id: "room-1",
        name: "Conflua",
        workspacePath: "D:/Workspace/projects/conflua",
        rawWorkspacePath: "D:\\Workspace\\projects\\conflua",
        description: "",
      },
      {
        id: "room-2",
        name: "Gate",
        workspacePath: "D:/Workspace/projects/gate",
        rawWorkspacePath: "D:\\Workspace\\projects\\gate",
        description: "",
      },
    ];

    const mode = ref<"room" | "member" | undefined>("room");
    const editingRoom = ref<Room | undefined>(options.editingRoom);
    const saving = ref(false);
    const name = ref(options.editingRoom?.name ?? "");
    const workspacePath = ref(options.editingRoom?.rawWorkspacePath ?? "");
    const errors = ref<Record<string, MessageDescriptor>>({});

    const scope = effectScope();
    const picker = scope.run(() =>
      useRoomWorkspaceDirectoryPicker({
        rooms: () => roomsStore.rooms,
        editingRoom: () => editingRoom.value,
        mode: () => mode.value,
        saving: () => saving.value,
        name,
        workspacePath,
        errors,
      }),
    )!;

    return {
      roomsStore,
      mode,
      editingRoom,
      saving,
      name,
      workspacePath,
      errors,
      picker,
      dispose: () => scope.stop(),
    };
  }

  it("opens embedded DirectoryPickerDialog in pure Web / mobile mode and auto-fills empty project name on create", () => {
    vi.stubGlobal("window", {});
    const harness = setupHarness();
    try {
      expect(harness.picker.canPickDirectory.value).toBe(false);
      expect(harness.picker.quickParentPaths.value).toEqual(["D:/Workspace/projects"]);
      expect(harness.picker.occupiedPaths.value).toEqual([
        "D:/Workspace/projects/conflua",
        "D:/Workspace/projects/gate",
      ]);

      // Browse opens embedded picker
      harness.picker.browse();
      expect(harness.picker.directoryPickerOpen.value).toBe(true);

      // Selecting a folder sets workspacePath, clears validation errors, and fills empty name
      harness.errors.value = {
        name: { key: "validation.name" },
        workspacePath: { key: "validation.path" },
      };
      harness.picker.selectEmbedded("D:/Workspace/projects/new-app");
      expect(harness.picker.directoryPickerOpen.value).toBe(false);
      expect(harness.workspacePath.value).toBe("D:/Workspace/projects/new-app");
      expect(harness.name.value).toBe("new-app");
      expect(harness.errors.value).toEqual({});

      // Selecting another folder does NOT overwrite non-empty user name
      harness.picker.browse();
      harness.picker.selectEmbedded("D:/Workspace/projects/another-app");
      expect(harness.workspacePath.value).toBe("D:/Workspace/projects/another-app");
      expect(harness.name.value).toBe("new-app");

      // Cancelling preserves existing workspacePath and name
      harness.picker.browse();
      expect(harness.picker.directoryPickerOpen.value).toBe(true);
      harness.picker.closeEmbedded();
      expect(harness.picker.directoryPickerOpen.value).toBe(false);
      expect(harness.workspacePath.value).toBe("D:/Workspace/projects/another-app");
      expect(harness.name.value).toBe("new-app");

      // Selecting a filesystem root when name is empty does NOT fill name
      harness.name.value = "";
      harness.picker.selectEmbedded("D:/");
      expect(harness.workspacePath.value).toBe("D:/");
      expect(harness.name.value).toBe("");

      harness.picker.selectEmbedded("/");
      expect(harness.workspacePath.value).toBe("/");
      expect(harness.name.value).toBe("");
    } finally {
      harness.dispose();
    }
  });

  it("excludes edited room from occupiedPaths and never overwrites name in edit mode", () => {
    vi.stubGlobal("window", {});
    const editingRoom: Room = {
      id: "room-1",
      name: "Conflua",
      workspacePath: "D:/Workspace/projects/conflua",
      rawWorkspacePath: "D:\\Workspace\\projects\\conflua",
      description: "",
    };
    const harness = setupHarness({ editingRoom });
    try {
      expect(harness.picker.occupiedPaths.value).toEqual(["D:/Workspace/projects/gate"]);

      // Even if user clears name while editing, picking a directory does not auto-fill it
      harness.name.value = "";
      harness.picker.browse();
      expect(harness.picker.directoryPickerOpen.value).toBe(true);
      harness.picker.selectEmbedded("D:/Workspace/projects/renamed-dir");
      expect(harness.workspacePath.value).toBe("D:/Workspace/projects/renamed-dir");
      expect(harness.name.value).toBe("");
    } finally {
      harness.dispose();
    }
  });

  it("keeps native Tauri pick_directory on local desktop shell and falls back to embedded picker for remote peers", async () => {
    const pickDirectory = vi.fn().mockResolvedValue({
      status: "selected",
      path: "D:/Workspace/native-picked",
    });
    desktopBridgeMocks.bridge = { pick_directory: pickDirectory };
    vi.stubGlobal("window", {
      __confluaDesktopShell: { kind: "tauri", apiVersion: 1 },
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    });

    const harness = setupHarness();
    try {
      expect(harness.picker.canPickDirectory.value).toBe(true);

      harness.picker.browse();
      await flushPromises();
      await nextTick();

      expect(pickDirectory).toHaveBeenCalledOnce();
      expect(harness.picker.directoryPickerOpen.value).toBe(false);
      expect(harness.workspacePath.value).toBe("D:/Workspace/native-picked");
      expect(harness.name.value).toBe("native-picked");

      // Switching to a remote desktop peer disables local native picker and routes Browse to DirectoryPickerDialog
      selectDesktopPeer(desktopPeer({ targetId: "peer-remote" }));
      await nextTick();
      expect(harness.picker.canPickDirectory.value).toBe(false);

      harness.picker.browse();
      expect(pickDirectory).toHaveBeenCalledTimes(1);
      expect(harness.picker.directoryPickerOpen.value).toBe(true);

      // Reset closes embedded picker when dialog closes or mode changes
      harness.picker.reset();
      expect(harness.picker.directoryPickerOpen.value).toBe(false);
    } finally {
      harness.dispose();
    }
  });
});
