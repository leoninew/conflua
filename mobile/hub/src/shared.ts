import {
  isLanHostname,
  parseDeviceAddress,
  type DeviceChannelMode,
  type ParsedDeviceAddress,
} from "../../../web/src/domains/remote/deviceDirectory.ts";
import {
  SERVER_DEVICE_ID_PATTERN,
  formatCompactPeerAddress,
  isValidServerDeviceId,
} from "../../../web/src/domains/remote/deviceIdentityPolicy.ts";
import {
  APP_UPDATE_STATE_EVENT,
  hasActionableUpdate,
  parseAppUpdateSnapshot,
  type AppUpdateSnapshot,
  type AppUpdateStatus,
} from "../../../web/src/services/appUpdateTypes.ts";
import { copyText } from "../../../web/src/utils/clipboard.ts";

export {
  APP_UPDATE_STATE_EVENT,
  SERVER_DEVICE_ID_PATTERN,
  copyText,
  formatCompactPeerAddress,
  hasActionableUpdate,
  isLanHostname,
  isValidServerDeviceId,
  parseAppUpdateSnapshot,
  parseDeviceAddress,
};

export type {
  AppUpdateSnapshot,
  AppUpdateStatus,
  DeviceChannelMode,
  ParsedDeviceAddress,
};

export function formatCompactOrigin(raw: string | null | undefined): string {
  return formatCompactPeerAddress(String(raw ?? "").replace(/[?#].*$/, ""));
}

export function resolveEndpointShareUrl(endpoint: {
  mode: DeviceChannelMode;
  origin: string;
  serverDeviceId?: string;
}): string | null {
  const origin = String(endpoint.origin ?? "")
    .trim()
    .replace(/[?#].*$/, "")
    .replace(/\/+$/, "");
  if (!/^https?:\/\//i.test(origin)) {
    return null;
  }
  try {
    const parsed = new URL(origin);
    if (parsed.username || parsed.password) {
      return null;
    }
  } catch {
    return null;
  }
  if (endpoint.mode === "lan") {
    return origin;
  }
  const serverDeviceId = endpoint.serverDeviceId?.trim();
  if (!serverDeviceId) {
    return null;
  }
  return `${origin}/remote/pair?device=${encodeURIComponent(serverDeviceId)}`;
}
