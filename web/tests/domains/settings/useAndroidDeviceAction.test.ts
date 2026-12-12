import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope } from "vue";

import {
  mapAndroidDeviceErrorKey,
  useAndroidDeviceAction,
} from "@/domains/settings/useAndroidDeviceAction";
import { ANDROID_DEVICE_ACTION_RESULT_EVENT } from "@/services/capacitorShell";

describe("useAndroidDeviceAction", () => {
  let listeners: Map<string, Set<(event: Event) => void>>;

  beforeEach(() => {
    vi.useFakeTimers();
    listeners = new Map();
    vi.stubGlobal("window", {
      addEventListener: (type: string, fn: (event: Event) => void) => {
        const set = listeners.get(type) ?? new Set();
        set.add(fn);
        listeners.set(type, set);
      },
      removeEventListener: (type: string, fn: (event: Event) => void) => {
        listeners.get(type)?.delete(fn);
      },
    });
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  function dispatchDeviceEvent(detail: unknown): void {
    for (const handler of listeners.get(ANDROID_DEVICE_ACTION_RESULT_EVENT) ?? []) {
      handler({ detail } as CustomEvent);
    }
  }

  it("maps Android V4 device action error codes to localized i18n keys", () => {
    expect(mapAndroidDeviceErrorKey("cannot_remove_active")).toBe("peers.cannotRemoveActive");
    expect(mapAndroidDeviceErrorKey("missing_server_device_id")).toBe(
      "peers.missingServerDeviceId",
    );
    expect(mapAndroidDeviceErrorKey("invalid_device_address")).toBe("peers.clientAddInvalid");
    expect(mapAndroidDeviceErrorKey("invalid_gateway_address")).toBe("peers.clientAddInvalid");
    expect(mapAndroidDeviceErrorKey("invalid_label")).toBe("errors.invalid_peer_label");
    expect(mapAndroidDeviceErrorKey("device_offline")).toBe("peers.deviceOffline");
    expect(mapAndroidDeviceErrorKey("not_found")).toBe("errors.peer_not_found");
    expect(mapAndroidDeviceErrorKey("timeout")).toBe("gateways.timeout");
    expect(mapAndroidDeviceErrorKey("local_network_permission_denied")).toBe(
      "gateways.localNetworkPermissionDenied",
    );
    expect(mapAndroidDeviceErrorKey("gateway_ssl_error")).toBe("gateways.sslError");
    expect(mapAndroidDeviceErrorKey("unknown")).toBe("peers.failed");
  });

  it("handles requestId matching, offline add retention, and timeout fallback", () => {
    const scope = effectScope();
    const onResult = vi.fn();
    const onTimeout = vi.fn();

    const action = scope.run(() =>
      useAndroidDeviceAction<"add" | "connect">({
        timeoutMs: 10_000,
        onResult,
        onTimeout,
      }),
    )!;

    action.start({ requestId: "req-1", action: "add", meta: "add" });
    dispatchDeviceEvent({ requestId: "req-other", action: "add", ok: false, error: "timeout" });
    expect(action.pending.value?.requestId).toBe("req-1");
    expect(onResult).not.toHaveBeenCalled();

    dispatchDeviceEvent({
      requestId: "req-1",
      action: "add",
      ok: true,
      reachable: false,
      device: {
        id: "dev-1",
        serverDeviceId: "",
        label: "http://192.168.1.20:9082",
        labelCustomized: false,
        lastUsedAt: 100,
        endpoints: [
          {
            id: "ep-1",
            mode: "lan",
            origin: "http://192.168.1.20:9082",
            serverDeviceId: "",
            lastUsedAt: 100,
            authState: "unknown",
          },
        ],
      },
    });
    expect(action.pending.value).toBeNull();
    expect(onResult).toHaveBeenCalledWith(
      { requestId: "req-1", action: "add", meta: "add" },
      expect.objectContaining({ ok: true, reachable: false }),
      null,
    );

    action.start({ requestId: "req-2", deviceId: "dev-1", action: "connect", meta: "connect" });
    vi.advanceTimersByTime(10_000);
    expect(action.pending.value).toBeNull();
    expect(onTimeout).toHaveBeenCalledWith(
      { requestId: "req-2", deviceId: "dev-1", action: "connect", meta: "connect" },
      "gateways.timeout",
    );

    scope.stop();
    expect(listeners.get(ANDROID_DEVICE_ACTION_RESULT_EVENT)?.size).toBe(0);
  });
});
