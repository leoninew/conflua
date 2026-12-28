import type { TextKey } from "./i18n.ts";
import type { AppUpdateSnapshot, DeviceChannelMode } from "./shared.ts";

export type HubView = "connections" | "settings";
export type ThemePreference = "system" | "light" | "dark";
export type LanguagePreference = "system" | "zh-CN" | "en";
export type LocaleCode = "zh-CN" | "en";
export type EndpointLiveStatus = "online" | "offline" | "checking";

export interface DeviceEndpoint {
  id: string;
  mode: DeviceChannelMode;
  origin: string;
  serverDeviceId?: string;
}

export interface HubDevice {
  id: string;
  label: string;
  endpoints?: DeviceEndpoint[];
}

export interface HubNotice {
  deviceId: string;
  deviceLabel: string;
  origin: string;
  errorCode: string;
  message: string;
  permissionDenied: boolean;
  retryable: boolean;
}

export interface SwitchError {
  tone?: "error" | "info";
  message: string;
  origin?: string;
}

export interface DeviceLabelFeedback {
  kind: "error" | "ok";
  key: TextKey;
}

export interface ClientPreferencesPayload {
  theme?: string;
  language?: string;
  locale?: string;
  autoReadAloud?: boolean;
  backgroundKeepAlive?: boolean;
  deviceLabel?: string;
}

export interface ShowHubPayload {
  view?: string;
  canReturn?: boolean;
  notice?: Partial<HubNotice> | null;
  appVersion?: string;
  defaultDeviceLabel?: string;
  theme?: string;
  language?: string;
  locale?: string;
  autoReadAloud?: boolean;
  backgroundKeepAlive?: boolean;
  deviceLabel?: string;
  devices?: HubDevice[];
  activeDeviceId?: string;
  activeEndpointId?: string;
  endpointStatuses?: Record<string, EndpointLiveStatus>;
  appUpdate?: unknown;
}

export interface DeviceActionResultDetail {
  action?: string;
  ok?: boolean;
  reachable?: boolean;
  error?: string;
  message?: string;
  device?: {
    id?: string;
    label?: string;
  } | null;
  endpoint?: {
    id?: string;
    origin?: string;
  } | null;
  shellInfo?: {
    devices?: HubDevice[];
    activeDeviceId?: string;
    activeEndpointId?: string;
  } | null;
}

export interface HubState {
  view: HubView;
  enteredSettingsFromConnections: boolean;
  canReturn: boolean;
  notice: HubNotice | null;
  appVersion: string;
  defaultDeviceLabel: string;
  theme: ThemePreference;
  language: LanguagePreference;
  locale: LocaleCode;
  systemLocale: LocaleCode;
  autoReadAloud: boolean;
  backgroundKeepAlive: boolean;
  deviceLabel: string;
  deviceLabelFeedback: DeviceLabelFeedback | null;
  deviceLabelFeedbackTimer: ReturnType<typeof setTimeout> | null;
  devices: HubDevice[];
  activeDeviceId: string;
  activeEndpointId: string;
  endpointStatuses: Record<string, EndpointLiveStatus>;
  searchQuery: string;
  openMenuId: string | null;
  switchingId: string | null;
  switchingEndpointId: string | null;
  refreshingDeviceId: string | null;
  refreshingEndpointId: string | null;
  addingDevice: boolean;
  switchError: SwitchError | null;
  renamingId: string | null;
  deletingId: string | null;
  deletingEndpointId: string | null;
  deleteEndpointMode: DeviceChannelMode | "";
  deleteLabel: string;
  deleteOrigin: string;
  appUpdate: AppUpdateSnapshot | null;
}

declare global {
  interface Window {
    applyClientPreferences: (prefs: ClientPreferencesPayload | null | undefined) => void;
    showHub: (payload: ShowHubPayload | null | undefined) => void;
    updateDeviceState: (
      devices: HubDevice[] | null | undefined,
      activeDeviceId?: string,
      activeEndpointId?: string,
    ) => void;
    updateEndpointStatus: (endpointId: string, status: string) => void;
    showDeviceActionResult: (detail: DeviceActionResultDetail | null | undefined) => void;
    setDeviceActionPending: (deviceId: string | null | undefined) => void;
    setDeviceRefreshing: (
      deviceId: string | null | undefined,
      endpointId?: string | null | undefined,
    ) => void;
    showInvalidDeviceAddress: (missingServerDeviceId: boolean) => void;
    applyScannedDeviceAddress: (address: string) => void;
    showQrScanError: (code?: string, message?: string) => void;
    updateAppUpdateState: (snapshot: unknown) => void;
    __confluaPanelBack: () => boolean;
  }
}
