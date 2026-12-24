import { afterEach, describe, expect, it, vi } from "vitest";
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

const base = {
  config: {
    enabled: false,
    gateUrl: "http://localhost:9082",
    serverDeviceId: "pc-test",
    hasDeviceSecret: true,
    pairingUrl: "http://localhost:9082/remote?device=pc-test",
  },
  connectionStatus: "disconnected",
  lastError: null,
  connectedAt: null,
  pendingPairings: [],
  grants: [],
};

const address = {
  host: "192.168.1.10",
  label: "Wi-Fi",
  url: "http://192.168.1.10:9082",
  preferred: true,
};
const lan = {
  enabled: true,
  port: 9082,
  status: "listening",
  lastError: null,
  selectedHost: address.host,
  addresses: [address],
  pairingUrl: address.url,
};

describe("desktop remote access bridge", () => {
  afterEach(() => {
    desktopBridgeMocks.bridge = undefined;
    vi.unstubAllGlobals();
    vi.resetModules();
  });

  it("validates complete snapshots and rejects malformed bridge replies", async () => {
    const service = await import("@/services/remoteAccessBridge");
    expect(service.parseRemoteAccessSnapshot(base)).toEqual(base);
    for (const invalid of [
      null,
      {},
      { ...base, config: {} },
      { ...base, connectionStatus: "mystery" },
      { ...base, grants: [{}] },
      {
        ...base,
        grants: [
          {
            accessMode: "gate",
            grantId: "g-missing-device-id",
            serverDeviceId: "pc-test",
            deviceLabel: "phone",
            fingerprint: "f",
            createdAt: "2026-12-07T01:00:00Z",
            firstUsedAt: null,
            lastSeenAt: null,
            revokedAt: null,
            status: "active",
          },
        ],
      },
      {
        ...base,
        grants: [
          {
            accessMode: "gate",
            grantId: "g1",
            serverDeviceId: "pc-test",
            deviceLabel: "phone",
            fingerprint: "f",
            clientDeviceId: 123,
            createdAt: "2026-12-07T01:00:00Z",
            firstUsedAt: null,
            lastSeenAt: null,
            revokedAt: null,
            status: "active",
          },
        ],
      },
      { ...base, lan: { ...lan, addresses: [{}] } },
      { ...base, lan: { ...lan, status: "connected" } },
      { ...base, lan: { ...lan, enabledInterfaces: "192.168.1.10" } },
      { ...base, lan: { ...lan, enabledInterfaces: [123] } },
      { ...base, lan: { ...lan, addresses: [{ ...address, enabled: "true" }] } },
      { ...base, lan: { ...lan, addresses: [{ ...address, listening: 1 }] } },
      { ...base, lan: { ...lan, addresses: [{ ...address, isVirtual: "no" }] } },
      { ...base, lan: { ...lan, addresses: [{ ...address, error: 500 }] } },
      { ...base, gateways: "not-an-array" },
      { ...base, gateways: [{ id: "gw-1" }] },
      {
        ...base,
        gateways: [{ id: "gw-1", label: "Gate", url: "https://g.example", enabled: "yes" }],
      },
      {
        ...base,
        gateways: [
          { id: "gw-1", label: "Gate", url: "https://g.example", connectionStatus: "bad" },
        ],
      },
      {
        ...base,
        gateways: [{ id: "gw-1", label: "Gate", url: "https://g.example", lastError: 500 }],
      },
      {
        ...base,
        gateways: [{ id: "gw-1", label: "Gate", url: "https://g.example", connectedAt: 123 }],
      },
      {
        ...base,
        gateways: [{ id: "gw-1", label: "Gate", url: "https://g.example", pairingUrl: 456 }],
      },
      {
        ...base,
        pendingPairings: [
          {
            requestId: "p",
            serverDeviceId: "pc-test",
            deviceLabel: "phone",
            fingerprint: "f",
            confirmCode: "123",
            receivedAt: "now",
            expiresAt: "2026-12-05T00:00:00Z",
          },
        ],
      },
    ]) {
      expect(() => service.parseRemoteAccessSnapshot(invalid)).toThrow();
    }
  });

  it("preserves LAN addresses and distinguishes independent Gate and LAN grants for one device", async () => {
    const service = await import("@/services/remoteAccessBridge");
    const device = { serverDeviceId: "pc-test", deviceLabel: "phone", fingerprint: "f" };
    const pair = {
      ...device,
      requestId: "pair",
      confirmCode: "012345",
      receivedAt: "2026-12-07T01:00:00Z",
      expiresAt: "2026-12-07T01:10:00Z",
    };
    const grant = {
      ...device,
      grantId: "gate-id",
      clientDeviceId: null,
      createdAt: pair.receivedAt,
      firstUsedAt: null,
      lastSeenAt: null,
      revokedAt: null,
      status: "active",
    };
    const parsed = service.parseRemoteAccessSnapshot({
      ...base,
      lan,
      pendingPairings: [pair, { ...pair, requestId: "lan-pair", accessMode: "lan" }],
      grants: [grant, { ...grant, grantId: "lan-id", accessMode: "lan" }],
    });
    expect(parsed.lan).toEqual(lan);
    expect(parsed.pendingPairings.map(({ accessMode }) => accessMode)).toEqual(["gate", "lan"]);
    expect(parsed.grants.map(({ grantId, accessMode }) => [grantId, accessMode])).toEqual([
      ["gate-id", "gate"],
      ["lan-id", "lan"],
    ]);
    expect(parsed.grants.map(({ clientDeviceId }) => clientDeviceId)).toEqual([null, null]);

    const withDeviceId = service.parseRemoteAccessSnapshot({
      ...base,
      grants: [
        { ...grant, clientDeviceId: " and-9f8e7d6c5b4a3210 " },
        { ...grant, grantId: "lan-id", accessMode: "lan", clientDeviceId: "and-9f8e7d6c5b4a3210" },
      ],
    });
    expect(withDeviceId.grants.map(({ clientDeviceId }) => clientDeviceId)).toEqual([
      "and-9f8e7d6c5b4a3210",
      "and-9f8e7d6c5b4a3210",
    ]);
  });

  it("validates multi-adapter LAN snapshots and forwards interfaces in saveLanConfig", async () => {
    const multiLan = {
      ...lan,
      enabledInterfaces: ["192.168.1.10", "10.0.0.5"],
      addresses: [
        {
          ...address,
          enabled: true,
          listening: true,
          isVirtual: false,
          error: null,
        },
        {
          host: "10.0.0.5",
          label: "Ethernet",
          url: "http://10.0.0.5:9082",
          preferred: false,
          enabled: true,
          listening: false,
          isVirtual: false,
          error: "Port in use",
        },
        {
          host: "192.168.56.1",
          label: "VirtualBox",
          url: "http://192.168.56.1:9082",
          preferred: false,
          enabled: false,
          listening: false,
          isVirtual: true,
          error: null,
        },
      ],
    };
    const nativeWindow = new EventTarget() as EventTarget & {
      __confluaDesktopShell?: { kind: string; apiVersion: number };
    };
    const api = {
      remote_access_get_state: vi.fn().mockResolvedValue({ ...base, lan: multiLan }),
      remote_access_save_lan_config: vi.fn().mockResolvedValue({ ...base, lan: multiLan }),
    };
    desktopBridgeMocks.bridge = api;
    nativeWindow.__confluaDesktopShell = { kind: "tauri", apiVersion: 1 };
    vi.stubGlobal("window", nativeWindow);

    const service = await import("@/services/remoteAccessBridge");
    const parsed = service.parseRemoteAccessSnapshot({ ...base, lan: multiLan });
    expect(parsed.lan).toEqual(multiLan);

    const bridge = service.useRemoteAccessBridge();
    await bridge.saveLanConfig({ port: 9082, interfaces: ["192.168.1.10", "10.0.0.5"] });
    expect(api.remote_access_save_lan_config).toHaveBeenCalledWith({
      port: 9082,
      interfaces: ["192.168.1.10", "10.0.0.5"],
    });
    expect(bridge.snapshot.value?.lan?.enabledInterfaces).toEqual(["192.168.1.10", "10.0.0.5"]);
  });

  it("calls each action on its bound API and prevents stale refreshes from replacing newer state", async () => {
    const target = new EventTarget() as EventTarget & {
      __confluaDesktopShell?: { kind: string; apiVersion: number };
    };
    let resolveOlder!: (value: unknown) => void;
    const older = new Promise((resolve) => {
      resolveOlder = resolve;
    });
    let returnOlder = false;
    const api = {
      remote_access_get_state: vi.fn(() => (returnOlder ? older : Promise.resolve(base))),
      remote_access_refresh_state: vi.fn().mockResolvedValue({ ...base, lan }),
      remote_access_save_config: vi.fn(function (this: unknown) {
        expect(this).toBe(api);
        return { ...base, connectionStatus: "connected" };
      }),
      remote_access_set_enabled: vi.fn().mockResolvedValue(base),
      remote_access_save_lan_config: vi.fn().mockResolvedValue({ ...base, lan }),
      remote_access_set_lan_enabled: vi.fn().mockResolvedValue({ ...base, lan }),
      remote_access_approve_pairing: vi.fn().mockResolvedValue(base),
      remote_access_reject_pairing: vi.fn().mockResolvedValue(base),
      remote_access_revoke_grant: vi.fn().mockResolvedValue(base),
    };
    desktopBridgeMocks.bridge = api;
    target.__confluaDesktopShell = { kind: "tauri", apiVersion: 1 };
    vi.stubGlobal("window", target);
    const service = await import("@/services/remoteAccessBridge");
    const bridge = service.useRemoteAccessBridge();
    service.initRemoteAccessBridge();
    await vi.waitFor(() => expect(bridge.snapshot.value).toEqual(base));
    returnOlder = true;
    const oldRefresh = bridge.refresh();
    const input = { gateUrl: "http://gate", serverDeviceId: "pc-test", deviceSecret: "secret" };
    await bridge.saveConfig(input);
    resolveOlder(base);
    await oldRefresh;
    expect(bridge.snapshot.value?.connectionStatus).toBe("connected");
    expect(api.remote_access_save_config).toHaveBeenCalledWith(input);
    await bridge.setEnabled(true);
    await bridge.saveLanConfig({ port: 9082, host: address.host });
    await bridge.setLanEnabled(true);
    expect(api.remote_access_save_lan_config).toHaveBeenCalledWith({
      port: 9082,
      host: address.host,
    });
    expect(api.remote_access_set_lan_enabled).toHaveBeenCalledWith(true);
    expect(bridge.snapshot.value?.lan?.pairingUrl).toBe(address.url);
    await bridge.approve("pair-a");
    await bridge.reject("pair-b");
    await bridge.revoke("grant-a");
    expect(api.remote_access_set_enabled).toHaveBeenCalledWith(true);
    expect(api.remote_access_approve_pairing).toHaveBeenCalledWith("pair-a");
    expect(api.remote_access_reject_pairing).toHaveBeenCalledWith("pair-b");
    expect(api.remote_access_revoke_grant).toHaveBeenCalledWith("grant-a");
    await bridge.refresh(true);
    expect(api.remote_access_refresh_state).toHaveBeenCalledTimes(1);
    expect(bridge.snapshot.value?.lan).toEqual(lan);
  });

  it("never probes /api/app when the initial browser entry resolves to LAN", async () => {
    vi.stubGlobal("window", new EventTarget());
    const { apiClient } = await import("@/services/api");
    const { enableLanMode } = await import("@/services/remoteContext");
    const service = await import("@/services/remoteAccessBridge");
    const originalAdapter = apiClient.defaults.adapter;
    const adapter = vi.fn();
    apiClient.defaults.adapter = adapter;
    try {
      const bridge = service.useRemoteAccessBridge();
      service.initRemoteAccessBridge();
      await bridge.refresh();
      enableLanMode("pc-test");
      await bridge.refresh();
      expect(adapter).not.toHaveBeenCalled();
      expect(bridge.available.value).toBe(false);
    } finally {
      apiClient.defaults.adapter = originalAdapter;
    }
  });

  it("uses local HTTP remote access endpoints when appInfo exposes remoteAccessVisible", async () => {
    vi.useFakeTimers();
    try {
      const target = new EventTarget();
      vi.stubGlobal("window", target);
      const fetchMock = vi.fn(async (url: string, init?: RequestInit) => {
        if (url.startsWith("/local/remote-access/lan/")) {
          return { ok: true, status: 200, json: async () => ({ ...base, lan }) };
        }
        if (url === "/local/remote-access/state") {
          return { ok: true, status: 200, json: async () => base };
        }
        if (url === "/local/remote-access/config" && init?.method === "PUT") {
          return {
            ok: true,
            status: 200,
            json: async () => ({ ...base, connectionStatus: "connected" }),
          };
        }
        return { ok: false, status: 404, json: async () => ({ detail: "Not found" }) };
      });
      vi.stubGlobal("fetch", fetchMock);

      const { apiClient } = await import("@/services/api");
      const originalAdapter = apiClient.defaults.adapter;
      apiClient.defaults.adapter = (async (config) => ({
        config,
        data: { version: "1.0.0", sessionNameMaxLength: 40, remoteAccessVisible: true },
        headers: { "content-type": "application/json" },
        status: 200,
        statusText: "OK",
      })) as typeof apiClient.defaults.adapter;

      try {
        const service = await import("@/services/remoteAccessBridge");
        const { setGateAvailable } = await import("@/services/remoteContext");
        const bridge = service.useRemoteAccessBridge();
        service.initRemoteAccessBridge();
        setGateAvailable(false);
        await vi.waitFor(() => expect(bridge.available.value).toBe(true));
        await vi.waitFor(() => expect(bridge.snapshot.value).toEqual(base));
        await bridge.saveConfig({ gateUrl: "http://127.0.0.1:9082", enabled: true });
        expect(bridge.snapshot.value?.connectionStatus).toBe("connected");
        expect(fetchMock).toHaveBeenCalledWith(
          "/local/remote-access/config",
          expect.objectContaining({ method: "PUT" }),
        );
        await bridge.saveLanConfig({ host: address.host });
        await bridge.setLanEnabled(false);
        expect(fetchMock).toHaveBeenCalledWith(
          "/local/remote-access/lan/config",
          expect.objectContaining({ method: "PUT", body: JSON.stringify({ host: address.host }) }),
        );
        expect(fetchMock).toHaveBeenCalledWith(
          "/local/remote-access/lan/enabled",
          expect.objectContaining({ method: "POST", body: JSON.stringify({ enabled: false }) }),
        );
      } finally {
        apiClient.defaults.adapter = originalAdapter;
      }
    } finally {
      vi.useRealTimers();
    }
  });

  it("sends If-None-Match on state polls, handles 304, and passes ?refresh=true on forced refresh", async () => {
    vi.useFakeTimers();
    try {
      vi.stubGlobal("window", new EventTarget());
      let stateCalls = 0;
      const fetchMock = vi.fn(async (url: string, init?: RequestInit) => {
        if (url === "/local/remote-access/state") {
          stateCalls += 1;
          if (stateCalls === 1) {
            return {
              ok: true,
              status: 200,
              headers: new Headers({ ETag: '"v1"' }),
              json: async () => base,
            };
          }
          expect(init?.headers).toEqual({ "If-None-Match": '"v1"' });
          return { ok: false, status: 304, headers: new Headers({ ETag: '"v1"' }) };
        }
        if (url === "/local/remote-access/state?refresh=true") {
          expect(init?.headers).toBeUndefined();
          return {
            ok: true,
            status: 200,
            headers: new Headers({ ETag: '"v2"' }),
            json: async () => ({ ...base, lan }),
          };
        }
        return { ok: false, status: 404, json: async () => ({ detail: "Not found" }) };
      });
      vi.stubGlobal("fetch", fetchMock);

      const { apiClient } = await import("@/services/api");
      const originalAdapter = apiClient.defaults.adapter;
      apiClient.defaults.adapter = (async (config) => ({
        config,
        data: { version: "1.0.0", sessionNameMaxLength: 40, remoteAccessVisible: true },
        headers: { "content-type": "application/json" },
        status: 200,
        statusText: "OK",
      })) as typeof apiClient.defaults.adapter;

      try {
        const service = await import("@/services/remoteAccessBridge");
        const { setGateAvailable } = await import("@/services/remoteContext");
        const bridge = service.useRemoteAccessBridge();
        service.initRemoteAccessBridge();
        setGateAvailable(false);
        await vi.waitFor(() => expect(bridge.snapshot.value).toEqual(base));
        await bridge.refresh();
        expect(bridge.snapshot.value).toEqual(base);
        expect(bridge.error.value).toBeNull();
        await bridge.refresh(true);
        expect(bridge.snapshot.value?.lan).toEqual(lan);
      } finally {
        apiClient.defaults.adapter = originalAdapter;
      }
    } finally {
      vi.useRealTimers();
    }
  });

  it("supports multi-gateway CRUD and independent enable toggles over desktop shell bridge and local HTTP transports", async () => {
    const gateway = { id: "gw-1", label: "Team Gate", url: "https://gate.team.example" };
    const gatewayWithState = {
      ...gateway,
      enabled: true,
      connectionStatus: "connected" as const,
      lastError: null,
      connectedAt: "2026-12-18T12:00:00Z",
      pairingUrl: "https://gate.team.example/remote/pair?device=pc-test",
    };
    const secondaryGateway = {
      id: "gw-2",
      label: "Corp Gate",
      url: "https://gate.corp.example",
      enabled: false,
      connectionStatus: "disabled" as const,
      lastError: null,
      connectedAt: null,
      pairingUrl: null,
    };
    const withGateway = { ...base, gateways: [gateway] };
    const withMultiState = {
      ...base,
      gateways: [gatewayWithState, secondaryGateway],
    };
    const api = {
      remote_access_get_state: vi.fn().mockResolvedValue(withMultiState),
      remote_access_add_gateway: vi.fn().mockResolvedValue(withGateway),
      remote_access_update_gateway: vi.fn().mockResolvedValue(withMultiState),
      remote_access_select_gateway: vi.fn().mockResolvedValue({
        ...withGateway,
        config: { ...base.config, enabled: true, gateUrl: gateway.url },
      }),
      remote_access_delete_gateway: vi.fn().mockResolvedValue({ ...base, gateways: [] }),
    };
    const nativeWindow = new EventTarget() as EventTarget & {
      __confluaDesktopShell?: { kind: string; apiVersion: number };
    };
    desktopBridgeMocks.bridge = api;
    nativeWindow.__confluaDesktopShell = { kind: "tauri", apiVersion: 1 };
    vi.stubGlobal("window", nativeWindow);

    let service = await import("@/services/remoteAccessBridge");
    expect(service.parseRemoteAccessSnapshot(withMultiState).gateways).toEqual([
      gatewayWithState,
      secondaryGateway,
    ]);

    let bridge = service.useRemoteAccessBridge();
    await bridge.addGateway({ url: gateway.url, label: gateway.label, activate: true });
    expect(api.remote_access_add_gateway).toHaveBeenCalledWith({
      url: gateway.url,
      label: gateway.label,
      activate: true,
    });
    expect(bridge.snapshot.value?.gateways).toEqual([gateway]);
    await bridge.updateGateway("gw-1", { label: "Renamed" });
    expect(api.remote_access_update_gateway).toHaveBeenCalledWith({
      gatewayId: "gw-1",
      label: "Renamed",
    });
    await bridge.setGatewayEnabled("gw-1", true);
    expect(api.remote_access_update_gateway).toHaveBeenCalledWith({
      gatewayId: "gw-1",
      enabled: true,
    });
    expect(bridge.snapshot.value?.gateways).toEqual([gatewayWithState, secondaryGateway]);
    await bridge.selectGateway("gw-1");
    expect(api.remote_access_select_gateway).toHaveBeenCalledWith("gw-1");
    await bridge.deleteGateway("gw-1");
    expect(api.remote_access_delete_gateway).toHaveBeenCalledWith("gw-1");

    vi.resetModules();
    desktopBridgeMocks.bridge = undefined;
    vi.stubGlobal("window", new EventTarget());
    const fetchMock = vi.fn(async (url: string, init?: RequestInit) => {
      if (url === "/local/remote-access/state") {
        return { ok: true, status: 200, json: async () => withGateway };
      }
      if (url === "/local/remote-access/gateways" && init?.method === "POST") {
        return { ok: true, status: 200, json: async () => withGateway };
      }
      if (url === "/local/remote-access/gateways/gw-1" && init?.method === "PATCH") {
        return {
          ok: true,
          status: 200,
          json: async () => withMultiState,
        };
      }
      if (url === "/local/remote-access/gateways/gw-1/select" && init?.method === "POST") {
        return { ok: true, status: 200, json: async () => withGateway };
      }
      if (url === "/local/remote-access/gateways/gw-1" && init?.method === "DELETE") {
        return { ok: true, status: 200, json: async () => ({ ...base, gateways: [] }) };
      }
      return { ok: false, status: 404, json: async () => ({ detail: "Not found" }) };
    });
    vi.stubGlobal("fetch", fetchMock);
    const { apiClient } = await import("@/services/api");
    const originalAdapter = apiClient.defaults.adapter;
    apiClient.defaults.adapter = (async (config) => ({
      config,
      data: { version: "1.0.0", sessionNameMaxLength: 40, remoteAccessVisible: true },
      headers: { "content-type": "application/json" },
      status: 200,
      statusText: "OK",
    })) as typeof apiClient.defaults.adapter;
    try {
      service = await import("@/services/remoteAccessBridge");
      const { setGateAvailable } = await import("@/services/remoteContext");
      bridge = service.useRemoteAccessBridge();
      setGateAvailable(false);
      await bridge.addGateway({ url: gateway.url, label: gateway.label });
      await bridge.updateGateway("gw-1", { label: "Renamed" });
      await bridge.setGatewayEnabled("gw-1", false);
      await bridge.selectGateway("gw-1");
      await bridge.deleteGateway("gw-1");
      expect(fetchMock).toHaveBeenCalledWith(
        "/local/remote-access/gateways",
        expect.objectContaining({
          method: "POST",
          body: JSON.stringify({ url: gateway.url, label: gateway.label }),
        }),
      );
      expect(fetchMock).toHaveBeenCalledWith(
        "/local/remote-access/gateways/gw-1",
        expect.objectContaining({
          method: "PATCH",
          body: JSON.stringify({ label: "Renamed" }),
        }),
      );
      expect(fetchMock).toHaveBeenCalledWith(
        "/local/remote-access/gateways/gw-1",
        expect.objectContaining({
          method: "PATCH",
          body: JSON.stringify({ enabled: false }),
        }),
      );
      expect(fetchMock).toHaveBeenCalledWith(
        "/local/remote-access/gateways/gw-1/select",
        expect.objectContaining({ method: "POST" }),
      );
      expect(fetchMock).toHaveBeenCalledWith(
        "/local/remote-access/gateways/gw-1",
        expect.objectContaining({ method: "DELETE" }),
      );
    } finally {
      apiClient.defaults.adapter = originalAdapter;
    }
  });
});
