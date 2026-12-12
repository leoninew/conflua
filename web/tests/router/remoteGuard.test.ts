import { createPinia, setActivePinia } from "pinia";
import axios from "axios";
import type { AxiosAdapter, AxiosResponse, InternalAxiosRequestConfig } from "axios";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createMemoryHistory } from "vue-router";

vi.mock("@/domains/remote/ClientSettingsPage.vue", () => ({ default: {} }));
vi.mock("@/domains/remote/ConnectionsPage.vue", () => ({ default: {} }));
vi.mock("@/domains/remote/PairingView.vue", () => ({ default: {} }));
vi.mock("@/domains/room/RoomPage.vue", () => ({ default: {} }));
vi.mock("@/domains/settings/SettingsPage.vue", () => ({ default: {} }));

import {
  buildAuthorizedTarget,
  migrateLegacyKnownInstancesToAndroid,
  resetRemoteProbeForTest,
  verifyRemoteAccess,
} from "@/domains/remote/remoteNavigation";
import { createAppRouter } from "@/router";
import { apiClient } from "@/services/api";
import {
  enableRemoteMode,
  initializeRemoteContextFromLocation,
  markAuthorized,
  notifyRemoteRevoked,
  resetRemoteContextForTest,
  selectDesktopPeer,
  useRemoteContext,
} from "@/services/remoteContext";
import { bindRemoteStoreLifecycle } from "@/stores/remoteSession";
import { useRoomsStore } from "@/stores/rooms";
import { desktopPeer } from "../fixtures/desktopPeer";

const adapterMock = vi.fn();
let originalAdapter: typeof apiClient.defaults.adapter;

function mockResponse<T>(
  data: T,
  status = 200,
  headers: Record<string, string> = { "content-type": "application/json" },
): AxiosResponse<T> {
  return {
    config: {} as InternalAxiosRequestConfig,
    data,
    headers,
    status,
    statusText: "",
  };
}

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

