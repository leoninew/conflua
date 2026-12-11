import { onScopeDispose, shallowRef } from "vue";

import {
  onAndroidDeviceActionResult,
  type AndroidDeviceActionResultDetail,
} from "@/services/capacitorShell";

export interface PendingAndroidDeviceAction<TMeta = undefined> {
  requestId?: string;
  deviceId?: string;
  endpointId?: string;
  action: "add" | "connect";
  meta: TMeta;
}

export interface UseAndroidDeviceActionOptions<TMeta = undefined> {
  timeoutMs?: number;
  onResult?: (
    pending: PendingAndroidDeviceAction<TMeta>,
    detail: AndroidDeviceActionResultDetail,
    errorKey: string | null,
  ) => void;
  onTimeout?: (pending: PendingAndroidDeviceAction<TMeta>, errorKey: string) => void;
}

const DEFAULT_DEVICE_ACTION_TIMEOUT_MS = 15_000;

export function mapAndroidDeviceErrorKey(code: string | undefined): string {
  if (code === "cannot_remove_active") {
    return "peers.cannotRemoveActive";
  }
  if (code === "missing_instance_id") {
    return "peers.missingInstanceId";
  }
  if (code === "invalid_device_address" || code === "invalid_gateway_address") {
    return "peers.clientAddInvalid";
  }
  if (code === "invalid_label") {
    return "errors.invalid_peer_label";
  }
  if (code === "device_offline" || code === "instance_offline") {
    return "peers.deviceOffline";
  }
  if (code === "not_found") {
    return "errors.peer_not_found";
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
  return "peers.failed";
}

export function useAndroidDeviceAction<TMeta = undefined>(
  options: UseAndroidDeviceActionOptions<TMeta> = {},
) {
  const timeoutMs = options.timeoutMs ?? DEFAULT_DEVICE_ACTION_TIMEOUT_MS;
  const pending = shallowRef<PendingAndroidDeviceAction<TMeta> | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;

  function clear(): void {
    pending.value = null;
    if (timer !== undefined) {
      clearTimeout(timer);
      timer = undefined;
    }
  }

  function start(next: PendingAndroidDeviceAction<TMeta>): void {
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

  function handleResult(detail: AndroidDeviceActionResultDetail): void {
    const current = pending.value;
    if (!current) {
      return;
    }
    if (current.requestId && detail.requestId && current.requestId !== detail.requestId) {
      return;
    }
    clear();
    const errorKey = detail.ok ? null : mapAndroidDeviceErrorKey(detail.error);
    options.onResult?.(current, detail, errorKey);
  }

  const unsubscribe = onAndroidDeviceActionResult(handleResult);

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
