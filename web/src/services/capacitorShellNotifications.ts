import {
  callAndroidBridge,
  getAndroidShell,
  parseBridgeJsonRecord,
  subscribeAndroidWindowEvent,
} from "@/services/capacitorBridgeCore";
import { getAndroidShellInfo, isAndroidShell } from "@/services/capacitorShellInfo";
import {
  subscribeIncomingAlerts,
  useAlertPreferences,
  type IncomingAlertPayload,
} from "@/services/messageAlerts";

export const ANDROID_NOTIFICATION_PERMISSION_EVENT = "conflua-android-notification-permission";

const PERMISSION_REQUEST_TIMEOUT_MS = 15_000;
const NOTIFICATION_PREVIEW_MAX_LENGTH = 240;
const SAFE_SEGMENT_RE = /^[A-Za-z0-9_-]{1,64}$/;
const POSITIVE_INT_RE = /^[1-9][0-9]{0,17}$/;
const CONTROL_CHAR_RE = /[\u0000-\u001f\u007f]/;

export type AndroidNotificationPermissionState = "granted" | "denied" | "prompt" | "unsupported";

export interface AndroidNotificationPermissionResponse {
  ok: boolean;
  permission?: AndroidNotificationPermissionState;
  pending?: boolean;
}

function parsePermissionState(value: unknown): AndroidNotificationPermissionState {
  if (value === "granted" || value === "denied" || value === "prompt" || value === "unsupported") {
    return value;
  }
  return "unsupported";
}

/** Returns true when the Android shell exposes the native notification bridge methods. */
export function canUseAndroidNotifications(): boolean {
  const shell = getAndroidShell();
  return (
    typeof shell?.getNotificationPermissionState === "function" &&
    typeof shell?.notifyIncomingMessage === "function"
  );
}

/** Reads the current Android runtime/system notification permission state. */
export function getAndroidNotificationPermission(): AndroidNotificationPermissionState {
  return callAndroidBridge((shell) => {
    if (typeof shell.getNotificationPermissionState !== "function") {
      return "unsupported";
    }
    return parsePermissionState(shell.getNotificationPermissionState());
  }, "unsupported");
}

/** Requests Android notification permission, awaiting the native callback event with a 15s timeout when pending. */
export async function requestAndroidNotificationPermission(): Promise<AndroidNotificationPermissionState> {
  const shell = getAndroidShell();
  if (!shell || typeof shell.requestNotificationPermission !== "function") {
    return "unsupported";
  }

  let parsed: Record<string, unknown> | null;
  try {
    parsed = parseBridgeJsonRecord(shell.requestNotificationPermission());
  } catch {
    return getAndroidNotificationPermission();
  }
  if (!parsed || parsed.ok !== true) {
    return getAndroidNotificationPermission();
  }

  const initialPermission = parsePermissionState(parsed.permission);
  if (parsed.pending !== true) {
    return initialPermission;
  }

  if (typeof window === "undefined" || typeof window.addEventListener !== "function") {
    return initialPermission;
  }

  return new Promise<AndroidNotificationPermissionState>((resolve) => {
    let settled = false;

    const timer = setTimeout(() => {
      if (settled) {
        return;
      }
      settled = true;
      stopEvent();
      resolve(getAndroidNotificationPermission());
    }, PERMISSION_REQUEST_TIMEOUT_MS);

    const stopEvent = subscribeAndroidWindowEvent(
      ANDROID_NOTIFICATION_PERMISSION_EVENT,
      (rawDetail) => {
        const detail = parseBridgeJsonRecord(rawDetail);
        if (!detail) {
          return null;
        }
        const next = parsePermissionState(detail.permission);
        return next === "granted" || next === "denied" ? next : null;
      },
      (next) => {
        if (settled) {
          return;
        }
        settled = true;
        clearTimeout(timer);
        stopEvent();
        resolve(next);
      },
    );
  });
}

/** Reads whether the Android foreground keep-alive service is currently enabled. */
export function isAndroidBackgroundKeepAliveEnabled(): boolean {
  return callAndroidBridge((shell) => {
    if (typeof shell.isBackgroundKeepAliveEnabled !== "function") {
      return false;
    }
    return Boolean(shell.isBackgroundKeepAliveEnabled());
  }, false);
}

/** Toggles the Android foreground keep-alive service and returns the resulting enabled state. */
export function setAndroidBackgroundKeepAlive(enabled: boolean): boolean {
  return callAndroidBridge((shell) => {
    if (typeof shell.setBackgroundKeepAlive !== "function") {
      return false;
    }
    return Boolean(shell.setBackgroundKeepAlive(Boolean(enabled)));
  }, false);
}