describe("remote router guard", () => {
  let unbindStores: (() => void) | undefined;

  beforeEach(() => {
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    adapterMock.mockReset();
    originalAdapter = apiClient.defaults.adapter;
    apiClient.defaults.adapter = adapterMock as AxiosAdapter;
    const pinia = createPinia();
    setActivePinia(pinia);
    unbindStores = bindRemoteStoreLifecycle(pinia);
    vi.stubGlobal("window", {
      localStorage: memoryStorage(),
      sessionStorage: memoryStorage(),
      location: { pathname: "/", search: "" },
    });
  });

  afterEach(() => {
    unbindStores?.();
    apiClient.defaults.adapter = originalAdapter;
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    vi.unstubAllGlobals();
  });

  it("keeps desktop pywebview on business routes, blocks /remote, and always routes settings and connections to /preferences", async () => {
    vi.stubGlobal("window", {
      pywebview: { api: {} },
      localStorage: memoryStorage(),
      location: { pathname: "/", search: "" },
    });
    const appRouter = createAppRouter(createMemoryHistory());

    await appRouter.push("/remote");
    expect(appRouter.currentRoute.value.name).toBe("room");
    expect(adapterMock).not.toHaveBeenCalled();

    // Local PC without activePeer can open /preferences, /client-settings redirects to /preferences,
    // and /connections redirects to /preferences#settings-remote-hosts
    await appRouter.push("/preferences");
    expect(appRouter.currentRoute.value.name).toBe("preferences");
    await appRouter.push("/client-settings");
    expect(appRouter.currentRoute.value.name).toBe("preferences");
    await appRouter.push("/connections");
    expect(appRouter.currentRoute.value.name).toBe("preferences");
    expect(appRouter.currentRoute.value.hash).toBe("#settings-remote-hosts");

    // Controlling a remote peer still opens local /preferences and redirects /connections & /client-settings to /preferences
    await appRouter.push("/");
    selectDesktopPeer(desktopPeer({ targetId: "peer-1", status: "authorized" }));
    await appRouter.push("/preferences#settings-remote-hosts");
    expect(appRouter.currentRoute.value.name).toBe("preferences");
    expect(appRouter.currentRoute.value.hash).toBe("#settings-remote-hosts");
    await appRouter.push("/connections");
    expect(appRouter.currentRoute.value.name).toBe("preferences");
    expect(appRouter.currentRoute.value.hash).toBe("#settings-remote-hosts");
    await appRouter.push("/client-settings");
    expect(appRouter.currentRoute.value.name).toBe("preferences");
  });

  it("leaves local web untouched when /gate/access returns HTML fallback", async () => {
    adapterMock.mockResolvedValue(
      mockResponse("<!doctype html><html></html>", 200, { "content-type": "text/html" }),
    );
    const appRouter = createAppRouter(createMemoryHistory());

    await appRouter.push("/");
    expect(appRouter.currentRoute.value.name).toBe("room");
    expect(useRemoteContext().remoteMode.value).toBe(false);
    expect(adapterMock.mock.calls.map(([config]) => config.url)).toEqual([
      "/gate/access",
      "/lan/access",
    ]);
  });

  it.each(["/channel/c1", "/remote/pair"])(
    "locks the LAN host on direct entry at %s and redirects without Gate routing",
    async (entry) => {
      initializeRemoteContextFromLocation({ pathname: entry, search: "" });
      const gate = mockResponse({ serverDeviceId: "pc-gate-01", state: "authorized" });
      const lan = mockResponse({
        mode: "lan",
        serverDeviceId: "pc-home-01",
        state: "unpaired",
        label: "Office",
      });
      adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) =>
        config.url === "/lan/access" ? lan : gate,
      );
      const appRouter = createAppRouter(createMemoryHistory());
      await appRouter.push(entry);
      expect(appRouter.currentRoute.value.name).toBe("remote-pair");
      expect(appRouter.currentRoute.value.query.device).toBeUndefined();
      expect(useRemoteContext().accessMode.value).toBe("lan");
      expect(useRemoteContext().lanLabel.value).toBe("Office");
      expect(window.localStorage.length).toBe(0);
      markAuthorized("pc-home-01");
      await appRouter.push(buildAuthorizedTarget("pc-home-01", "/channel/c1?tab=messages#unread"));
      expect(appRouter.currentRoute.value.fullPath).toBe("/channel/c1?tab=messages#unread");
      notifyRemoteRevoked("grant_revoked");
      await vi.waitFor(() => expect(appRouter.currentRoute.value.name).toBe("remote-pair"));
      expect(appRouter.currentRoute.value.query).toEqual({
        redirect: "/channel/c1?tab=messages#unread",
      });
      await appRouter.push("/remote?device=other");
      expect(appRouter.currentRoute.value.fullPath).toBe("/remote/pair");
      expect(useRemoteContext().serverDeviceId.value).toBe("pc-home-01");
      expect(adapterMock).toHaveBeenCalledTimes(2);
    },
  );

  it("starts both probes and opens LAN pairing while Gate is still pending", async () => {
    let gateSignal: InternalAxiosRequestConfig["signal"];
    adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) => {
      if (config.url === "/gate/access") {
        gateSignal = config.signal;
        return new Promise<AxiosResponse>((_resolve, reject) => {
          gateSignal?.addEventListener?.("abort", () => reject(new axios.CanceledError()), {
            once: true,
          });
        });
      }
      return mockResponse({ mode: "lan", serverDeviceId: "pc-home-01", state: "unpaired" });
    });
    const appRouter = createAppRouter(createMemoryHistory());
    const navigation = appRouter.push("/");
    await vi.waitFor(() => expect(gateSignal?.aborted).toBe(true));
    await navigation;
    expect(appRouter.currentRoute.value.name).toBe("remote-pair");
  });

  it("auto-detects a Gate on a plain entry after the LAN probe misses", async () => {
    adapterMock
      .mockResolvedValueOnce(mockResponse({ state: "authorized", serverDeviceId: "pc-home-01" }))
      .mockResolvedValueOnce(mockResponse({}, 200));
    const appRouter = createAppRouter(createMemoryHistory());
    await appRouter.push("/room/r1");
    expect(appRouter.currentRoute.value.fullPath).toBe("/room/r1?device=pc-home-01");
    expect(useRemoteContext().accessMode.value).toBe("gate");
  });

  it("redirects /preferences back to room in remote Gate and LAN modes", async () => {
    // 1) Gate mode redirects /preferences to room with device query
    adapterMock
      .mockResolvedValueOnce(mockResponse({ state: "authorized", serverDeviceId: "pc-home-01" }))
      .mockResolvedValueOnce(mockResponse({}, 200));
    const gateRouter = createAppRouter(createMemoryHistory());
    await gateRouter.push("/preferences?device=pc-home-01");
    expect(gateRouter.currentRoute.value.name).toBe("room");
    expect(gateRouter.currentRoute.value.query.device).toBe("pc-home-01");

    await gateRouter.push("/preferences");
    expect(gateRouter.currentRoute.value.name).toBe("room");
    expect(gateRouter.currentRoute.value.query.device).toBe("pc-home-01");

    // 2) LAN mode redirects /preferences to room without device query
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    adapterMock.mockReset();
    adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) =>
      config.url === "/lan/access"
        ? mockResponse({
            mode: "lan",
            serverDeviceId: "pc-lan-01",
            state: "authorized",
            label: "Desk",
          })
        : mockResponse({}, 404),
    );
    const lanRouter = createAppRouter(createMemoryHistory());
    await lanRouter.push("/preferences");
    expect(lanRouter.currentRoute.value.name).toBe("room");
    expect(lanRouter.currentRoute.value.query.device).toBeUndefined();
  });

  it("blocks /preferences on mobile clients even in local web mode while allowing /client-settings", async () => {
    adapterMock.mockResolvedValue(
      mockResponse("<!doctype html><html></html>", 200, { "content-type": "text/html" }),
    );

    // 1) Mobile viewport browser
    vi.stubGlobal("window", {
      localStorage: memoryStorage(),
      sessionStorage: memoryStorage(),
      location: { pathname: "/", search: "" },
      matchMedia: (query: string) => ({ matches: query.includes("720px") }),
    });
    const mobileRouter = createAppRouter(createMemoryHistory());
    await mobileRouter.push("/preferences");
    expect(mobileRouter.currentRoute.value.name).toBe("room");
    await mobileRouter.push("/client-settings");
    expect(mobileRouter.currentRoute.value.name).toBe("client-settings");

    // 2) Android shell (even on tablet/wide viewport)
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    vi.stubGlobal("window", {
      localStorage: memoryStorage(),
      sessionStorage: memoryStorage(),
      location: { pathname: "/", search: "" },
      matchMedia: () => ({ matches: false }),
      __confluaAndroidShell: {
        getShellInfo: () =>
          JSON.stringify({ apiVersion: 4, platform: "android", devices: [], deviceCount: 0 }),
      },
    });
    const androidRouter = createAppRouter(createMemoryHistory());
    await androidRouter.push("/preferences");
    expect(androidRouter.currentRoute.value.name).toBe("room");
    await androidRouter.push("/client-settings");
    expect(androidRouter.currentRoute.value.name).toBe("client-settings");
  });

  it("checks /gate/access on deep links, routes unpaired to /remote/pair, and preserves ?device=", async () => {
    adapterMock
      .mockResolvedValueOnce(mockResponse({ state: "unpaired", serverDeviceId: "pc-home-01" }))
      .mockResolvedValueOnce(mockResponse({ state: "authorized", serverDeviceId: "pc-home-01" }));

    const appRouter = createAppRouter(createMemoryHistory());
    await appRouter.push("/channel/0SD1234567890?device=pc-home-01");

    expect(appRouter.currentRoute.value.name).toBe("remote-pair");
    expect(appRouter.currentRoute.value.query).toEqual({
      device: "pc-home-01",
      redirect: "/channel/0SD1234567890?device=pc-home-01",
    });
    expect(useRemoteContext().knownInstances.value).toEqual([]);

    await appRouter.push("/room/r1?device=pc-home-01");
    expect(appRouter.currentRoute.value.name).toBe("room-entry");
    expect(appRouter.currentRoute.value.query.device).toBe("pc-home-01");
    expect(useRemoteContext().knownInstances.value.map((item) => item.serverDeviceId)).toEqual([
      "pc-home-01",
    ]);

    // Subsequent internal navigation without explicit ?device= keeps active device in URL
    await appRouter.push("/channel/c2");
    expect(appRouter.currentRoute.value.name).toBe("channel");
    expect(appRouter.currentRoute.value.query.device).toBe("pc-home-01");
  });

  it("rejects invalid device query IDs to /connections and resets stores when switching instances", async () => {
    const appRouter = createAppRouter(createMemoryHistory());

    await appRouter.push("/?device=bad!");
    expect(appRouter.currentRoute.value.name).toBe("connections");
    expect(appRouter.currentRoute.value.query.error).toBe("invalid_device_routing");

    adapterMock
      .mockResolvedValueOnce(mockResponse({ state: "authorized", serverDeviceId: "pc-home-01" }))
      .mockResolvedValueOnce(mockResponse({ state: "authorized", serverDeviceId: "pc-work-02" }));

    await appRouter.push("/?device=pc-home-01");
    const rooms = useRoomsStore();
    rooms.rooms = [
      { id: "r-home", name: "Home", workspacePath: "/h", rawWorkspacePath: "/h", description: "" },
    ];

    await appRouter.push("/?device=pc-work-02");
    expect(appRouter.currentRoute.value.query.device).toBe("pc-work-02");
    expect(rooms.rooms).toEqual([]);
  });

  it("redirects active workbench back to /remote/pair when grant is revoked", async () => {
    enableRemoteMode("pc-home-01");
    adapterMock.mockResolvedValueOnce(
      mockResponse({ state: "authorized", serverDeviceId: "pc-home-01" }),
    );
    const appRouter = createAppRouter(createMemoryHistory());
    await appRouter.push("/channel/0SD1234567890?device=pc-home-01");
    expect(appRouter.currentRoute.value.name).toBe("channel");

    notifyRemoteRevoked("grant_revoked");
    await vi.waitFor(() => {
      expect(appRouter.currentRoute.value.name).toBe("remote-pair");
    });

    expect(appRouter.currentRoute.value.query.device).toBe("pc-home-01");
    expect(appRouter.currentRoute.value.query.redirect).toBe(
      "/channel/0SD1234567890?device=pc-home-01",
    );
    expect(axios.AxiosHeaders).toBeDefined();
  });

  it("allows /connections in unpaired Gate, empty-instance Gate, unpaired LAN, and stays on revocation", async () => {
    // 1) Unpaired Gate instance can still open /connections without being bounced to /remote/pair
    enableRemoteMode("pc-offline-01");
    adapterMock.mockResolvedValue(
      mockResponse({ state: "offline", serverDeviceId: "pc-offline-01" }),
    );
    const gateRouter = createAppRouter(createMemoryHistory());
    await gateRouter.push("/connections");
    expect(gateRouter.currentRoute.value.name).toBe("connections");

    // Revocation while already on /connections keeps the user on /connections
    notifyRemoteRevoked("grant_revoked");
    await Promise.resolve();
    expect(gateRouter.currentRoute.value.name).toBe("connections");

    // 2) Gate with no active instance can also open /connections directly
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    adapterMock.mockReset();
    adapterMock
      .mockResolvedValueOnce(mockResponse({ state: "unpaired" }))
      .mockResolvedValueOnce(mockResponse({}, 200));
    const emptyGateRouter = createAppRouter(createMemoryHistory());
    await emptyGateRouter.push("/connections");
    expect(emptyGateRouter.currentRoute.value.name).toBe("connections");

    // 3) Unpaired LAN can open /connections directly
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    adapterMock.mockReset();
    adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) =>
      config.url === "/lan/access"
        ? mockResponse({
            mode: "lan",
            serverDeviceId: "pc-lan-01",
            state: "unpaired",
            label: "Desk",
          })
        : mockResponse({}, 404),
    );
    const lanRouter = createAppRouter(createMemoryHistory());
    await lanRouter.push("/connections");
    expect(lanRouter.currentRoute.value.name).toBe("connections");
  });

  it("allows /client-settings in unpaired/empty/authorized Gate and LAN modes and stays on revocation", async () => {
    // 1) Unpaired Gate instance can open /client-settings and stay when revoked
    enableRemoteMode("pc-offline-01");
    adapterMock.mockResolvedValue(
      mockResponse({ state: "offline", serverDeviceId: "pc-offline-01" }),
    );
    const gateRouter = createAppRouter(createMemoryHistory());
    await gateRouter.push("/client-settings");
    expect(gateRouter.currentRoute.value.name).toBe("client-settings");

    notifyRemoteRevoked("grant_revoked");
    await Promise.resolve();
    expect(gateRouter.currentRoute.value.name).toBe("client-settings");

    // 2) Gate with no active instance can open /client-settings directly
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    adapterMock.mockReset();
    adapterMock
      .mockResolvedValueOnce(mockResponse({ state: "unpaired" }))
      .mockResolvedValueOnce(mockResponse({}, 200));
    const emptyGateRouter = createAppRouter(createMemoryHistory());
    await emptyGateRouter.push("/client-settings");
    expect(emptyGateRouter.currentRoute.value.name).toBe("client-settings");

    // 3) Authorized Gate with ?device= can open /client-settings directly
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    adapterMock.mockReset();
    adapterMock
      .mockResolvedValueOnce(mockResponse({ state: "authorized", serverDeviceId: "pc-home-01" }))
      .mockResolvedValueOnce(mockResponse({}, 200));
    const authGateRouter = createAppRouter(createMemoryHistory());
    await authGateRouter.push("/client-settings?device=pc-home-01");
    expect(authGateRouter.currentRoute.value.name).toBe("client-settings");

    // 4) Unpaired LAN can open /client-settings directly
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    adapterMock.mockReset();
    adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) =>
      config.url === "/lan/access"
        ? mockResponse({
            mode: "lan",
            serverDeviceId: "pc-lan-01",
            state: "unpaired",
            label: "Desk",
          })
        : mockResponse({}, 404),
    );
    const lanRouter = createAppRouter(createMemoryHistory());
    await lanRouter.push("/client-settings");
    expect(lanRouter.currentRoute.value.name).toBe("client-settings");
  });

  it("enters workspace directly on Android cold start in Gate and LAN modes", async () => {
    vi.stubGlobal("window", {
      localStorage: memoryStorage(),
      sessionStorage: memoryStorage(),
      location: { pathname: "/", search: "" },
      __confluaAndroidShell: {
        getShellInfo: () =>
          JSON.stringify({ apiVersion: 4, platform: "android", devices: [], deviceCount: 0 }),
      },
    });
    adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) =>
      config.url === "/gate/access"
        ? mockResponse({ state: "authorized", serverDeviceId: "pc-home-01" })
        : mockResponse({}, 200),
    );

    // Cold start in Gate mode enters the chat room directly
    const coldGateRouter = createAppRouter(createMemoryHistory());
    await coldGateRouter.push("/");
    expect(coldGateRouter.currentRoute.value.name).toBe("room");

    // Cold start in LAN mode also enters the chat room directly
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) =>
      config.url === "/lan/access"
        ? mockResponse({
            mode: "lan",
            serverDeviceId: "pc-lan-01",
            state: "authorized",
            label: "Desk",
          })
        : mockResponse({}, 404),
    );
    const coldLanRouter = createAppRouter(createMemoryHistory());
    await coldLanRouter.push("/");
    expect(coldLanRouter.currentRoute.value.name).toBe("room");
  });

  it("enters workspace directly on mobile browser cold start and preserves explicit deep links", async () => {
    const session = memoryStorage();
    vi.stubGlobal("window", {
      localStorage: memoryStorage(),
      sessionStorage: session,
      location: { pathname: "/", search: "" },
      matchMedia: (query: string) => ({ matches: query.includes("720px") }),
    });
    adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) =>
      config.url === "/gate/access"
        ? mockResponse({ state: "authorized", serverDeviceId: "pc-home-01" })
        : mockResponse({}, 200),
    );

    const appRouter = createAppRouter(createMemoryHistory());
    await appRouter.push("/");
    expect(appRouter.currentRoute.value.name).toBe("room");

    // Explicit ?device= deep link on a fresh mobile session is preserved
    const freshSession = memoryStorage();
    vi.stubGlobal("window", {
      localStorage: memoryStorage(),
      sessionStorage: freshSession,
      location: { pathname: "/", search: "?device=pc-home-01" },
      matchMedia: (query: string) => ({ matches: query.includes("720px") }),
    });
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    const deepLinkRouter = createAppRouter(createMemoryHistory());
    await deepLinkRouter.push("/?device=pc-home-01");
    expect(deepLinkRouter.currentRoute.value.name).toBe("room");
    expect(deepLinkRouter.currentRoute.value.query.device).toBe("pc-home-01");
  });

  it("redirects empty-instance Gate entry and legacy /remote path to /connections", async () => {
    adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) => {
      if (config.url === "/gate/access") {
        const response = mockResponse(
          { code: "invalid_device_routing", error: "Missing device", requestId: "req-1" },
          400,
        );
        throw new axios.AxiosError("Bad Request", undefined, config, undefined, {
          ...response,
          config,
        });
      }
      return mockResponse("<!doctype html><html></html>", 200, { "content-type": "text/html" });
    });
    const firstLaunchRouter = createAppRouter(createMemoryHistory());
    await firstLaunchRouter.push("/");
    expect(firstLaunchRouter.currentRoute.value.name).toBe("connections");

    await firstLaunchRouter.push("/remote?error=invalid_device_routing");
    expect(firstLaunchRouter.currentRoute.value.name).toBe("connections");
    expect(firstLaunchRouter.currentRoute.value.query.error).toBe("invalid_device_routing");

    await firstLaunchRouter.push("/remote?device=pc-home-01");
    expect(firstLaunchRouter.currentRoute.value.name).toBe("connections");
  });

  it("lands Android V4 zero-device cold start on /connections, syncs auth state, and migrates legacy knownInstances", async () => {
    const syncDeviceEndpointState = vi.fn(() => JSON.stringify({ ok: true }));
    const v4ShellBase = {
      addDeviceAddress: () => JSON.stringify({ ok: true }),
      connectDevice: () => JSON.stringify({ ok: true }),
      connectDeviceEndpoint: () => JSON.stringify({ ok: true }),
      renameDevice: () => JSON.stringify({ ok: true }),
      removeDevice: () => JSON.stringify({ ok: true }),
      removeDeviceEndpoint: () => JSON.stringify({ ok: true }),
      syncDeviceEndpointState,
    };

    // 1) Zero-device Android V4 cold start falls back to /connections
    vi.stubGlobal("window", {
      localStorage: memoryStorage(),
      sessionStorage: memoryStorage(),
      location: { origin: "https://conflua.preflite.cn", pathname: "/", search: "" },
      __confluaAndroidShell: {
        ...v4ShellBase,
        getShellInfo: () =>
          JSON.stringify({
            apiVersion: 4,
            platform: "android",
            devices: [],
            deviceCount: 0,
          }),
      },
    });
    adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) =>
      config.url === "/gate/access"
        ? mockResponse({ state: "authorized", serverDeviceId: "pc-home-01" })
        : mockResponse({}, 200),
    );
    const emptyV4Router = createAppRouter(createMemoryHistory());
    await emptyV4Router.push("/");
    expect(emptyV4Router.currentRoute.value.name).toBe("connections");

    // 2) Explicit ?device= on Android V4 enters workspace directly and syncs authState
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    syncDeviceEndpointState.mockClear();
    vi.stubGlobal("window", {
      localStorage: memoryStorage(),
      sessionStorage: memoryStorage(),
      location: {
        origin: "https://conflua.preflite.cn",
        pathname: "/",
        search: "?device=pc-home-01",
      },
      __confluaAndroidShell: {
        ...v4ShellBase,
        getShellInfo: () =>
          JSON.stringify({
            apiVersion: 4,
            platform: "android",
            devices: [
              {
                id: "dev-1",
                serverDeviceId: "pc-home-01",
                label: "Home PC",
                labelCustomized: true,
                lastUsedAt: 1,
                endpoints: [
                  {
                    id: "ep-1",
                    mode: "gate",
                    origin: "https://conflua.preflite.cn",
                    serverDeviceId: "pc-home-01",
                    lastUsedAt: 1,
                    authState: "unknown",
                  },
                ],
              },
            ],
            deviceCount: 1,
          }),
      },
    });
    const directV4Router = createAppRouter(createMemoryHistory());
    await directV4Router.push("/?device=pc-home-01");
    expect(directV4Router.currentRoute.value.name).toBe("room");
    expect(syncDeviceEndpointState).toHaveBeenCalledWith(
      "gate",
      "https://conflua.preflite.cn",
      "pc-home-01",
      "",
      "authorized",
    );

    // 3) Migrates legacy knownInstances absent from Android V4 shellInfo.devices once
    syncDeviceEndpointState.mockClear();
    useRemoteContext().rememberInstance("pc-home-01", "Already Synced");
    useRemoteContext().rememberInstance("pc-legacy-02", "Legacy PC");
    expect(migrateLegacyKnownInstancesToAndroid()).toBe(1);
    expect(syncDeviceEndpointState).toHaveBeenCalledTimes(1);
    expect(syncDeviceEndpointState).toHaveBeenCalledWith(
      "gate",
      "https://conflua.preflite.cn",
      "pc-legacy-02",
      "Legacy PC",
      "unknown",
    );
    expect(migrateLegacyKnownInstancesToAndroid()).toBe(0);

    // 4) Upgrading user with legacy knownInstances migrates before empty-device landing check
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    const migratedDevices: Array<Record<string, unknown>> = [];
    const upgradingStorage = memoryStorage();
    upgradingStorage.setItem(
      "conflua:remote:instances",
      JSON.stringify([
        {
          serverDeviceId: "pc-upgraded-01",
          label: "Upgraded PC",
          lastUsedAt: "2026-12-11T00:00:00Z",
        },
      ]),
    );
    upgradingStorage.setItem("conflua:remote:current-instance", "pc-upgraded-01");
    vi.stubGlobal("window", {
      localStorage: upgradingStorage,
      sessionStorage: memoryStorage(),
      location: { origin: "https://conflua.preflite.cn", pathname: "/", search: "" },
      __confluaAndroidShell: {
        ...v4ShellBase,
        syncDeviceEndpointState: (
          mode: string,
          origin: string,
          serverDeviceId: string,
          label: string,
          authState: string,
        ) => {
          migratedDevices.push({
            id: `dev:${serverDeviceId}`,
            serverDeviceId,
            label: label || serverDeviceId,
            labelCustomized: Boolean(label),
            lastUsedAt: 1,
            endpoints: [
              {
                id: `ep:${serverDeviceId}`,
                mode,
                origin,
                serverDeviceId,
                lastUsedAt: 1,
                authState,
              },
            ],
          });
          return JSON.stringify({ ok: true });
        },
        getShellInfo: () =>
          JSON.stringify({
            apiVersion: 4,
            platform: "android",
            devices: migratedDevices,
            deviceCount: migratedDevices.length,
          }),
      },
    });
    initializeRemoteContextFromLocation();
    useRemoteContext().rememberInstance("pc-upgraded-01", "Upgraded PC");
    adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) =>
      config.url === "/gate/access"
        ? mockResponse({ state: "authorized", serverDeviceId: "pc-upgraded-01" })
        : mockResponse({}, 200),
    );
    const upgradingRouter = createAppRouter(createMemoryHistory());
    await upgradingRouter.push("/");
    expect(upgradingRouter.currentRoute.value.name).toBe("room");
    expect(migratedDevices).toHaveLength(1);

    // 5) Revocation mid-session syncs revoked state to Android V4 once and deduplicates repeat syncs
    const syncSpy = vi.fn(() => JSON.stringify({ ok: true }));
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    vi.stubGlobal("window", {
      localStorage: memoryStorage(),
      sessionStorage: memoryStorage(),
      location: { origin: "https://conflua.preflite.cn", pathname: "/", search: "" },
      __confluaAndroidShell: {
        ...v4ShellBase,
        syncDeviceEndpointState: syncSpy,
        getShellInfo: () =>
          JSON.stringify({
            apiVersion: 4,
            platform: "android",
            devices: [
              {
                id: "dev-1",
                serverDeviceId: "pc-home-01",
                label: "Home",
                labelCustomized: false,
                lastUsedAt: 1,
                endpoints: [
                  {
                    id: "ep-1",
                    mode: "gate",
                    origin: "https://conflua.preflite.cn",
                    serverDeviceId: "pc-home-01",
                    lastUsedAt: 1,
                    authState: "authorized",
                  },
                ],
              },
            ],
            deviceCount: 1,
          }),
      },
    });
    enableRemoteMode("pc-home-01");
    adapterMock.mockResolvedValue(
      mockResponse({ state: "authorized", serverDeviceId: "pc-home-01" }),
    );
    const revokeRouter = createAppRouter(createMemoryHistory());
    await revokeRouter.push("/channel/c1?device=pc-home-01");
    expect(syncSpy).toHaveBeenCalledTimes(1);
    expect(syncSpy).toHaveBeenLastCalledWith(
      "gate",
      "https://conflua.preflite.cn",
      "pc-home-01",
      "",
      "authorized",
    );

    notifyRemoteRevoked("grant_revoked");
    await vi.waitFor(() => expect(revokeRouter.currentRoute.value.name).toBe("remote-pair"));
    expect(syncSpy).toHaveBeenCalledTimes(2);
    expect(syncSpy).toHaveBeenLastCalledWith(
      "gate",
      "https://conflua.preflite.cn",
      "pc-home-01",
      "",
      "revoked",
    );
  });

  it("keeps offline, device_not_found, and error out of /remote/pair on H5 and maps verifyRemoteAccess accurately", async () => {
    // 1) verifyRemoteAccess maps device_not_found -> not_found and device_offline -> offline
    enableRemoteMode("pc-missing-01");
    const notFoundResp = mockResponse(
      { code: "device_not_found", error: "Missing", requestId: "req-404" },
      404,
    );
    adapterMock.mockRejectedValueOnce(
      new axios.AxiosError("Not Found", undefined, notFoundResp.config, undefined, notFoundResp),
    );
    await expect(verifyRemoteAccess("pc-missing-01")).resolves.toBe("not_found");
    expect(useRemoteContext().lastErrorCode.value).toBe("device_not_found");

    // 2) H5 workspace entry with offline instance redirects to /connections with error + failedInstance
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    adapterMock.mockResolvedValueOnce(
      mockResponse({ state: "offline", serverDeviceId: "pc-offline-01" }),
    );
    const h5Router = createAppRouter(createMemoryHistory());
    await h5Router.push("/channel/c1?device=pc-offline-01");
    expect(h5Router.currentRoute.value.name).toBe("connections");
    expect(h5Router.currentRoute.value.query).toEqual({
      error: "device_offline",
      failedInstance: "pc-offline-01",
    });

    // 3) Direct /remote/pair with device_not_found also falls back to /connections, never stays on pairing
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    adapterMock.mockRejectedValueOnce(
      new axios.AxiosError("Not Found", undefined, notFoundResp.config, undefined, notFoundResp),
    );
    const directPairRouter = createAppRouter(createMemoryHistory());
    await directPairRouter.push("/remote/pair?device=pc-missing-01");
    expect(directPairRouter.currentRoute.value.name).toBe("connections");
    expect(directPairRouter.currentRoute.value.query).toEqual({
      error: "device_not_found",
      failedInstance: "pc-missing-01",
    });

    // 4) Direct /remote/pair with upstream_timeout falls back to /connections
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    const timeoutResp = mockResponse(
      { code: "upstream_timeout", error: "Timeout", requestId: "req-504" },
      504,
    );
    adapterMock.mockRejectedValueOnce(
      new axios.AxiosError("Timeout", undefined, timeoutResp.config, undefined, timeoutResp),
    );
    const timeoutPairRouter = createAppRouter(createMemoryHistory());
    await timeoutPairRouter.push("/remote/pair?device=pc-timeout-01");
    expect(timeoutPairRouter.currentRoute.value.name).toBe("connections");
    expect(timeoutPairRouter.currentRoute.value.query).toEqual({
      error: "upstream_timeout",
      failedInstance: "pc-timeout-01",
    });

    // 5) Only unpaired or revoked enter /remote/pair
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    adapterMock.mockResolvedValueOnce(
      mockResponse({ state: "unpaired", serverDeviceId: "pc-unpaired-01" }),
    );
    const unpairedRouter = createAppRouter(createMemoryHistory());
    await unpairedRouter.push("/remote/pair?device=pc-unpaired-01");
    expect(unpairedRouter.currentRoute.value.name).toBe("remote-pair");
  });

  it("bridges /connections, /client-settings, and unreachable /remote/pair fallback to Android V5 local hub", async () => {
    const openConnections = vi.fn();
    const openConnectionsWithNotice = vi.fn();
    const openClientSettings = vi.fn();
    vi.stubGlobal("window", {
      localStorage: memoryStorage(),
      sessionStorage: memoryStorage(),
      location: { origin: "https://conflua.preflite.cn", pathname: "/", search: "" },
      __confluaAndroidShell: {
        getShellInfo: () =>
          JSON.stringify({
            apiVersion: 5,
            platform: "android",
            devices: [
              {
                id: "dev-1",
                serverDeviceId: "pc-home-01",
                label: "Home PC",
                labelCustomized: true,
                lastUsedAt: 1,
                endpoints: [],
              },
            ],
            deviceCount: 1,
          }),
        openConnections,
        openConnectionsWithNotice,
        openClientSettings,
      },
    });

    adapterMock.mockResolvedValueOnce(
      mockResponse({ state: "authorized", serverDeviceId: "pc-home-01" }),
    );
    const v5Router = createAppRouter(createMemoryHistory());
    await v5Router.push("/?device=pc-home-01");
    expect(v5Router.currentRoute.value.name).toBe("room");

    // Navigating to /connections or /client-settings on V5 opens local hub and keeps room route
    await v5Router.push("/connections");
    expect(openConnections).toHaveBeenCalledTimes(1);
    expect(v5Router.currentRoute.value.name).toBe("room");

    await v5Router.push("/client-settings");
    expect(openClientSettings).toHaveBeenCalledTimes(1);
    expect(v5Router.currentRoute.value.name).toBe("room");

    // Unreachable target on V5 calls openConnectionsWithNotice and never enters /remote/pair
    adapterMock.mockResolvedValueOnce(
      mockResponse({ state: "offline", serverDeviceId: "pc-offline-02" }),
    );
    await v5Router.push("/remote/pair?device=pc-offline-02");
    expect(openConnectionsWithNotice).toHaveBeenCalledWith(
      "pc-offline-02",
      "device_offline",
      expect.any(String),
    );
    expect(v5Router.currentRoute.value.name).toBe("room");
  });

  it("attempts silent device auth once on Android V6 before /remote/pair in Gate and LAN modes and falls back safely", async () => {
    const syncDeviceEndpointState = vi.fn(() => JSON.stringify({ ok: true }));
    const signDeviceAuthChallenge = vi.fn(
      (challengeId: string, nonce: string, targetServerDeviceId: string, accessMode: string) =>
        JSON.stringify({
          deviceId: "and-9f8e7d6c5b4a3210",
          signature: `sig:${challengeId}:${nonce}:${targetServerDeviceId}:${accessMode}`,
        }),
    );
    const makeV6Shell = (devices: unknown[]) => ({
      getShellInfo: () =>
        JSON.stringify({
          apiVersion: 6,
          platform: "android",
          devices,
          deviceCount: devices.length,
        }),
      getDeviceIdentity: () =>
        JSON.stringify({
          deviceId: "and-9f8e7d6c5b4a3210",
          keyAlgorithm: "ecdsa-p256",
          publicKey: "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEpub",
        }),
      signDeviceAuthChallenge,
      syncDeviceEndpointState,
    });

    // 1) Gate mode unpaired -> silent auth succeeds -> authorized + syncs Android + enters channel directly
    vi.stubGlobal("window", {
      localStorage: memoryStorage(),
      sessionStorage: memoryStorage(),
      location: {
        origin: "https://conflua.preflite.cn",
        pathname: "/channel/c1",
        search: "?device=pc-home-01",
      },
      __confluaAndroidShell: makeV6Shell([
        {
          id: "dev-1",
          serverDeviceId: "pc-home-01",
          label: "Home PC",
          labelCustomized: true,
          lastUsedAt: 1,
          endpoints: [],
        },
      ]),
    });
    adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) => {
      if (config.url === "/gate/access") {
        return mockResponse({ state: "unpaired", serverDeviceId: "pc-home-01" });
      }
      if (config.url === "/gate/auth/challenge") {
        return mockResponse({
          challengeId: "chl_1",
          nonce: "nonce_1",
          serverDeviceId: "pc-home-01",
          expiresAt: "2026-12-12T12:00:00Z",
        });
      }
      if (config.url === "/gate/auth/exchange") {
        return mockResponse({
          status: "authorized",
          serverDeviceId: "pc-home-01",
          grantId: "grant-gate-1",
        });
      }
      return mockResponse({}, 404);
    });
    const gateRouter = createAppRouter(createMemoryHistory());
    await gateRouter.push("/channel/c1?device=pc-home-01");
    expect(gateRouter.currentRoute.value.name).toBe("channel");
    expect(gateRouter.currentRoute.value.query.device).toBe("pc-home-01");
    expect(useRemoteContext().authState.value).toBe("authorized");
    expect(syncDeviceEndpointState).toHaveBeenLastCalledWith(
      "gate",
      "https://conflua.preflite.cn",
      "pc-home-01",
      "",
      "authorized",
    );

    // 2) LAN mode unpaired -> silent auth succeeds -> enters room directly
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    adapterMock.mockReset();
    syncDeviceEndpointState.mockClear();
    vi.stubGlobal("window", {
      localStorage: memoryStorage(),
      sessionStorage: memoryStorage(),
      location: { origin: "http://192.168.1.20:9082", pathname: "/", search: "" },
      __confluaAndroidShell: makeV6Shell([]),
    });
    adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) => {
      if (config.url === "/lan/access") {
        return mockResponse({
          mode: "lan",
          serverDeviceId: "pc-home-01",
          state: "unpaired",
          label: "Studio",
        });
      }
      if (config.url === "/lan/auth/challenge") {
        return mockResponse({
          challengeId: "chl_lan_1",
          nonce: "nonce_lan_1",
          serverDeviceId: "pc-home-01",
          expiresAt: "2026-12-12T12:00:00Z",
        });
      }
      if (config.url === "/lan/auth/exchange") {
        return mockResponse({
          status: "authorized",
          serverDeviceId: "pc-home-01",
          grantId: "grant-lan-1",
        });
      }
      return mockResponse({}, 404);
    });
    const lanRouter = createAppRouter(createMemoryHistory());
    await lanRouter.push("/");
    expect(lanRouter.currentRoute.value.name).toBe("room");
    expect(useRemoteContext().authState.value).toBe("authorized");
    expect(syncDeviceEndpointState).toHaveBeenLastCalledWith(
      "lan",
      "http://192.168.1.20:9082",
      "pc-home-01",
      "Studio",
      "authorized",
    );

    // 3) Direct /remote/pair on Android V6 with revoked state -> silent auth succeeds -> redirects to room
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    adapterMock.mockReset();
    vi.stubGlobal("window", {
      localStorage: memoryStorage(),
      sessionStorage: memoryStorage(),
      location: {
        origin: "https://conflua.preflite.cn",
        pathname: "/remote/pair",
        search: "?device=pc-home-01",
      },
      __confluaAndroidShell: makeV6Shell([
        {
          id: "dev-1",
          serverDeviceId: "pc-home-01",
          label: "Home PC",
          labelCustomized: true,
          lastUsedAt: 1,
          endpoints: [],
        },
      ]),
    });
    adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) => {
      if (config.url === "/gate/access") {
        return mockResponse({ state: "revoked", serverDeviceId: "pc-home-01" });
      }
      if (config.url === "/gate/auth/challenge") {
        return mockResponse({
          challengeId: "chl_2",
          nonce: "nonce_2",
          serverDeviceId: "pc-home-01",
          expiresAt: "2026-12-12T12:00:00Z",
        });
      }
      if (config.url === "/gate/auth/exchange") {
        return mockResponse({
          status: "authorized",
          serverDeviceId: "pc-home-01",
          grantId: "grant-gate-2",
        });
      }
      return mockResponse({}, 404);
    });
    const directPairRouter = createAppRouter(createMemoryHistory());
    await directPairRouter.push("/remote/pair?device=pc-home-01&redirect=%2Froom%2Fr1");
    expect(directPairRouter.currentRoute.value.name).toBe("room-entry");
    expect(directPairRouter.currentRoute.value.query.device).toBe("pc-home-01");

    // 4) Silent auth failure (401 device_not_trusted) enters /remote/pair without re-entering/looping
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    adapterMock.mockReset();
    let challengeCount = 0;
    adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) => {
      if (config.url === "/gate/access") {
        return mockResponse({ state: "unpaired", serverDeviceId: "pc-home-01" });
      }
      if (config.url === "/gate/auth/challenge") {
        challengeCount += 1;
        const resp = mockResponse(
          { code: "device_not_trusted", error: "Not trusted", requestId: "req-401" },
          401,
        );
        throw new axios.AxiosError("Unauthorized", undefined, config, undefined, {
          ...resp,
          config,
        });
      }
      return mockResponse({}, 404);
    });
    const fallbackRouter = createAppRouter(createMemoryHistory());
    await fallbackRouter.push("/channel/c1?device=pc-home-01");
    expect(fallbackRouter.currentRoute.value.name).toBe("remote-pair");
    expect(challengeCount).toBe(1);
  });
});
