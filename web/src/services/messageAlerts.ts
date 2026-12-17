import { ref } from "vue";

import { clientCacheKey } from "@/services/cacheKeys";
import { isAndroidShell } from "@/services/capacitorShell";
import {
  canUseAndroidNotifications,
  getAndroidNotificationPermission,
  requestAndroidNotificationPermission,
} from "@/services/capacitorShellNotifications";
import { browserStorage, readJSON, writeJSON } from "@/services/storage";

export type AlertScope = "mentions" | "all";

export interface AlertPreferences {
  desktopNotification: boolean;
  sound: boolean;
  scope: AlertScope;
}

export interface IncomingAlertPayload {
  roomId: string;
  roomName: string;
  channelId: string;
  channelName?: string;
  seq: number;
  messageId: string;
  senderName: string;
  preview: string;
  mentionsUser: boolean;
  createdAt: string;
}

export interface UnreadSummary {
  hasUnread: boolean;
  unreadRoomCount: number;
  unreadChannelCount: number;
}

export interface NotifyIncomingAlertOptions {
  isAppVisible?: boolean;
  isViewingChannel?: boolean;
  onNavigate?: (channelId: string, seq: number) => void;
  formatTitle?: (payload: IncomingAlertPayload) => string;
}

type NotificationConstructorLike = {
  new (
    title: string,
    options?: NotificationOptions,
  ): Notification & { onclick: ((event: Event) => unknown) | null; close?: () => void };
  permission: NotificationPermission;
  requestPermission: () => Promise<NotificationPermission>;
};

const DEFAULT_ALERT_PREFERENCES: AlertPreferences = {
  desktopNotification: false,
  sound: false,
  scope: "mentions",
};

const DEDUPE_CACHE_LIMIT = 200;

const preferences = ref<AlertPreferences>({ ...DEFAULT_ALERT_PREFERENCES });
let preferencesLoaded = false;

const seenMessageIds = new Set<string>();
const incomingAlertListeners = new Set<(payload: IncomingAlertPayload) => void>();
const unreadSummaryListeners = new Set<(summary: UnreadSummary) => void>();

let audioContext: AudioContext | null = null;

function sanitizePreferences(raw: unknown): AlertPreferences {
  if (typeof raw !== "object" || raw === null) {
    return { ...DEFAULT_ALERT_PREFERENCES };
  }
  const candidate = raw as Record<string, unknown>;
  return {
    desktopNotification:
      typeof candidate.desktopNotification === "boolean" ? candidate.desktopNotification : false,
    sound: typeof candidate.sound === "boolean" ? candidate.sound : false,
    scope:
      candidate.scope === "mentions" || candidate.scope === "all" ? candidate.scope : "mentions",
  };
}

function ensurePreferencesLoaded(): void {
  if (preferencesLoaded) {
    return;
  }
  preferencesLoaded = true;
  const storage = browserStorage();
  if (!storage) {
    preferences.value = { ...DEFAULT_ALERT_PREFERENCES };
    return;
  }
  const raw = readJSON<unknown>(
    storage,
    clientCacheKey("message-alerts"),
    DEFAULT_ALERT_PREFERENCES,
  );
  preferences.value = sanitizePreferences(raw);
}

function persistPreferences(next: AlertPreferences): void {
  preferences.value = next;
  preferencesLoaded = true;
  const storage = browserStorage();
  if (!storage) {
    return;
  }
  try {
    writeJSON(storage, clientCacheKey("message-alerts"), next);
  } catch {
    // Ignore storage quota / private mode failures so in-memory preferences still apply.
  }
}

/** Exposes reactive message alert preferences and localStorage-persisted mutators. */
export function useAlertPreferences() {
  ensurePreferencesLoaded();

  function setDesktopNotification(enabled: boolean): void {
    ensurePreferencesLoaded();
    persistPreferences({
      ...preferences.value,
      desktopNotification: Boolean(enabled),
    });
  }

  function setSound(enabled: boolean): void {
    ensurePreferencesLoaded();
    persistPreferences({
      ...preferences.value,
      sound: Boolean(enabled),
    });
  }

  function setScope(scope: AlertScope): void {
    ensurePreferencesLoaded();
    persistPreferences({
      ...preferences.value,
      scope: scope === "all" ? "all" : "mentions",
    });
  }

  return {
    preferences,
    setDesktopNotification,
    setSound,
    setScope,
  };
}

