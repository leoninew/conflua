import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createRenderer, h, ref } from "vue";
import { createMemoryHistory, createRouter, type Router } from "vue-router";

import {
  provideDesktopPeerSwitcher,
  type DesktopPeerSwitcherState,
} from "@/domains/remote/desktopPeerSwitcher";
import {
  provideProjectShuttle,
  useProjectShuttle,
  type ProjectShuttleState,
} from "@/domains/remote/useProjectShuttle";
import { createAppI18n } from "@/i18n";
import { ApiClientError } from "@/services/api";
import {
  ANDROID_DEVICE_PROJECT_SWITCH_RESULT_EVENT,
  ANDROID_DEVICE_STATUSES_CHANGED_EVENT,
} from "@/services/capacitorShell";
import {
  enableRemoteMode,
  markAuthorized,
  rememberInstance,
  resetRemoteContextForTest,
} from "@/services/remoteContext";
import { useRoomsStore } from "@/stores/rooms";
import { useToastsStore } from "@/stores/toasts";
import { desktopPeer } from "../../fixtures/desktopPeer";

const listPeerDirectoryMock = vi.fn();
const fetchPeerProjectsIndexMock = vi.fn();
const checkPeerAccessMock = vi.fn();
const fetchRoomsForGateDeviceMock = vi.fn();
const checkGateAccessMock = vi.fn();

vi.mock("@/services/remotePeersApi", async () => {
  const actual = await vi.importActual<Record<string, unknown>>("@/services/remotePeersApi");
  return {
    ...actual,
    listPeerDirectory: (...args: unknown[]) => listPeerDirectoryMock(...args),
    fetchPeerProjectsIndex: (...args: unknown[]) => fetchPeerProjectsIndexMock(...args),
    checkPeerAccess: (...args: unknown[]) => checkPeerAccessMock(...args),
  };
});

vi.mock("@/services/roomApi", async () => {
  const actual = await vi.importActual<Record<string, unknown>>("@/services/roomApi");
  return {
    ...actual,
    fetchRoomsForGateDevice: (...args: unknown[]) => fetchRoomsForGateDeviceMock(...args),
  };
});

vi.mock("@/services/pairingApi", async () => {
  const actual = await vi.importActual<Record<string, unknown>>("@/services/pairingApi");
  return {
    ...actual,
    checkGateAccess: (...args: unknown[]) => checkGateAccessMock(...args),
  };
});

const noopNode = () => ({});
const { createApp } = createRenderer({
  patchProp: () => {},
  insert: () => {},
  remove: () => {},
  createElement: noopNode,
  createText: noopNode,
  createComment: noopNode,
  setText: () => {},
  setElementText: () => {},
  parentNode: () => null,
  nextSibling: () => null,
});

function memoryStorage(): Storage {
  const values = new Map<string, string>();
  return {
    get length() {
      return values.size;
    },
    key: (index) => [...values.keys()][index] ?? null,
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => void values.set(key, value),
    removeItem: (key) => void values.delete(key),
    clear: () => values.clear(),
  };
}

