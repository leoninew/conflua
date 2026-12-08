import { afterEach, describe, expect, it, vi } from "vitest";

const base = {
  config: {
    enabled: false,
    gateUrl: "http://localhost:9082",
    instanceId: "pc-test",
    hasInstanceSecret: true,
    pairingUrl: "http://localhost:9082/remote?instance=pc-test",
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
      { ...base, lan: { ...lan, addresses: [{}] } },
      { ...base, lan: { ...lan, status: "connected" } },
      {
        ...base,
        pendingPairings: [
          {
            requestId: "p",
            instanceId: "pc-test",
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
    const device = { instanceId: "pc-test", deviceLabel: "phone", fingerprint: "f" };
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
  });

  it("calls each action on its bound API and prevents stale refreshes from replacing newer state", async () => {
    const target = new EventTarget() as EventTarget & {
      pywebview?: { api: Record<string, unknown> };
    };
    let resolveOlder!: (value: unknown) => void;
    const older = new Promise((resolve) => {
      resolveOlder = resolve;
    });
    const api = {
      remote_access_get_state: vi.fn().mockResolvedValueOnce(base).mockReturnValueOnce(older),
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
    target.pywebview = { api };
    vi.stubGlobal("window", target);
    const service = await import("@/services/remoteAccessBridge");
    const bridge = service.useRemoteAccessBridge();
    service.initRemoteAccessBridge();
    await vi.waitFor(() => expect(bridge.snapshot.value).toEqual(base));
    const oldRefresh = bridge.refresh();
    const input = { gateUrl: "http://gate", instanceId: "pc-test", instanceSecret: "secret" };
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
});
