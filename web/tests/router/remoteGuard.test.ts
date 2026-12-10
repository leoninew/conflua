import { createPinia, setActivePinia } from "pinia";
import axios from "axios";
import type { AxiosAdapter, AxiosResponse, InternalAxiosRequestConfig } from "axios";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createMemoryHistory } from "vue-router";

vi.mock("@/domains/remote/ConnectionsPage.vue", () => ({ default: {} }));
vi.mock("@/domains/remote/InstancePickerView.vue", () => ({ default: {} }));
vi.mock("@/domains/remote/PairingView.vue", () => ({ default: {} }));
vi.mock("@/domains/room/RoomPage.vue", () => ({ default: {} }));
vi.mock("@/domains/settings/SettingsPage.vue", () => ({ default: {} }));

import {
  buildAuthorizedTarget,
  isAwaitingInitialDeviceSelection,
  resetRemoteProbeForTest,
} from "@/domains/remote/remoteNavigation";
import { createAppRouter } from "@/router";
import { apiClient } from "@/services/api";
import {
  enableRemoteMode,
  initializeRemoteContextFromLocation,
  markAuthorized,
  notifyRemoteRevoked,
  resetRemoteContextForTest,
  useRemoteContext,
} from "@/services/remoteContext";
import { bindRemoteStoreLifecycle } from "@/stores/remoteSession";
import { useRoomsStore } from "@/stores/rooms";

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

  it("keeps desktop pywebview on business routes and blocks /remote", async () => {
    vi.stubGlobal("window", {
      pywebview: { api: {} },
      localStorage: memoryStorage(),
      location: { pathname: "/", search: "" },
    });
    const appRouter = createAppRouter(createMemoryHistory());

    await appRouter.push("/remote");
    expect(appRouter.currentRoute.value.name).toBe("room");
    expect(adapterMock).not.toHaveBeenCalled();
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
      const gate = mockResponse({ instanceId: "pc-gate-01", state: "authorized" });
      const lan = mockResponse({
        mode: "lan",
        instanceId: "pc-home-01",
        state: "unpaired",
        label: "Office",
      });
      adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) =>
        config.url === "/lan/access" ? lan : gate,
      );
      const appRouter = createAppRouter(createMemoryHistory());
      await appRouter.push(entry);
      expect(appRouter.currentRoute.value.name).toBe("remote-pair");
      expect(appRouter.currentRoute.value.query.instance).toBeUndefined();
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
      await appRouter.push("/remote?instance=other");
      expect(appRouter.currentRoute.value.fullPath).toBe("/remote/pair");
      expect(useRemoteContext().instanceId.value).toBe("pc-home-01");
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
      return mockResponse({ mode: "lan", instanceId: "pc-home-01", state: "unpaired" });
    });
    const appRouter = createAppRouter(createMemoryHistory());
    const navigation = appRouter.push("/");
    await vi.waitFor(() => expect(gateSignal?.aborted).toBe(true));
    await navigation;
    expect(appRouter.currentRoute.value.name).toBe("remote-pair");
  });

  it("auto-detects a Gate on a plain entry after the LAN probe misses", async () => {
    adapterMock
      .mockResolvedValueOnce(mockResponse({ state: "authorized", instanceId: "pc-home-01" }))
      .mockResolvedValueOnce(mockResponse({}, 200));
    const appRouter = createAppRouter(createMemoryHistory());
    await appRouter.push("/preferences");
    expect(appRouter.currentRoute.value.fullPath).toBe("/preferences?instance=pc-home-01");
    expect(useRemoteContext().accessMode.value).toBe("gate");
  });

  it("checks /gate/access on deep links, routes unpaired to /remote/pair, and preserves ?instance=", async () => {
    adapterMock
      .mockResolvedValueOnce(mockResponse({ state: "unpaired", instanceId: "pc-home-01" }))
      .mockResolvedValueOnce(mockResponse({ state: "authorized", instanceId: "pc-home-01" }));

    const appRouter = createAppRouter(createMemoryHistory());
    await appRouter.push("/channel/0SD1234567890?instance=pc-home-01");

    expect(appRouter.currentRoute.value.name).toBe("remote-pair");
    expect(appRouter.currentRoute.value.query).toEqual({
      instance: "pc-home-01",
      redirect: "/channel/0SD1234567890?instance=pc-home-01",
    });
    expect(useRemoteContext().knownInstances.value).toEqual([]);

    await appRouter.push("/room/r1?instance=pc-home-01");
    expect(appRouter.currentRoute.value.name).toBe("room-entry");
    expect(appRouter.currentRoute.value.query.instance).toBe("pc-home-01");
    expect(useRemoteContext().knownInstances.value.map((item) => item.instanceId)).toEqual([
      "pc-home-01",
    ]);

    // Subsequent internal navigation without explicit ?instance= keeps active instance in URL
    await appRouter.push("/preferences");
    expect(appRouter.currentRoute.value.name).toBe("preferences");
    expect(appRouter.currentRoute.value.query.instance).toBe("pc-home-01");
  });

  it("rejects invalid instance query IDs and resets stores when switching instances", async () => {
    const appRouter = createAppRouter(createMemoryHistory());

    await appRouter.push("/?instance=bad!");
    expect(appRouter.currentRoute.value.name).toBe("remote-picker");
    expect(appRouter.currentRoute.value.query.error).toBe("invalid_instance_routing");

    adapterMock
      .mockResolvedValueOnce(mockResponse({ state: "authorized", instanceId: "pc-home-01" }))
      .mockResolvedValueOnce(mockResponse({ state: "authorized", instanceId: "pc-work-02" }));

    await appRouter.push("/?instance=pc-home-01");
    const rooms = useRoomsStore();
    rooms.rooms = [
      { id: "r-home", name: "Home", workspacePath: "/h", rawWorkspacePath: "/h", description: "" },
    ];

    await appRouter.push("/?instance=pc-work-02");
    expect(appRouter.currentRoute.value.query.instance).toBe("pc-work-02");
    expect(rooms.rooms).toEqual([]);
  });

  it("redirects active workbench back to /remote/pair when grant is revoked", async () => {
    enableRemoteMode("pc-home-01");
    adapterMock.mockResolvedValueOnce(
      mockResponse({ state: "authorized", instanceId: "pc-home-01" }),
    );
    const appRouter = createAppRouter(createMemoryHistory());
    await appRouter.push("/channel/0SD1234567890?instance=pc-home-01");
    expect(appRouter.currentRoute.value.name).toBe("channel");

    notifyRemoteRevoked("grant_revoked");
    await vi.waitFor(() => {
      expect(appRouter.currentRoute.value.name).toBe("remote-pair");
    });

    expect(appRouter.currentRoute.value.query.instance).toBe("pc-home-01");
    expect(appRouter.currentRoute.value.query.redirect).toBe(
      "/channel/0SD1234567890?instance=pc-home-01",
    );
    expect(axios.AxiosHeaders).toBeDefined();
  });

  it("allows /connections in unpaired Gate, empty-instance Gate, unpaired LAN, and stays on revocation", async () => {
    // 1) Unpaired Gate instance can still open /connections without being bounced to /remote/pair
    enableRemoteMode("pc-offline-01");
    adapterMock.mockResolvedValue(mockResponse({ state: "offline", instanceId: "pc-offline-01" }));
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
        ? mockResponse({ mode: "lan", instanceId: "pc-lan-01", state: "unpaired", label: "Desk" })
        : mockResponse({}, 404),
    );
    const lanRouter = createAppRouter(createMemoryHistory());
    await lanRouter.push("/connections");
    expect(lanRouter.currentRoute.value.name).toBe("connections");
  });

  it("lands on /connections on Android cold start in both Gate and LAN modes, then allows entering workspace", async () => {
    let pending = true;
    vi.stubGlobal("window", {
      localStorage: memoryStorage(),
      sessionStorage: memoryStorage(),
      location: { pathname: "/", search: "" },
      __confluaAndroidShell: {
        getShellInfo: () => JSON.stringify({ platform: "android", gatewayCount: 1 }),
        consumeInitialDeviceSelection: () => {
          const current = pending;
          pending = false;
          return current;
        },
      },
    });
    adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) =>
      config.url === "/gate/access"
        ? mockResponse({ state: "authorized", instanceId: "pc-home-01" })
        : mockResponse({}, 200),
    );

    const gateRouter = createAppRouter(createMemoryHistory());
    await gateRouter.push("/");
    expect(gateRouter.currentRoute.value.name).toBe("connections");
    expect(isAwaitingInitialDeviceSelection.value).toBe(true);

    // Selecting a device clears the initial landing flag and enters the room
    await gateRouter.push("/?instance=pc-home-01");
    expect(gateRouter.currentRoute.value.name).toBe("room");
    expect(isAwaitingInitialDeviceSelection.value).toBe(false);

    // Simulates gateway-switch recreate() in LAN mode where pending is false
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) =>
      config.url === "/lan/access"
        ? mockResponse({ mode: "lan", instanceId: "pc-lan-01", state: "authorized", label: "Desk" })
        : mockResponse({}, 404),
    );
    const recreatedLanRouter = createAppRouter(createMemoryHistory());
    await recreatedLanRouter.push("/");
    expect(recreatedLanRouter.currentRoute.value.name).toBe("room");
    expect(isAwaitingInitialDeviceSelection.value).toBe(false);

    // Cold start directly in LAN mode lands on /connections
    pending = true;
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    const coldLanRouter = createAppRouter(createMemoryHistory());
    await coldLanRouter.push("/");
    expect(coldLanRouter.currentRoute.value.name).toBe("connections");
    expect(isAwaitingInitialDeviceSelection.value).toBe(true);
  });

  it("redirects mobile browser cold root entry to /connections once per session and preserves explicit deep links", async () => {
    const session = memoryStorage();
    vi.stubGlobal("window", {
      localStorage: memoryStorage(),
      sessionStorage: session,
      location: { pathname: "/", search: "" },
      matchMedia: (query: string) => ({ matches: query.includes("720px") }),
    });
    adapterMock.mockImplementation(async (config: InternalAxiosRequestConfig) =>
      config.url === "/gate/access"
        ? mockResponse({ state: "authorized", instanceId: "pc-home-01" })
        : mockResponse({}, 200),
    );

    const appRouter = createAppRouter(createMemoryHistory());
    await appRouter.push("/");
    expect(appRouter.currentRoute.value.name).toBe("connections");
    expect(isAwaitingInitialDeviceSelection.value).toBe(true);

    // Subsequent in-session root entry (or reload) enters room directly
    await appRouter.push("/");
    expect(appRouter.currentRoute.value.name).toBe("room");
    expect(isAwaitingInitialDeviceSelection.value).toBe(false);

    // Explicit ?instance= deep link on a fresh mobile session is not hijacked
    const freshSession = memoryStorage();
    vi.stubGlobal("window", {
      localStorage: memoryStorage(),
      sessionStorage: freshSession,
      location: { pathname: "/", search: "?instance=pc-home-01" },
      matchMedia: (query: string) => ({ matches: query.includes("720px") }),
    });
    resetRemoteContextForTest();
    resetRemoteProbeForTest();
    const deepLinkRouter = createAppRouter(createMemoryHistory());
    await deepLinkRouter.push("/?instance=pc-home-01");
    expect(deepLinkRouter.currentRoute.value.name).toBe("room");
    expect(deepLinkRouter.currentRoute.value.query.instance).toBe("pc-home-01");
    expect(isAwaitingInitialDeviceSelection.value).toBe(false);
  });
});
