import type { AppUpdateSnapshot } from "./shared.ts";
import { state, t } from "./state.ts";
import type { DeviceEndpoint, HubDevice } from "./types.ts";

export function sendAction(path: string, params?: Record<string, string>): void {
  const query = params ? "?" + new URLSearchParams(params).toString() : "";
  window.location.href = "https://conflua-settings.invalid" + path + query;
}

export function mapDeviceActionErrorMessage(
  code: string | null | undefined,
  fallbackMessage?: string | null,
): string {
  if (fallbackMessage) return fallbackMessage;
  const normalized = typeof code === "string" ? code : "";
  if (normalized === "missing_server_device_id") return t("errPairingLink");
  if (
    normalized === "invalid_device_address" ||
    normalized === "invalid_device_routing" ||
    (normalized.startsWith("invalid_") && normalized.endsWith("_address"))
  ) {
    return t("errInvalid");
  }
  if (normalized === "local_network_permission_denied") return t("errPermissionDenied");
  if (normalized === "timeout" || normalized.endsWith("_timeout")) return t("errTimeout");
  if (normalized === "ssl_error" || normalized.endsWith("_ssl_error")) return t("errSsl");
  if (normalized === "device_not_found" || normalized === "not_found") return t("errNotFound");
  if (normalized === "device_offline" || normalized === "offline") {
    return t("errOffline");
  }
  return t("errUnreachable");
}

export function mapUpdateErrorMessage(snapshot: AppUpdateSnapshot | null): string {
  if (!snapshot) return t("updateErrGeneric");
  switch (snapshot.errorCode) {
    case "rate_limited":
      return t("updateErrRateLimited");
    case "timeout":
      return t("updateErrTimeout");
    case "network_error":
      return t("updateErrNetwork");
    case "download_interrupted":
      return t("updateErrInterrupted");
    case "verification_failed":
      return t("updateErrVerification");
    case "unsupported_platform":
      return t("updateErrUnsupported");
    default:
      return t("updateErrGeneric");
  }
}

export function savePreferences(): void {
  sendAction("/save-preferences", {
    theme: state.theme,
    language: state.language,
    locale: state.locale,
    autoReadAloud: state.autoReadAloud ? "1" : "0",
    deviceLabel: state.deviceLabel || "",
  });
}

export function connectEndpointAction(
  device: HubDevice,
  endpoint: DeviceEndpoint,
  onStateChanged: () => void,
): void {
  if (state.switchingId !== null) return;
  state.openMenuId = null;
  state.refreshingDeviceId = null;
  state.refreshingEndpointId = null;
  state.switchingId = device.id;
  state.switchingEndpointId = endpoint.id;
  state.notice = null;
  state.switchError = null;
  onStateChanged();
  sendAction("/connect-endpoint", { id: device.id, endpointId: endpoint.id });
}

export function refreshEndpointAction(
  device: HubDevice,
  endpoint: DeviceEndpoint,
  active: boolean,
  onStateChanged: () => void,
): void {
  state.openMenuId = null;
  if (active && !state.notice && state.canReturn) {
    if (
      state.refreshingDeviceId === device.id &&
      state.refreshingEndpointId === endpoint.id
    ) {
      return;
    }
    state.refreshingDeviceId = device.id;
    state.refreshingEndpointId = endpoint.id;
    state.switchError = null;
  } else {
    state.endpointStatuses[endpoint.id] = "checking";
  }
  onStateChanged();
  sendAction("/refresh", { id: device.id, endpointId: endpoint.id });
}

export function addDeviceAction(address: string, label: string): void {
  sendAction("/add-device", {
    address,
    label,
    connect: "1",
  });
}

export function renameDeviceAction(id: string, label: string): void {
  sendAction("/rename-device", { id, label });
}

export function deleteDeviceOrEndpointAction(id: string, endpointId: string | null): void {
  if (endpointId) {
    sendAction("/delete-endpoint", { id, endpointId });
  } else {
    sendAction("/delete-device", { id });
  }
}

export function retryNoticeAction(): void {
  const deviceId = state.notice && state.notice.deviceId ? state.notice.deviceId : "";
  sendAction("/retry", deviceId ? { id: deviceId } : undefined);
}

export function closeHubAction(): void {
  sendAction("/close");
}

export function openGithubAction(): void {
  sendAction("/open-github");
}

export function scanQrAction(): void {
  sendAction("/scan-qr");
}

export function setBackgroundKeepAliveAction(enabled: boolean): void {
  sendAction("/set-background-keep-alive", {
    enabled: enabled ? "1" : "0",
  });
}

export function checkForUpdateAction(): void {
  sendAction("/update-check");
}

export function downloadUpdateAction(): void {
  sendAction("/update-download");
}

export function cancelUpdateDownloadAction(): void {
  sendAction("/update-cancel");
}

export function installUpdateAction(): void {
  sendAction("/update-install");
}
