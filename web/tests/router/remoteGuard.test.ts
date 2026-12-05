import { createPinia, setActivePinia } from "pinia";
import axios from "axios";
import type { AxiosAdapter, AxiosResponse, InternalAxiosRequestConfig } from "axios";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createMemoryHistory } from "vue-router";

vi.mock("@/domains/remote/InstancePickerView.vue", () => ({ default: {} }));
vi.mock("@/domains/remote/PairingView.vue", () => ({ default: {} }));
vi.mock("@/domains/room/RoomPage.vue", () => ({ default: {} }));
vi.mock("@/domains/settings/SettingsPage.vue", () => ({ default: {} }));

import { resetRemoteProbeForTest } from "@/domains/remote/remoteNavigation";
import { createAppRouter } from "@/router";
import { apiClient } from "@/services/api";
import {
  enableRemoteMode,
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
    adapterMock.mockResolvedValueOnce(
      mockResponse("<!doctype html><html></html>", 200, { "content-type": "text/html" }),
    );
    const appRouter = createAppRouter(createMemoryHistory());

    await appRouter.push("/");
    expect(appRouter.currentRoute.value.name).toBe("room");
    expect(useRemoteContext().remoteMode.value).toBe(false);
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

    await appRouter.push("/room/r1?instance=pc-home-01");
    expect(appRouter.currentRoute.value.name).toBe("room-entry");
    expect(appRouter.currentRoute.value.query.instance).toBe("pc-home-01");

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
});