function flushPromises() {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

function createTestRouter(): Router {
  const dummy = { render: () => null };
  return createRouter({
    history: createMemoryHistory(),
    routes: [
      { path: "/", name: "room", component: dummy },
      { path: "/room/:roomId", name: "room-entry", component: dummy, props: true },
      { path: "/channel/:channelId", name: "channel", component: dummy, props: true },
      { path: "/remote/pair", name: "remote-pair", component: dummy },
    ],
  });
}

function mountShuttleHost(options: {
  router: Router;
  withDesktopSwitcher?: boolean;
  switchTarget?: DesktopPeerSwitcherState["select"];
}) {
  let peerSwitcher: DesktopPeerSwitcherState | undefined;
  let shuttle!: ProjectShuttleState;

  const child = {
    setup() {
      shuttle = useProjectShuttle();
      return () => null;
    },
  };
  const app = createApp({
    setup() {
      if (options.withDesktopSwitcher) {
        peerSwitcher = provideDesktopPeerSwitcher(
          ref(true),
          ref(true),
          options.switchTarget ?? vi.fn(),
        );
      }
      provideProjectShuttle({
        canRunWorkspaceSession: ref(true),
        peerSwitcher,
      });
      return () => h(child);
    },
  });
  app.use(createAppI18n("en"));
  app.use(options.router);
  app.mount({});
  return {
    get peerSwitcher() {
      return peerSwitcher!;
    },
    get shuttle() {
      return shuttle;
    },
    unmount: () => app.unmount(),
  };
}

describe("useProjectShuttle", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    resetRemoteContextForTest();
    listPeerDirectoryMock.mockReset();
    fetchPeerProjectsIndexMock.mockReset();
    checkPeerAccessMock.mockReset();
    fetchRoomsForGateDeviceMock.mockReset();
    checkGateAccessMock.mockReset();
    vi.stubGlobal("window", {
      localStorage: memoryStorage(),
      sessionStorage: memoryStorage(),
      location: { pathname: "/", search: "", origin: "https://gate.example.com" },
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    });
  });

  afterEach(() => {
    resetRemoteContextForTest();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("handles desktop authorized switch, pairing redirect with destination, offline toast, and same-device copy switch", async () => {
    const peerMac = desktopPeer({
      targetId: "peer-mac-1",
      label: "MacBook Pro",
      serverDeviceId: "dev-mac",
      status: "authorized",
    });
    const peerLinux = desktopPeer({
      targetId: "peer-linux-1",
      label: "Linux Box",
      serverDeviceId: "dev-linux",
      status: "unpaired",
      hasGrant: false,
    });
    listPeerDirectoryMock.mockResolvedValue({
      targets: [peerMac, peerLinux],
      localLabel: "HOME-PC",
    });
    fetchPeerProjectsIndexMock.mockResolvedValue({
      localDevice: {
        serverDeviceId: "dev-local",
        label: "HOME-PC",
        rooms: [
          {
            id: "r-local-1",
            name: "Conflua",
            workspacePath: "D:/work/conflua",
            rawWorkspacePath: "D:\\work\\conflua",
            repositoryKey: "github.com/preflite/conflua",
          },
          {
            id: "r-local-2",
            name: "Conflua Alt",
            workspacePath: "D:/work/conflua-alt",
            rawWorkspacePath: "D:\\work\\conflua-alt",
            repositoryKey: "github.com/preflite/conflua",
          },
        ],
      },
      peers: [
        {
          deviceKey: "device:dev-mac",
          serverDeviceId: "dev-mac",
          label: "MacBook Pro",
          liveStatus: "online",
          preferredTargetId: "peer-mac-1",
          targetIds: ["peer-mac-1"],
          rooms: [
            {
              id: "r-mac-1",
              name: "Conflua",
              workspacePath: "/Users/me/conflua",
              rawWorkspacePath: "/Users/me/conflua",
              repositoryKey: "github.com/preflite/conflua",
            },
          ],
          syncedAt: "2026-12-17T01:00:00Z",
        },
        {
          deviceKey: "device:dev-linux",
          serverDeviceId: "dev-linux",
          label: "Linux Box",
          liveStatus: "unauthorized",
          preferredTargetId: "peer-linux-1",
          targetIds: ["peer-linux-1"],
          rooms: [
            {
              id: "r-linux-1",
              name: "Conflua",
              workspacePath: "/srv/conflua",
              rawWorkspacePath: "/srv/conflua",
              repositoryKey: "github.com/preflite/conflua",
            },
          ],
          syncedAt: "2026-12-17T01:00:00Z",
        },
      ],
    });

    const router = createTestRouter();
    await router.push({ name: "room-entry", params: { roomId: "r-local-1" } });
    await router.isReady();
    const pushSpy = vi.spyOn(router, "push");

    const roomsStore = useRoomsStore();
    roomsStore.rooms = [
      {
        id: "r-local-1",
        name: "Conflua",
        workspacePath: "D:/work/conflua",
        rawWorkspacePath: "D:\\work\\conflua",
        description: "",
        repositoryKey: "github.com/preflite/conflua",
      },
      {
        id: "r-local-2",
        name: "Conflua Alt",
        workspacePath: "D:/work/conflua-alt",
        rawWorkspacePath: "D:\\work\\conflua-alt",
        description: "",
        repositoryKey: "github.com/preflite/conflua",
      },
    ];
    roomsStore.recentRoomId = "r-local-1";

    const switchTarget = vi.fn();
    const host = mountShuttleHost({ router, withDesktopSwitcher: true, switchTarget });
    await flushPromises();

    expect(host.shuttle.mode.value).toBe("desktop");
    expect(host.shuttle.loading.value).toBe(false);
    expect(host.shuttle.visible.value).toBe(true);
    expect(host.shuttle.deviceCount.value).toBe(3);

    // Fresh cache: opening the menu within TTL skips redundant backend probe.
    const callsAfterInitialLoad = fetchPeerProjectsIndexMock.mock.calls.length;
    host.shuttle.refreshOnOpen();
    await flushPromises();
    expect(fetchPeerProjectsIndexMock).toHaveBeenCalledTimes(callsAfterInitialLoad);

    // Explicit manual refresh forces refresh: true.
    host.shuttle.refreshNow();
    await flushPromises();
    expect(fetchPeerProjectsIndexMock).toHaveBeenCalledTimes(callsAfterInitialLoad + 1);
    expect(fetchPeerProjectsIndexMock).toHaveBeenLastCalledWith(
      expect.objectContaining({ refresh: true }),
    );

    // 1. Same device, second local checkout navigates directly via router
    const localEntry = host.shuttle.entries.value.find((e) => e.key === "local")!;
    expect(await host.shuttle.shuttleTo(localEntry, localEntry.rooms[1])).toBe(true);
    expect(pushSpy).toHaveBeenCalledWith({
      name: "room-entry",
      params: { roomId: "r-local-2" },
    });

    // 2. Authorized peer switches with destination
    const macEntry = host.shuttle.entries.value.find((e) => e.key === "device:dev-mac")!;
    checkPeerAccessMock.mockResolvedValueOnce({ state: "authorized", target: peerMac });
    expect(await host.shuttle.shuttleTo(macEntry, macEntry.rooms[0])).toBe(true);
    expect(switchTarget).toHaveBeenCalledWith(peerMac, {
      roomId: "r-mac-1",
      repositoryKey: "github.com/preflite/conflua",
    });

    // 3. Unpaired peer opens pairing modal with destination preserved
    const linuxEntry = host.shuttle.entries.value.find((e) => e.key === "device:dev-linux")!;
    checkPeerAccessMock.mockResolvedValueOnce({ state: "unpaired", target: peerLinux });
    expect(await host.shuttle.shuttleTo(linuxEntry, linuxEntry.rooms[0])).toBe(true);
    expect(host.peerSwitcher.pairing.value).toEqual(peerLinux);
    expect(host.peerSwitcher.pairingDestination.value).toEqual({
      roomId: "r-linux-1",
      repositoryKey: "github.com/preflite/conflua",
    });

    // 4. Offline peer shows unreachable toast and stays on current page
    const toasts = useToastsStore();
    checkPeerAccessMock.mockResolvedValueOnce({ state: "offline", target: peerMac });
    expect(await host.shuttle.shuttleTo(macEntry, macEntry.rooms[0])).toBe(false);
    expect(toasts.items.at(-1)).toMatchObject({
      tone: "error",
      message: { key: "remote.unreachableToast", params: { device: "MacBook Pro" } },
    });

    host.unmount();
  });

  it("exposes loading state while initial peer projects index is pending and hides it once resolved", async () => {
    const peerMac = desktopPeer({
      targetId: "peer-mac-1",
      label: "MacBook Pro",
      serverDeviceId: "dev-mac",
      status: "authorized",
    });
    listPeerDirectoryMock.mockResolvedValue({
      targets: [peerMac],
      localLabel: "HOME-PC",
    });
    let resolveProjects!: (value: unknown) => void;
    fetchPeerProjectsIndexMock.mockReturnValue(
      new Promise((resolve) => {
        resolveProjects = resolve;
      }),
    );

    const router = createTestRouter();
    await router.push({ name: "room-entry", params: { roomId: "r-local-1" } });
    await router.isReady();

    const roomsStore = useRoomsStore();
    roomsStore.rooms = [
      {
        id: "r-local-1",
        name: "Conflua",
        workspacePath: "D:/work/conflua",
        rawWorkspacePath: "D:\\work\\conflua",
        description: "",
        repositoryKey: "github.com/preflite/conflua",
      },
    ];
    roomsStore.recentRoomId = "r-local-1";

    const host = mountShuttleHost({ router, withDesktopSwitcher: true });
    await flushPromises();

    expect(host.shuttle.visible.value).toBe(false);
    expect(host.shuttle.loading.value).toBe(true);

    resolveProjects({
      localDevice: {
        serverDeviceId: "dev-local",
        label: "HOME-PC",
        rooms: [
          {
            id: "r-local-1",
            name: "Conflua",
            workspacePath: "D:/work/conflua",
            rawWorkspacePath: "D:\\work\\conflua",
            repositoryKey: "github.com/preflite/conflua",
          },
        ],
      },
      peers: [
        {
          deviceKey: "device:dev-mac",
          serverDeviceId: "dev-mac",
          label: "MacBook Pro",
          liveStatus: "online",
          preferredTargetId: "peer-mac-1",
          targetIds: ["peer-mac-1"],
          rooms: [
            {
              id: "r-mac-1",
              name: "Conflua",
              workspacePath: "/Users/me/conflua",
              rawWorkspacePath: "/Users/me/conflua",
              repositoryKey: "github.com/preflite/conflua",
            },
          ],
          syncedAt: "2026-12-17T01:00:00Z",
        },
      ],
    });
    await flushPromises();

    expect(host.shuttle.loading.value).toBe(false);
    expect(host.shuttle.visible.value).toBe(true);
    host.unmount();
  });

  it("syncs Android projects, calls connectDeviceProject, and handles failure events", async () => {
    const listeners = new Map<string, Set<(event: Event) => void>>();
    const syncDeviceProjects = vi.fn(() => JSON.stringify({ ok: true }));
    const probeDeviceStatuses = vi.fn(() => JSON.stringify({ ok: true }));
    const connectDeviceProject = vi.fn(() =>
      JSON.stringify({ ok: true, pending: true, requestId: "req-and-1" }),
    );
    const getDeviceProjectsIndex = vi.fn(() =>
      JSON.stringify({
        ok: true,
        devices: [
          {
            deviceId: "and-1",
            serverDeviceId: "pc-1",
            label: "Home PC",
            isActive: true,
            projects: [
              {
                id: "r-1",
                name: "Conflua",
                workspacePath: "D:/work/conflua",
                repositoryKey: "github.com/preflite/conflua",
              },
            ],
          },
          {
            deviceId: "and-2",
            serverDeviceId: "pc-2",
            label: "Office Mac",
            isActive: false,
            projects: [
              {
                id: "r-2",
                name: "Conflua",
                workspacePath: "/Users/me/conflua",
                repositoryKey: "github.com/preflite/conflua",
              },
            ],
          },
        ],
      }),
    );

    vi.stubGlobal("window", {
      localStorage: memoryStorage(),
      sessionStorage: memoryStorage(),
      location: { pathname: "/room/r-1", search: "", origin: "https://gate.example.com" },
      __confluaAndroidShell: {
        getShellInfo: () =>
          JSON.stringify({
            apiVersion: 6,
            platform: "android",
            appVersion: "1.5.0",
            deviceLabel: "Pixel",
            activeDeviceId: "and-1",
            activeEndpointId: "ep-1",
            devices: [],
            deviceCount: 2,
            canScanQr: false,
          }),
        syncDeviceProjects,
        getDeviceProjectsIndex,
        probeDeviceStatuses,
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

    const router = createTestRouter();
    await router.push({ name: "room-entry", params: { roomId: "r-1" } });
    await router.isReady();

    const roomsStore = useRoomsStore();
    roomsStore.rooms = [
      {
        id: "r-1",
        name: "Conflua",
        workspacePath: "D:/work/conflua",
        rawWorkspacePath: "D:\\work\\conflua",
        description: "",
        repositoryKey: "github.com/preflite/conflua",
      },
    ];
    roomsStore.recentRoomId = "r-1";

    const host = mountShuttleHost({ router });
    await flushPromises();

    expect(host.shuttle.mode.value).toBe("android");
    expect(syncDeviceProjects).toHaveBeenCalledTimes(1);
    expect(host.shuttle.visible.value).toBe(true);

    // Opening or manually refreshing triggers native passive status probing and live updates.
    host.shuttle.refreshOnOpen();
    expect(probeDeviceStatuses).toHaveBeenCalledTimes(1);
    expect(host.shuttle.refreshing.value).toBe(true);

    for (const fn of listeners.get(ANDROID_DEVICE_STATUSES_CHANGED_EVENT) ?? []) {
      fn({ detail: { statuses: { "and-2": "checking" } } } as CustomEvent);
    }
    expect(host.shuttle.entries.value.find((e) => e.key === "android:and-2")?.liveStatus).toBe(
      "checking",
    );
    expect(host.shuttle.refreshing.value).toBe(true);

    for (const fn of listeners.get(ANDROID_DEVICE_STATUSES_CHANGED_EVENT) ?? []) {
      fn({ detail: { statuses: { "and-2": "offline" } } } as CustomEvent);
    }
    expect(host.shuttle.entries.value.find((e) => e.key === "android:and-2")?.liveStatus).toBe(
      "offline",
    );
    expect(host.shuttle.refreshing.value).toBe(false);

    // Back to online before testing switch-failure immediate offline mark.
    for (const fn of listeners.get(ANDROID_DEVICE_STATUSES_CHANGED_EVENT) ?? []) {
      fn({ detail: { statuses: { "and-2": "online" } } } as CustomEvent);
    }
    expect(host.shuttle.entries.value.find((e) => e.key === "android:and-2")?.liveStatus).toBe(
      "online",
    );

    const targetEntry = host.shuttle.entries.value.find((e) => e.key === "android:and-2")!;
    expect(await host.shuttle.shuttleTo(targetEntry, targetEntry.rooms[0])).toBe(true);
    expect(connectDeviceProject).toHaveBeenCalledWith(
      "and-2",
      "r-2",
      "github.com/preflite/conflua",
    );
    expect(host.shuttle.switchingKey.value).toBe("android:and-2");

    // Stale failure event for another request must not overwrite live status or pending switch.
    for (const fn of listeners.get(ANDROID_DEVICE_PROJECT_SWITCH_RESULT_EVENT) ?? []) {
      fn({
        detail: {
          requestId: "req-stale",
          ok: false,
          deviceId: "and-2",
          error: "device_offline",
          message: "Offline",
        },
      } as CustomEvent);
    }
    expect(host.shuttle.switchingKey.value).toBe("android:and-2");
    expect(host.shuttle.entries.value.find((e) => e.key === "android:and-2")?.liveStatus).toBe(
      "online",
    );

    // Simulate native failure event
    for (const fn of listeners.get(ANDROID_DEVICE_PROJECT_SWITCH_RESULT_EVENT) ?? []) {
      fn({
        detail: {
          requestId: "req-and-1",
          ok: false,
          deviceId: "and-2",
          error: "device_offline",
          message: "Offline",
        },
      } as CustomEvent);
    }

    const toasts = useToastsStore();
    expect(host.shuttle.switchingKey.value).toBeNull();
    expect(host.shuttle.entries.value.find((e) => e.key === "android:and-2")?.liveStatus).toBe(
      "offline",
    );
    expect(toasts.items.at(-1)).toMatchObject({
      tone: "error",
      message: { key: "remote.unreachableToast", params: { device: "Office Mac" } },
    });

    host.unmount();
  });

  it("queries sibling Gate devices and routes authorized or unpaired targets with ?repo=", async () => {
    enableRemoteMode("pc-home-01");
    markAuthorized("pc-home-01", "Home PC");
    rememberInstance("pc-work-02", "Office Mac");
    rememberInstance("pc-lab-03", "Lab PC");

    fetchRoomsForGateDeviceMock.mockImplementation(async (deviceId: string) => {
      if (deviceId === "pc-work-02") {
        return [
          {
            id: "r-work-1",
            name: "Conflua",
            workspacePath: "/Users/me/conflua",
            rawWorkspacePath: "/Users/me/conflua",
            description: "",
            repositoryKey: "github.com/preflite/conflua",
          },
        ];
      }
      throw new ApiClientError("Revoked", "http_error", { code: "grant_revoked", status: 401 });
    });

    const router = createTestRouter();
    await router.push({
      name: "room-entry",
      params: { roomId: "r-home-1" },
      query: { device: "pc-home-01" },
    });
    await router.isReady();
    const pushSpy = vi.spyOn(router, "push");

    const roomsStore = useRoomsStore();
    roomsStore.rooms = [
      {
        id: "r-home-1",
        name: "Conflua",
        workspacePath: "D:/work/conflua",
        rawWorkspacePath: "D:\\work\\conflua",
        description: "",
        repositoryKey: "github.com/preflite/conflua",
      },
    ];
    roomsStore.recentRoomId = "r-home-1";

    const host = mountShuttleHost({ router });
    await flushPromises();

    expect(host.shuttle.mode.value).toBe("gate");
    // On-demand Gate probing: workspace entry must NOT eagerly query sibling Gate devices.
    expect(fetchRoomsForGateDeviceMock).not.toHaveBeenCalled();
    expect(host.shuttle.visible.value).toBe(true);

    // Opening the shuttle menu triggers sibling Gate /api/rooms probes on demand.
    host.shuttle.refreshOnOpen();
    await flushPromises();
    expect(fetchRoomsForGateDeviceMock).toHaveBeenCalledWith("pc-work-02", expect.any(AbortSignal));
    const probeCallsAfterOpen = fetchRoomsForGateDeviceMock.mock.calls.length;

    // Re-opening within TTL reuses cached sibling Gate rooms without re-probing.
    host.shuttle.refreshOnOpen();
    await flushPromises();
    expect(fetchRoomsForGateDeviceMock).toHaveBeenCalledTimes(probeCallsAfterOpen);
    expect(host.shuttle.visible.value).toBe(true);

    const workEntry = host.shuttle.entries.value.find((e) => e.key === "device:pc-work-02")!;
    // Unpaired routes to /remote/pair with encoded redirect carrying ?repo=
    checkGateAccessMock.mockResolvedValueOnce({ state: "unpaired", serverDeviceId: "pc-work-02" });
    expect(await host.shuttle.shuttleTo(workEntry, workEntry.rooms[0])).toBe(true);
    expect(pushSpy).toHaveBeenLastCalledWith({
      name: "remote-pair",
      query: {
        device: "pc-work-02",
        redirect: "/room/r-work-1?repo=github.com%2Fpreflite%2Fconflua",
      },
    });

    // Return to workspace route and verify authorized direct shuttle
    await router.push({
      name: "room-entry",
      params: { roomId: "r-home-1" },
      query: { device: "pc-home-01" },
    });
    checkGateAccessMock.mockResolvedValueOnce({
      state: "authorized",
      serverDeviceId: "pc-work-02",
    });
    expect(await host.shuttle.shuttleTo(workEntry, workEntry.rooms[0])).toBe(true);
    expect(pushSpy).toHaveBeenLastCalledWith({
      name: "room-entry",
      params: { roomId: "r-work-1" },
      query: {
        device: "pc-work-02",
        repo: "github.com/preflite/conflua",
      },
    });

    host.unmount();
  });

  it("races multi-endpoint desktop peers in parallel and falls back to authorized Gate after short LAN grace", async () => {
    vi.useFakeTimers();
    try {
      const peerLan = desktopPeer({
        targetId: "peer-dual-lan",
        label: "Dual PC",
        mode: "lan",
        baseUrl: "http://192.168.1.50:9082",
        serverDeviceId: "dev-dual",
        status: "authorized",
      });
      const peerGate = desktopPeer({
        targetId: "peer-dual-gate",
        label: "Dual PC",
        mode: "gate",
        baseUrl: "https://gate.example.com",
        serverDeviceId: "dev-dual",
        status: "authorized",
      });
      listPeerDirectoryMock.mockResolvedValue({
        targets: [peerLan, peerGate],
        localLabel: "HOME-PC",
      });
      fetchPeerProjectsIndexMock.mockResolvedValue({
        localDevice: {
          serverDeviceId: "dev-local",
          label: "HOME-PC",
          rooms: [
            {
              id: "r-local-1",
              name: "Conflua",
              workspacePath: "D:/work/conflua",
              rawWorkspacePath: "D:\\work\\conflua",
              repositoryKey: "github.com/preflite/conflua",
            },
          ],
        },
        peers: [
          {
            deviceKey: "device:dev-dual",
            serverDeviceId: "dev-dual",
            label: "Dual PC",
            liveStatus: "online",
            preferredTargetId: "peer-dual-lan",
            targetIds: ["peer-dual-lan", "peer-dual-gate"],
            rooms: [
              {
                id: "r-dual-1",
                name: "Conflua",
                workspacePath: "/Users/me/conflua",
                rawWorkspacePath: "/Users/me/conflua",
                repositoryKey: "github.com/preflite/conflua",
              },
            ],
            syncedAt: "2026-12-17T01:00:00Z",
          },
        ],
      });

      const router = createTestRouter();
      await router.push({ name: "room-entry", params: { roomId: "r-local-1" } });
      await router.isReady();

      const roomsStore = useRoomsStore();
      roomsStore.rooms = [
        {
          id: "r-local-1",
          name: "Conflua",
          workspacePath: "D:/work/conflua",
          rawWorkspacePath: "D:\\work\\conflua",
          description: "",
          repositoryKey: "github.com/preflite/conflua",
        },
      ];
      roomsStore.recentRoomId = "r-local-1";

      const switchTarget = vi.fn();
      const host = mountShuttleHost({ router, withDesktopSwitcher: true, switchTarget });
      await vi.runAllTimersAsync();

      const dualEntry = host.shuttle.entries.value.find((e) => e.key === "device:dev-dual")!;
      expect(dualEntry).toBeDefined();
      expect(host.peerSwitcher.liveStatuses.value["peer-dual-lan"]).toBe("online");

      // Case 1: LAN hangs, Gate responds authorized immediately -> adopts Gate after 400ms grace and aborts LAN
      let lanSignal: AbortSignal | undefined;
      checkPeerAccessMock.mockImplementation((targetId: string, signal?: AbortSignal) => {
        if (targetId === "peer-dual-lan") {
          lanSignal = signal;
          return new Promise(() => undefined);
        }
        return Promise.resolve({ state: "authorized", target: peerGate });
      });

      const gateFallbackPromise = host.shuttle.shuttleTo(dualEntry, dualEntry.rooms[0]);
      await vi.advanceTimersByTimeAsync(450);
      expect(await gateFallbackPromise).toBe(true);
      expect(lanSignal?.aborted).toBe(true);
      expect(switchTarget).toHaveBeenLastCalledWith(peerGate, {
        roomId: "r-dual-1",
        repositoryKey: "github.com/preflite/conflua",
      });

      // Case 2: LAN responds authorized immediately while Gate hangs -> adopts LAN immediately and aborts Gate
      let gateSignal: AbortSignal | undefined;
      checkPeerAccessMock.mockImplementation((targetId: string, signal?: AbortSignal) => {
        if (targetId === "peer-dual-gate") {
          gateSignal = signal;
          return new Promise(() => undefined);
        }
        return Promise.resolve({ state: "authorized", target: peerLan });
      });

      const lanFastPromise = host.shuttle.shuttleTo(dualEntry, dualEntry.rooms[0]);
      await vi.advanceTimersByTimeAsync(0);
      expect(await lanFastPromise).toBe(true);
      expect(gateSignal?.aborted).toBe(true);
      expect(switchTarget).toHaveBeenLastCalledWith(peerLan, {
        roomId: "r-dual-1",
        repositoryKey: "github.com/preflite/conflua",
      });

      host.unmount();
    } finally {
      vi.useRealTimers();
    }
  });

  it("reflects Connection Management offline status immediately and aligns fresh desktop refresh results", async () => {
    const peerMac = desktopPeer({
      targetId: "peer-mac-1",
      label: "MacBook Pro",
      serverDeviceId: "dev-mac",
      status: "authorized",
    });
    listPeerDirectoryMock.mockResolvedValue({
      targets: [peerMac],
      localLabel: "HOME-PC",
    });
    let serverStatus: "online" | "offline" | "unknown" = "online";
    fetchPeerProjectsIndexMock.mockImplementation(async () => ({
      localDevice: {
        serverDeviceId: "dev-local",
        label: "HOME-PC",
        rooms: [
          {
            id: "r-local-1",
            name: "Conflua",
            workspacePath: "D:/work/conflua",
            rawWorkspacePath: "D:\\work\\conflua",
            repositoryKey: "github.com/preflite/conflua",
          },
        ],
      },
      peers: [
        {
          deviceKey: "device:dev-mac",
          serverDeviceId: "dev-mac",
          label: "MacBook Pro",
          liveStatus: serverStatus,
          preferredTargetId: "peer-mac-1",
          targetIds: ["peer-mac-1"],
          rooms: [
            {
              id: "r-mac-1",
              name: "Conflua",
              workspacePath: "/Users/me/conflua",
              rawWorkspacePath: "/Users/me/conflua",
              repositoryKey: "github.com/preflite/conflua",
            },
          ],
          syncedAt: "2026-12-17T01:00:00Z",
        },
      ],
    }));

    const router = createTestRouter();
    await router.push({ name: "room-entry", params: { roomId: "r-local-1" } });
    await router.isReady();
    const roomsStore = useRoomsStore();
    roomsStore.rooms = [
      {
        id: "r-local-1",
        name: "Conflua",
        workspacePath: "D:/work/conflua",
        rawWorkspacePath: "D:\\work\\conflua",
        description: "",
        repositoryKey: "github.com/preflite/conflua",
      },
    ];
    roomsStore.recentRoomId = "r-local-1";

    const host = mountShuttleHost({ router, withDesktopSwitcher: true });
    await flushPromises();

    // Mark offline in Connection Management -> shuttle immediately shows offline.
    host.peerSwitcher.setLiveStatus("peer-mac-1", "offline");
    expect(host.shuttle.entries.value.find((e) => e.key === "device:dev-mac")?.liveStatus).toBe(
      "offline",
    );

    // Forced refresh returning online aligns peerSwitcher.liveStatuses so stale offline doesn't stick.
    serverStatus = "online";
    host.shuttle.refreshNow();
    await flushPromises();
    expect(host.peerSwitcher.liveStatuses.value["peer-mac-1"]).toBe("online");
    expect(host.shuttle.entries.value.find((e) => e.key === "device:dev-mac")?.liveStatus).toBe(
      "online",
    );

    // Unknown status triggers refreshOnOpen even within TTL.
    serverStatus = "unknown";
    host.peerSwitcher.pruneLiveStatuses([]);
    host.shuttle.refreshNow();
    await flushPromises();
    expect(host.shuttle.entries.value.find((e) => e.key === "device:dev-mac")?.liveStatus).toBe(
      "unknown",
    );

    serverStatus = "offline";
    const callsBeforeOpen = fetchPeerProjectsIndexMock.mock.calls.length;
    host.shuttle.refreshOnOpen();
    await flushPromises();
    expect(fetchPeerProjectsIndexMock).toHaveBeenCalledTimes(callsBeforeOpen + 1);
    expect(host.peerSwitcher.liveStatuses.value["peer-mac-1"]).toBe("offline");
    expect(host.shuttle.entries.value.find((e) => e.key === "device:dev-mac")?.liveStatus).toBe(
      "offline",
    );

    host.unmount();
  });

  it("re-probes Gate siblings on open when a cached sibling still has unknown liveStatus", async () => {
    const storage = memoryStorage();
    storage.setItem(
      "conflua:remote:project-index",
      JSON.stringify({
        "pc-work-02": [
          {
            id: "r-work-1",
            name: "Conflua",
            workspacePath: "/Users/me/conflua",
            repositoryKey: "github.com/preflite/conflua",
          },
        ],
      }),
    );
    vi.stubGlobal("window", {
      localStorage: storage,
      sessionStorage: memoryStorage(),
      location: { pathname: "/", search: "", origin: "https://gate.example.com" },
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    });
    enableRemoteMode("pc-home-01");
    markAuthorized("pc-home-01", "Home PC");
    rememberInstance("pc-work-02", "Office Mac");

    fetchRoomsForGateDeviceMock.mockRejectedValue(new Error("offline"));

    const router = createTestRouter();
    await router.push({
      name: "room-entry",
      params: { roomId: "r-home-1" },
      query: { device: "pc-home-01" },
    });
    await router.isReady();
    const roomsStore = useRoomsStore();
    roomsStore.rooms = [
      {
        id: "r-home-1",
        name: "Conflua",
        workspacePath: "D:/work/conflua",
        rawWorkspacePath: "D:\\work\\conflua",
        description: "",
        repositoryKey: "github.com/preflite/conflua",
      },
    ];
    roomsStore.recentRoomId = "r-home-1";

    const host = mountShuttleHost({ router });
    await flushPromises();
    expect(host.shuttle.entries.value.find((e) => e.key === "device:pc-work-02")?.liveStatus).toBe(
      "unknown",
    );

    host.shuttle.refreshOnOpen();
    await flushPromises();
    expect(fetchRoomsForGateDeviceMock).toHaveBeenCalledTimes(1);
    expect(host.shuttle.entries.value.find((e) => e.key === "device:pc-work-02")?.liveStatus).toBe(
      "offline",
    );

    host.unmount();
  });
});
