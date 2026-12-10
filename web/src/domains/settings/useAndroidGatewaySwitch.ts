import { onScopeDispose, shallowRef } from "vue";

import {
  subscribeAndroidGatewaySwitchResult,
  type AndroidGatewaySwitchResultDetail,
} from "@/services/capacitorShell";

export interface PendingAndroidGatewaySwitch<TMeta = undefined> {
  requestId?: string;
  gatewayId?: string;
  meta: TMeta;
}

export interface UseAndroidGatewaySwitchOptions<TMeta = undefined> {
  timeoutMs?: number;
  onSuccess?: (
    pending: PendingAndroidGatewaySwitch<TMeta>,
    detail: AndroidGatewaySwitchResultDetail,
  ) => void;
  onError?: (
    pending: PendingAndroidGatewaySwitch<TMeta>,
    errorKey: string,
    detail: AndroidGatewaySwitchResultDetail,
  ) => void;
  onTimeout?: (pending: PendingAndroidGatewaySwitch<TMeta>, errorKey: string) => void;
}

const DEFAULT_SWITCH_TIMEOUT_MS = 15_000;

export function mapAndroidGatewayErrorKey(code: string | undefined): string {
  if (code === "cannot_remove_active") {
    return "gateways.cannotDeleteActive";
  }
  if (code === "pairing_link_not_allowed" || code === "instance_not_allowed") {
    return "gateways.instanceNotAllowed";
  }
  if (code === "invalid_gateway_address") {
    return "gateways.invalidAndroidOrigin";
  }
  if (code === "gateway_timeout" || code === "timeout") {
    return "gateways.timeout";
  }
  if (code === "gateway_ssl_error") {
    return "gateways.sslError";
  }
  if (code === "local_network_permission_denied") {
    return "gateways.localNetworkPermissionDenied";
  }
  if (
    code === "gateway_unreachable" ||
    code === "gateway_http_error" ||
    code === "unreachable" ||
    code === "network_error"
  ) {
    return "gateways.unreachable";
  }
  return "gateways.failed";
}

export function useAndroidGatewaySwitch<TMeta = undefined>(
  options: UseAndroidGatewaySwitchOptions<TMeta> = {},
) {
  const timeoutMs = options.timeoutMs ?? DEFAULT_SWITCH_TIMEOUT_MS;
  const pending = shallowRef<PendingAndroidGatewaySwitch<TMeta> | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;

  function clear(): void {
    pending.value = null;
    if (timer !== undefined) {
      clearTimeout(timer);
      timer = undefined;
    }
  }

  function start(next: PendingAndroidGatewaySwitch<TMeta>): void {
    clear();
    pending.value = next;
    timer = setTimeout(() => {
      const current = pending.value;
      clear();
      if (current) {
        options.onTimeout?.(current, "gateways.timeout");
      }
    }, timeoutMs);
  }

  function handleResult(detail: AndroidGatewaySwitchResultDetail): void {
    const current = pending.value;
    if (!current) {
      return;
    }
    if (current.requestId && detail.requestId && current.requestId !== detail.requestId) {
      return;
    }
    clear();
    if (detail.ok) {
      options.onSuccess?.(current, detail);
      return;
    }
    options.onError?.(current, mapAndroidGatewayErrorKey(detail.error), detail);
  }

  const unsubscribe = subscribeAndroidGatewaySwitchResult(handleResult);

  onScopeDispose(() => {
    unsubscribe();
    clear();
  });

  return {
    pending,
    start,
    clear,
  };
}
