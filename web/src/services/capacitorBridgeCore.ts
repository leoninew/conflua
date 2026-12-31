import { ref } from "vue";

import type { ResolvedLanguage } from "@/i18n";
import type { AppUpdateSnapshot } from "@/services/appUpdateTypes";
import type {
  AndroidDeviceAuthSignature,
  AndroidDeviceIdentity,
  AndroidDevicePairingProof,
} from "@/services/capacitorShellCrypto";
import type {
  AndroidDeviceActionResult,
  AndroidDeviceProjectConnectResult,
  AndroidDeviceProjectsIndex,
  AndroidShellInfo,
} from "@/services/capacitorShellInfo";
import type { LanguagePreference, ThemePreference } from "@/services/preferencesApi";
import { shellKind } from "@/services/shell/shellKind";

export interface AndroidShellBridge {
  getShellInfo?: () => string | AndroidShellInfo | null | undefined;
  syncDeviceEndpointState?: (
    mode: string,
    origin: string,
    serverDeviceId: string,
    label: string,
    authState: string,
  ) => string | AndroidDeviceActionResult;
  syncDeviceProjects?: (
    deviceIdOrServerDeviceId: string,
    projectsJson: string,
  ) => string | { ok: boolean; error?: string };
  getDeviceProjectsIndex?: () => string | AndroidDeviceProjectsIndex | null | undefined;
  probeDeviceStatuses?: () => string | { ok: boolean; error?: string } | null | undefined;
  connectDeviceProject?: (
    deviceId: string,
    roomId: string,
    repositoryKey: string,
  ) => string | AndroidDeviceProjectConnectResult | null | undefined;
  openConnections?: () => void;
  openConnectionsWithNotice?: (deviceId: string, errorCode: string, message: string) => void;
  openClientSettings?: () => void;
  syncClientPreferences?: (
    theme: ThemePreference,
    language: LanguagePreference,
    locale: ResolvedLanguage,
    autoReadAloud: boolean,
    deviceLabel: string,
  ) => void;
  notifyAppReady?: () => void;
  speakText?: (utteranceId: string, text: string, lang: string) => boolean;
  stopSpeaking?: () => void;
  getAppUpdateState?: () => string | AppUpdateSnapshot | null | undefined;
  checkForAppUpdate?: (manual: boolean) => string | AppUpdateSnapshot | null | undefined;
  downloadAppUpdate?: () => string | AppUpdateSnapshot | null | undefined;
  cancelAppUpdateDownload?: () => string | AppUpdateSnapshot | null | undefined;
  installAppUpdate?: () => string | AppUpdateSnapshot | null | undefined;
  getDeviceIdentity?: () => string | AndroidDeviceIdentity | null | undefined;
  signDevicePairingProof?: (
    targetServerDeviceId: string,
    accessMode: "lan" | "gate",
    issuedAt: string,
  ) => string | AndroidDevicePairingProof | null | undefined;
  signDeviceAuthChallenge?: (
    challengeId: string,
    nonce: string,
    targetServerDeviceId: string,
    accessMode: "lan" | "gate",
  ) => string | AndroidDeviceAuthSignature | null | undefined;
  getNotificationPermissionState?: () => string;
  requestNotificationPermission?: () =>
    string | { ok: boolean; permission?: string; pending?: boolean };
  notifyIncomingMessage?: (payloadJson: string) => boolean;
  isBackgroundKeepAliveEnabled?: () => boolean;
  setBackgroundKeepAlive?: (enabled: boolean) => boolean;
  saveImageToGallery?: (base64Data: string, mimeType: string, fileName: string) => string;
  shareImage?: (base64Data: string, mimeType: string, fileName: string) => string;
  consumePendingShare?: () => string;
  isVoiceInputSupported?: () => boolean;
  startVoiceInput?: (requestId: string, lang: string) => string;
}

declare global {
  interface Window {
    __confluaAndroidShell?: AndroidShellBridge;
    __confluaNavigateTargetPath?: (path: string) => boolean;
  }
}

export const androidShellRevision = ref(0);

export function bumpAndroidShellRevision(): void {
  androidShellRevision.value += 1;
}

export function getAndroidShell(): AndroidShellBridge | undefined {
  if (typeof window === "undefined" || shellKind() !== "android") {
    return undefined;
  }
  return window.__confluaAndroidShell;
}

export function callAndroidBridge<T>(invoke: (shell: AndroidShellBridge) => T, fallback: T): T {
  try {
    const shell = getAndroidShell();
    if (!shell) {
      return fallback;
    }
    return invoke(shell);
  } catch {
    return fallback;
  }
}

export function parseBridgeJsonStrict(rawResult: unknown): unknown {
  return typeof rawResult === "string" ? (JSON.parse(rawResult) as unknown) : rawResult;
}

export function parseBridgeJsonRecord(rawResult: unknown): Record<string, unknown> | null {
  if (rawResult === null || rawResult === undefined) {
    return null;
  }
  let parsed: unknown = rawResult;
  if (typeof rawResult === "string") {
    if (!rawResult.trim()) {
      return null;
    }
    try {
      parsed = JSON.parse(rawResult) as unknown;
    } catch {
      return null;
    }
  }
  if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
    return null;
  }
  return parsed as Record<string, unknown>;
}

export function nonEmptyTrimmedString(value: unknown): string | null {
  if (typeof value !== "string") {
    return null;
  }
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

export function subscribeAndroidWindowEvent<T>(
  eventName: string,
  parse: (detail: unknown) => T | null,
  listener: (value: T) => void,
): () => void {
  if (typeof window === "undefined" || typeof window.addEventListener !== "function") {
    return () => {};
  }
  const handler = (event: Event) => {
    const customEvent = event as CustomEvent<unknown>;
    const detail = parse(customEvent.detail);
    if (detail) {
      listener(detail);
    }
  };
  window.addEventListener(eventName, handler);
  return () => {
    window.removeEventListener(eventName, handler);
  };
}