function getNotificationConstructor(): NotificationConstructorLike | undefined {
  if (isAndroidShell() || typeof window === "undefined") {
    return undefined;
  }
  const globalCtor = (globalThis as { Notification?: unknown }).Notification;
  if (typeof globalCtor === "function") {
    return globalCtor as NotificationConstructorLike;
  }
  const windowCtor = (window as { Notification?: unknown }).Notification;
  return typeof windowCtor === "function" ? (windowCtor as NotificationConstructorLike) : undefined;
}

/** Returns whether desktop or Android native notifications are supported in the current environment. */
export function isDesktopNotificationSupported(): boolean {
  if (isAndroidShell()) {
    return canUseAndroidNotifications();
  }
  return getNotificationConstructor() !== undefined;
}

/** Reads the current browser or Android notification permission state or "unsupported". */
export function getNotificationPermission(): NotificationPermission | "unsupported" {
  if (isAndroidShell()) {
    if (!canUseAndroidNotifications()) {
      return "unsupported";
    }
    const state = getAndroidNotificationPermission();
    return state === "prompt" ? "default" : state;
  }
  const ctor = getNotificationConstructor();
  if (!ctor) {
    return "unsupported";
  }
  return ctor.permission ?? "default";
}

/** Requests browser or Android notification permission when supported. */
export async function requestNotificationPermission(): Promise<
  NotificationPermission | "unsupported"
> {
  if (isAndroidShell()) {
    if (!canUseAndroidNotifications()) {
      return "unsupported";
    }
    const state = await requestAndroidNotificationPermission();
    return state === "prompt" ? "default" : state;
  }
  const ctor = getNotificationConstructor();
  if (!ctor || typeof ctor.requestPermission !== "function") {
    return "unsupported";
  }
  try {
    return await Promise.resolve(ctor.requestPermission());
  } catch {
    return getNotificationPermission();
  }
}

function getAudioContextConstructor(): (new () => AudioContext) | undefined {
  const globalScope = globalThis as {
    AudioContext?: unknown;
    webkitAudioContext?: unknown;
  };
  if (typeof globalScope.AudioContext === "function") {
    return globalScope.AudioContext as new () => AudioContext;
  }
  if (typeof globalScope.webkitAudioContext === "function") {
    return globalScope.webkitAudioContext as new () => AudioContext;
  }
  if (typeof window !== "undefined") {
    const winScope = window as unknown as {
      AudioContext?: unknown;
      webkitAudioContext?: unknown;
    };
    if (typeof winScope.AudioContext === "function") {
      return winScope.AudioContext as new () => AudioContext;
    }
    if (typeof winScope.webkitAudioContext === "function") {
      return winScope.webkitAudioContext as new () => AudioContext;
    }
  }
  return undefined;
}

function ensureAudioContext(): AudioContext | null {
  if (audioContext) {
    return audioContext;
  }
  const Ctor = getAudioContextConstructor();
  if (!Ctor) {
    return null;
  }
  try {
    audioContext = new Ctor();
    return audioContext;
  } catch {
    return null;
  }
}

/** Unlocks or resumes the shared Web Audio context after a user gesture. */
export function unlockAlertAudio(): void {
  const ctx = ensureAudioContext();
  if (!ctx || ctx.state !== "suspended" || typeof ctx.resume !== "function") {
    return;
  }
  try {
    void ctx.resume().catch(() => undefined);
  } catch {
    // Ignore audio context resume rejections in restricted environments.
  }
}

/** Plays a subtle two-tone chime via Web Audio API; safely no-ops when unsupported. */
export function playAlertChime(): void {
  const ctx = ensureAudioContext();
  if (!ctx) {
    return;
  }
  try {
    if (ctx.state === "suspended" && typeof ctx.resume === "function") {
      void ctx.resume().catch(() => undefined);
    }
    const now = ctx.currentTime;
    const notes: ReadonlyArray<{ freq: number; start: number; duration: number }> = [
      { freq: 587.33, start: now, duration: 0.11 },
      { freq: 880, start: now + 0.09, duration: 0.16 },
    ];
    for (const note of notes) {
      const oscillator = ctx.createOscillator();
      const gain = ctx.createGain();
      oscillator.type = "sine";
      oscillator.frequency.setValueAtTime(note.freq, note.start);
      gain.gain.setValueAtTime(0.0001, note.start);
      gain.gain.exponentialRampToValueAtTime(0.06, note.start + 0.015);
      gain.gain.exponentialRampToValueAtTime(0.0001, note.start + note.duration);
      oscillator.connect(gain);
      gain.connect(ctx.destination);
      oscillator.start(note.start);
      oscillator.stop(note.start + note.duration + 0.01);
    }
  } catch {
    // Safely no-op if browser blocks autoplay or mocks omit AudioNode methods.
  }
}

