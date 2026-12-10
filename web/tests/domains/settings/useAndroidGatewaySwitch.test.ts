import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { effectScope } from "vue";

import {
  mapAndroidGatewayErrorKey,
  useAndroidGatewaySwitch,
} from "@/domains/settings/useAndroidGatewaySwitch";
import { ANDROID_GATEWAY_SWITCH_RESULT_EVENT } from "@/services/capacitorShell";

describe("useAndroidGatewaySwitch", () => {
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

  function dispatchSwitchEvent(detail: unknown): void {
    for (const handler of listeners.get(ANDROID_GATEWAY_SWITCH_RESULT_EVENT) ?? []) {
      handler({ detail } as CustomEvent);
    }
  }

  it("maps every Android gateway error code to its localized i18n key", () => {
    expect(mapAndroidGatewayErrorKey("cannot_remove_active")).toBe("gateways.cannotDeleteActive");
    expect(mapAndroidGatewayErrorKey("pairing_link_not_allowed")).toBe(
      "gateways.instanceNotAllowed",
    );
    expect(mapAndroidGatewayErrorKey("instance_not_allowed")).toBe("gateways.instanceNotAllowed");
    expect(mapAndroidGatewayErrorKey("invalid_gateway_address")).toBe(
      "gateways.invalidAndroidOrigin",
    );
    expect(mapAndroidGatewayErrorKey("gateway_timeout")).toBe("gateways.timeout");
    expect(mapAndroidGatewayErrorKey("timeout")).toBe("gateways.timeout");
    expect(mapAndroidGatewayErrorKey("gateway_ssl_error")).toBe("gateways.sslError");
    expect(mapAndroidGatewayErrorKey("local_network_permission_denied")).toBe(
      "gateways.localNetworkPermissionDenied",
    );
    expect(mapAndroidGatewayErrorKey("gateway_unreachable")).toBe("gateways.unreachable");
    expect(mapAndroidGatewayErrorKey("gateway_http_error")).toBe("gateways.unreachable");
    expect(mapAndroidGatewayErrorKey("unknown_code")).toBe("gateways.failed");
    expect(mapAndroidGatewayErrorKey(undefined)).toBe("gateways.failed");
  });

  it("isolates switch result events across two concurrent subscriber instances", () => {
    const scopeA = effectScope();
    const scopeB = effectScope();
    const onSuccessA = vi.fn();
    const onErrorA = vi.fn();
    const onSuccessB = vi.fn();
    const onErrorB = vi.fn();

    const switchA = scopeA.run(() =>
      useAndroidGatewaySwitch<"add" | "select">({
        onSuccess: onSuccessA,
        onError: onErrorA,
      }),
    )!;
    const switchB = scopeB.run(() =>
      useAndroidGatewaySwitch({
        onSuccess: onSuccessB,
        onError: onErrorB,
      }),
    )!;

    // Only instance A initiates a switch; instance B stays idle
    switchA.start({ requestId: "req-a", gatewayId: "gw-1", meta: "select" });

    // Mismatched requestId is ignored by both A and B
    dispatchSwitchEvent({ requestId: "req-other", ok: false, error: "gateway_timeout" });
    expect(switchA.pending.value?.requestId).toBe("req-a");
    expect(onErrorA).not.toHaveBeenCalled();
    expect(onErrorB).not.toHaveBeenCalled();

    // Matching requestId fires ONLY on instance A, never on idle instance B
    dispatchSwitchEvent({
      requestId: "req-a",
      ok: false,
      error: "gateway_ssl_error",
      message: "Bad cert",
    });
    expect(switchA.pending.value).toBeNull();
    expect(onErrorA).toHaveBeenCalledTimes(1);
    expect(onErrorA).toHaveBeenCalledWith(
      { requestId: "req-a", gatewayId: "gw-1", meta: "select" },
      "gateways.sslError",
      expect.objectContaining({ requestId: "req-a", ok: false, error: "gateway_ssl_error" }),
    );
    expect(onErrorB).not.toHaveBeenCalled();
    expect(onSuccessB).not.toHaveBeenCalled();

    // Now instance B initiates a switch and succeeds; idle instance A ignores it
    switchB.start({ requestId: "req-b", gatewayId: "gw-2", meta: undefined });
    dispatchSwitchEvent({ requestId: "req-b", ok: true });
    expect(onSuccessB).toHaveBeenCalledTimes(1);
    expect(onSuccessA).not.toHaveBeenCalled();

    scopeA.stop();
    scopeB.stop();
    expect(listeners.get(ANDROID_GATEWAY_SWITCH_RESULT_EVENT)?.size).toBe(0);
  });

  it("triggers onTimeout and clears pending state when no switch event arrives", () => {
    const scope = effectScope();
    const onTimeout = vi.fn();
    const sw = scope.run(() => useAndroidGatewaySwitch({ timeoutMs: 15_000, onTimeout }))!;

    sw.start({ requestId: "req-slow", gatewayId: "gw-slow", meta: undefined });
    vi.advanceTimersByTime(14_999);
    expect(onTimeout).not.toHaveBeenCalled();

    vi.advanceTimersByTime(1);
    expect(sw.pending.value).toBeNull();
    expect(onTimeout).toHaveBeenCalledWith(
      { requestId: "req-slow", gatewayId: "gw-slow", meta: undefined },
      "gateways.timeout",
    );

    scope.stop();
  });
});