/** Sends a structured incoming agent message payload to the Android native notification helper. */
export function postAndroidMessageNotification(
  payload: IncomingAlertPayload,
  deviceId?: string | null,
): boolean {
  const normalizedDeviceId = typeof deviceId === "string" ? deviceId.trim() : "";
  const wirePayload = {
    ...(normalizedDeviceId ? { deviceId: normalizedDeviceId } : {}),
    roomId: payload.roomId,
    roomName: payload.roomName,
    channelId: payload.channelId,
    ...(payload.channelName ? { channelName: payload.channelName } : {}),
    seq: payload.seq,
    messageId: payload.messageId,
    senderName: payload.senderName,
    preview: payload.preview.slice(0, NOTIFICATION_PREVIEW_MAX_LENGTH),
  };

  return callAndroidBridge((shell) => {
    if (typeof shell.notifyIncomingMessage !== "function") {
      return false;
    }
    return Boolean(shell.notifyIncomingMessage(JSON.stringify(wirePayload)));
  }, false);
}

/** Subscribes to the shared alert bus and forwards notifications to Android when desktopNotification is enabled. */
export function initAndroidAlertBridge(): () => void {
  return subscribeIncomingAlerts((payload) => {
    if (!isAndroidShell() || !canUseAndroidNotifications()) {
      return;
    }
    const { preferences } = useAlertPreferences();
    if (!preferences.value.desktopNotification) {
      return;
    }
    const deviceId = getAndroidShellInfo()?.activeDeviceId ?? undefined;
    postAndroidMessageNotification(payload, deviceId);
  });
}

/** Strictly validates an Android notification deep-link target path against the route allowlist. */
export function sanitizeAndroidTargetPath(rawPath: unknown): string | null {
  if (typeof rawPath !== "string" || CONTROL_CHAR_RE.test(rawPath)) {
    return null;
  }
  const path = rawPath.trim();
  if (
    !path ||
    !path.startsWith("/") ||
    path.includes("..") ||
    path.includes("//") ||
    path.includes("://") ||
    path.includes("#")
  ) {
    return null;
  }

  const questionIndex = path.indexOf("?");
  if (questionIndex !== -1 && path.indexOf("?", questionIndex + 1) !== -1) {
    return null;
  }

  const pathname = questionIndex === -1 ? path : path.slice(0, questionIndex);
  const query = questionIndex === -1 ? "" : path.slice(questionIndex + 1);
  if (questionIndex !== -1 && !query) {
    return null;
  }

  const segments = pathname.split("/");
  if (segments.length !== 3 || segments[0] !== "") {
    return null;
  }

  const kind = segments[1];
  const id = segments[2];
  if (!id || !SAFE_SEGMENT_RE.test(id)) {
    return null;
  }

  if (kind === "channel") {
    if (!query) {
      return `/channel/${id}`;
    }
    if (query.includes("&")) {
      return null;
    }
    const match = /^seq=([1-9][0-9]{0,17})$/.exec(query);
    if (!match || !POSITIVE_INT_RE.test(match[1]!)) {
      return null;
    }
    return `/channel/${id}?seq=${match[1]}`;
  }

  if (kind === "room") {
    if (!query) {
      return `/room/${id}`;
    }
    if (query.includes("&") || !query.startsWith("repo=")) {
      return null;
    }
    const rawRepo = query.slice("repo=".length);
    if (!rawRepo) {
      return null;
    }
    let decodedRepo: string;
    try {
      decodedRepo = decodeURIComponent(rawRepo);
    } catch {
      return null;
    }
    if (
      !decodedRepo.trim() ||
      CONTROL_CHAR_RE.test(decodedRepo) ||
      decodedRepo.includes("..") ||
      decodedRepo.includes("://") ||
      decodedRepo.includes("#")
    ) {
      return null;
    }
    return `/room/${id}?repo=${encodeURIComponent(decodedRepo)}`;
  }

  return null;
}

/** Registers window.__confluaNavigateTargetPath with allowlist sanitization for Android notification clicks. */
export function registerAndroidTargetNavigationHandler(
  handler: (safePath: string) => boolean,
): () => void {
  if (typeof window === "undefined") {
    return () => {};
  }
  const listener = (rawPath: string): boolean => {
    const safePath = sanitizeAndroidTargetPath(rawPath);
    if (!safePath) {
      return false;
    }
    return handler(safePath) !== false;
  };
  window.__confluaNavigateTargetPath = listener;
  return () => {
    if (window.__confluaNavigateTargetPath === listener) {
      delete window.__confluaNavigateTargetPath;
    }
  };
}
