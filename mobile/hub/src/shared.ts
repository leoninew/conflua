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

export {
  APP_UPDATE_STATE_EVENT,
  SERVER_DEVICE_ID_PATTERN,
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
