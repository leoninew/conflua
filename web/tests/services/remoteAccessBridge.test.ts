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

describe("desktop remote access bridge", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.resetModules();
  });

  it("requires the native get_state method and reacts to pywebviewready", async () => {
    const target = new EventTarget() as EventTarget & {
      pywebview?: { api: Record<string, unknown> };
      __confluaRemoteAccessUpdated?: () => void;
    };
    vi.stubGlobal("window", target);
    const service = await import("@/services/remoteAccessBridge");
    const bridge = service.useRemoteAccessBridge();
    expect(bridge.available.value).toBe(false);
    target.pywebview = { api: { remote_access_get_state: vi.fn().mockResolvedValue(base) } };
    target.dispatchEvent(new Event("pywebviewready"));
    await vi.waitFor(() => expect(bridge.snapshot.value).toEqual(base));
    expect(bridge.available.value).toBe(true);
    expect(service.useRemoteAccessBridge().snapshot.value).toEqual(base);
    target.pywebview.api.remote_access_get_state = vi
      .fn()
      .mockResolvedValue({ ...base, connectionStatus: "connected" });
    target.__confluaRemoteAccessUpdated?.();
    await vi.waitFor(() => expect(bridge.snapshot.value?.connectionStatus).toBe("connected"));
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
      remote_access_save_config: vi.fn(function (this: unknown) {
        expect(this).toBe(api);
        return { ...base, connectionStatus: "connected" };
      }),
      remote_access_set_enabled: vi.fn().mockResolvedValue(base),
      remote_access_approve_pairing: vi.fn().mockResolvedValue(base),
      remote_access_reject_pairing: vi.fn().mockResolvedValue(base),
      remote_access_revoke_grant: vi.fn().mockResolvedValue(base),
    };
    target.pywebview = { api };
    vi.stubGlobal("window", target);
    const service = await import("@/services/remoteAccessBridge");
    const bridge = service.useRemoteAccessBridge();
    await vi.waitFor(() => expect(bridge.snapshot.value).toEqual(base));
    const oldRefresh = bridge.refresh();
    const input = { gateUrl: "http://gate", instanceId: "pc-test", instanceSecret: "secret" };
    await bridge.saveConfig(input);
    resolveOlder(base);
    await oldRefresh;
    expect(bridge.snapshot.value?.connectionStatus).toBe("connected");
    expect(api.remote_access_save_config).toHaveBeenCalledWith(input);
    await bridge.setEnabled(true);
    await bridge.approve("pair-a");
    await bridge.reject("pair-b");
    await bridge.revoke("grant-a");
    expect(api.remote_access_set_enabled).toHaveBeenCalledWith(true);
    expect(api.remote_access_approve_pairing).toHaveBeenCalledWith("pair-a");
    expect(api.remote_access_reject_pairing).toHaveBeenCalledWith("pair-b");
    expect(api.remote_access_revoke_grant).toHaveBeenCalledWith("grant-a");
  });
});