/** Subscribes to deduplicated, scope-matched incoming agent alerts. */
export function subscribeIncomingAlerts(
  listener: (payload: IncomingAlertPayload) => void,
): () => void {
  incomingAlertListeners.add(listener);
  return () => {
    incomingAlertListeners.delete(listener);
  };
}

/** Subscribes to aggregated workspace unread summary updates. */
export function subscribeUnreadSummary(listener: (summary: UnreadSummary) => void): () => void {
  unreadSummaryListeners.add(listener);
  return () => {
    unreadSummaryListeners.delete(listener);
  };
}

/** Publishes the current aggregated unread summary to all registered subscribers. */
export function publishUnreadSummary(summary: UnreadSummary): void {
  for (const listener of Array.from(unreadSummaryListeners)) {
    try {
      listener(summary);
    } catch {
      // Isolate subscriber errors.
    }
  }
}

function recordMessageId(messageId: string): boolean {
  if (!messageId || seenMessageIds.has(messageId)) {
    return false;
  }
  seenMessageIds.add(messageId);
  while (seenMessageIds.size > DEDUPE_CACHE_LIMIT) {
    const oldest = seenMessageIds.values().next().value;
    if (oldest === undefined) {
      break;
    }
    seenMessageIds.delete(oldest);
  }
  return true;
}

function hasFocusedApp(explicitVisible?: boolean): boolean {
  if (explicitVisible === false) {
    return false;
  }
  const visible =
    explicitVisible !== undefined
      ? explicitVisible
      : typeof document !== "undefined" && document.visibilityState !== "hidden";
  if (!visible) {
    return false;
  }
  if (typeof document !== "undefined" && typeof document.hasFocus === "function") {
    return document.hasFocus();
  }
  return true;
}

/** Processes an arriving agent message: deduplicates, filters by scope, broadcasts, and triggers local alerts when unfocused or away. */
export function notifyIncomingAgentMessage(
  payload: IncomingAlertPayload,
  options?: NotifyIncomingAlertOptions,
): void {
  ensurePreferencesLoaded();
  if (!recordMessageId(payload.messageId)) {
    return;
  }
  if (preferences.value.scope === "mentions" && !payload.mentionsUser) {
    return;
  }

  for (const listener of Array.from(incomingAlertListeners)) {
    try {
      listener(payload);
    } catch {
      // Isolate subscriber failures.
    }
  }

  const isViewingChannel = options?.isViewingChannel ?? false;
  if (hasFocusedApp(options?.isAppVisible) && isViewingChannel) {
    return;
  }

  if (
    !isAndroidShell() &&
    preferences.value.desktopNotification &&
    getNotificationPermission() === "granted"
  ) {
    const NotificationCtor = getNotificationConstructor();
    if (NotificationCtor) {
      try {
        const title = options?.formatTitle
          ? options.formatTitle(payload)
          : `${payload.senderName} · ${payload.roomName}`;
        const notification = new NotificationCtor(title, {
          body: payload.preview,
          tag: `conflua:${payload.channelId}`,
        });
        notification.onclick = () => {
          try {
            window?.focus?.();
          } catch {
            // Ignore focus restrictions.
          }
          options?.onNavigate?.(payload.channelId, payload.seq);
          try {
            notification.close?.();
          } catch {
            // Ignore close failures on stubbed notifications.
          }
        };
      } catch {
        // Ignore Notification constructor failures in restricted browser contexts.
      }
    }
  }

  if (preferences.value.sound) {
    playAlertChime();
  }
}

/** Resets preferences cache, dedupe history, audio state, and bus listeners for tests. */
export function resetMessageAlertsForTest(): void {
  seenMessageIds.clear();
  incomingAlertListeners.clear();
  unreadSummaryListeners.clear();
  preferences.value = { ...DEFAULT_ALERT_PREFERENCES };
  preferencesLoaded = false;
  if (audioContext && typeof audioContext.close === "function") {
    try {
      void audioContext.close().catch(() => undefined);
    } catch {
      // Ignore close failure on stubbed contexts.
    }
  }
  audioContext = null;
}
