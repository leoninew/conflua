import { readonly, ref } from "vue";

import { fetchAppInfo } from "@/services/appInfoApi";
import { isRemoteMode } from "@/services/remoteContext";

export type RemoteConnectionStatus =
  "disabled" | "disconnected" | "connecting" | "connected" | "auth_error" | "error";

export interface RemoteAccessConfigView {
  enabled: boolean;
  gateUrl: string;
  instanceId: string;
  hasInstanceSecret: boolean;
  pairingUrl: string | null;
}

export interface PendingPairingItem {
  requestId: string;
  instanceId: string;
  deviceLabel: string;
  fingerprint: string;
  confirmCode: string;
  receivedAt: string;
  expiresAt: string;
}

export interface DeviceGrantItem {
  grantId: string;
  instanceId: string;
  deviceLabel: string;
  fingerprint: string;
  createdAt: string;
  firstUsedAt: string | null;
  lastSeenAt: string | null;
  revokedAt: string | null;
  status: "active" | "revoked";
}

export interface RemoteAccessStateSnapshot {
  config: RemoteAccessConfigView;
  connectionStatus: RemoteConnectionStatus;
  lastError: string | null;
  connectedAt: string | null;
  pendingPairings: PendingPairingItem[];
  grants: DeviceGrantItem[];
}

export interface RemoteAccessConfigInput {
  gateUrl: string;
  instanceId?: string;
  instanceSecret?: string;
  enabled?: boolean;
}

declare global {
  interface PyWebViewApi {
    remote_access_get_state?: () => Promise<unknown> | unknown;
    remote_access_save_config?: (payload: RemoteAccessConfigInput) => Promise<unknown> | unknown;
    remote_access_set_enabled?: (enabled: boolean) => Promise<unknown> | unknown;
    remote_access_approve_pairing?: (requestId: string) => Promise<unknown> | unknown;
    remote_access_reject_pairing?: (requestId: string) => Promise<unknown> | unknown;
    remote_access_revoke_grant?: (grantId: string) => Promise<unknown> | unknown;
  }

  interface Window {
    __confluaRemoteAccessUpdated?: () => void;
  }
}

type TransportMode = "none" | "native" | "http";

const LOCAL_REMOTE_ACCESS_BASE = "/local/remote-access";
const HTTP_POLL_INTERVAL_MS = 3000;

const available = ref(false);
const snapshot = ref<RemoteAccessStateSnapshot | null>(null);
const error = ref<string | null>(null);
let initialized = false;
let version = 0;
let transport: TransportMode = "none";
let httpProbed = false;
let httpPollTimer: ReturnType<typeof setInterval> | undefined;

function record(value: unknown): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new Error("Invalid remote access bridge response.");
  }
  return value as Record<string, unknown>;
}

function strings(value: Record<string, unknown>, keys: string[]): boolean {
  return keys.every((key) => typeof value[key] === "string");
}

function nullableStrings(value: Record<string, unknown>, keys: string[]): boolean {
  return keys.every((key) => value[key] === null || typeof value[key] === "string");
}

export function parseRemoteAccessSnapshot(value: unknown): RemoteAccessStateSnapshot {
  const state = record(value);
  const config = record(state.config);
  const statuses = ["disabled", "disconnected", "connecting", "connected", "auth_error", "error"];
  if (
    typeof config.enabled !== "boolean" ||
    typeof config.hasInstanceSecret !== "boolean" ||
    !strings(config, ["gateUrl", "instanceId"]) ||
    !nullableStrings(config, ["pairingUrl"]) ||
    typeof state.connectionStatus !== "string" ||
    !statuses.includes(state.connectionStatus) ||
    !nullableStrings(state, ["lastError", "connectedAt"]) ||
    !Array.isArray(state.pendingPairings) ||
    !Array.isArray(state.grants)
  ) {
    throw new Error("Invalid remote access bridge response.");
  }
  for (const item of state.pendingPairings) {
    const pair = record(item);
    if (
      !strings(pair, [
        "requestId",
        "instanceId",
        "deviceLabel",
        "fingerprint",
        "confirmCode",
        "receivedAt",
        "expiresAt",
      ]) ||
      !/^\d{6}$/.test(String(pair.confirmCode)) ||
      !Number.isFinite(Date.parse(String(pair.expiresAt)))
    ) {
      throw new Error("Invalid pending pairing response.");
    }
  }
  for (const item of state.grants) {
    const grant = record(item);
    if (
      !strings(grant, ["grantId", "instanceId", "deviceLabel", "fingerprint", "createdAt"]) ||
      !nullableStrings(grant, ["firstUsedAt", "lastSeenAt", "revokedAt"]) ||
      (grant.status !== "active" && grant.status !== "revoked")
    ) {
      throw new Error("Invalid device grant response.");
    }
  }
  return value as RemoteAccessStateSnapshot;
}

function api() {
  return typeof window === "undefined" ? undefined : window.pywebview?.api;
}

export function isRemoteAccessBridgeAvailable(): boolean {
  return typeof api()?.remote_access_get_state === "function" || transport === "http";
}

function stopHttpPolling(): void {
  if (httpPollTimer !== undefined) {
    clearInterval(httpPollTimer);
    httpPollTimer = undefined;
  }
}

function startHttpPolling(): void {
  if (httpPollTimer !== undefined || typeof window === "undefined") {
    return;
  }
  httpPollTimer = setInterval(() => {
    if (transport !== "http") {
      stopHttpPolling();
      return;
    }
    if (typeof document !== "undefined" && document.visibilityState === "hidden") {
      return;
    }
    void refreshRemoteAccess();
  }, HTTP_POLL_INTERVAL_MS);
}

async function requestLocalHttp(
  path: string,
  options: { method: "GET" | "PUT" | "POST"; body?: unknown },
): Promise<unknown> {
  if (typeof fetch !== "function") {
    throw new Error("Remote access bridge is unavailable.");
  }
  const response = await fetch(`${LOCAL_REMOTE_ACCESS_BASE}${path}`, {
    method: options.method,
    credentials: "same-origin",
    headers: options.body !== undefined ? { "Content-Type": "application/json" } : undefined,
    body: options.body !== undefined ? JSON.stringify(options.body) : undefined,
  });
  let payload: unknown = null;
  try {
    payload = await response.json();
  } catch {
    payload = null;
  }
  if (!response.ok) {
    const detail =
      payload &&
      typeof payload === "object" &&
      "detail" in payload &&
      typeof payload.detail === "string"
        ? payload.detail
        : `HTTP ${response.status}`;
    throw new Error(detail);
  }
  return payload;
}

async function detectTransport(): Promise<TransportMode> {
  if (isRemoteMode()) {
    stopHttpPolling();
    transport = "none";
    return "none";
  }
  if (typeof api()?.remote_access_get_state === "function") {
    stopHttpPolling();
    transport = "native";
    return "native";
  }
  if (transport === "http") {
    return "http";
  }
  if (httpProbed || typeof fetch !== "function") {
    return "none";
  }
  httpProbed = true;
  try {
    const appInfo = await fetchAppInfo();
    if (typeof api()?.remote_access_get_state === "function") {
      stopHttpPolling();
      transport = "native";
      return "native";
    }
    if (appInfo.remoteAccessVisible === true && !isRemoteMode()) {
      transport = "http";
      startHttpPolling();
      return "http";
    }
  } catch {
    // Non-local or mocked test environments without /api/app stay unavailable.
  }
  if (typeof api()?.remote_access_get_state === "function") {
    stopHttpPolling();
    transport = "native";
    return "native";
  }
  transport = "none";
  return "none";
}

async function apply(result: Promise<unknown> | unknown, current: number) {
  const parsed = parseRemoteAccessSnapshot(await result);
  if (current === version) {
    snapshot.value = parsed;
    error.value = null;
  }
  return parsed;
}

export async function refreshRemoteAccess(): Promise<void> {
  const current = ++version;
  const activeTransport = await detectTransport();
  if (current !== version) {
    return;
  }
  available.value = activeTransport !== "none";
  if (!available.value) {
    snapshot.value = null;
    return;
  }
  try {
    if (activeTransport === "native") {
      await apply(api()!.remote_access_get_state!(), current);
    } else {
      await apply(requestLocalHttp("/state", { method: "GET" }), current);
    }
  } catch (caught) {
    if (current === version) {
      error.value = caught instanceof Error ? caught.message : String(caught);
    }
  }
}

function initialize(): void {
  if (initialized || typeof window === "undefined") {
    return;
  }
  initialized = true;
  window.addEventListener("pywebviewready", () => void refreshRemoteAccess());
  const previous = window.__confluaRemoteAccessUpdated;
  window.__confluaRemoteAccessUpdated = () => {
    previous?.();
    void refreshRemoteAccess();
  };
  void refreshRemoteAccess();
}

async function invokeNative(method: keyof PyWebViewApi, argument: unknown): Promise<unknown> {
  const bridge = api();
  const fn = bridge?.[method];
  if (typeof api()?.remote_access_get_state !== "function" || typeof fn !== "function") {
    throw new Error("Remote access bridge is unavailable.");
  }
  return (fn as (value: unknown) => Promise<unknown> | unknown).call(bridge, argument);
}

async function invoke(
  method: keyof PyWebViewApi,
  argument: unknown,
  httpSpec: { path: string; method: "PUT" | "POST"; body?: unknown },
): Promise<void> {
  const activeTransport = await detectTransport();
  if (activeTransport === "none") {
    throw new Error("Remote access bridge is unavailable.");
  }
  const current = ++version;
  try {
    const promise =
      activeTransport === "native"
        ? invokeNative(method, argument)
        : requestLocalHttp(httpSpec.path, { method: httpSpec.method, body: httpSpec.body });
    await apply(promise, current);
  } catch (caught) {
    if (current === version) {
      error.value = caught instanceof Error ? caught.message : String(caught);
    }
    throw caught;
  }
}

export function useRemoteAccessBridge() {
  initialize();
  return {
    available: readonly(available),
    snapshot: readonly(snapshot),
    error: readonly(error),
    refresh: refreshRemoteAccess,
    saveConfig: (payload: RemoteAccessConfigInput) =>
      invoke("remote_access_save_config", payload, {
        path: "/config",
        method: "PUT",
        body: payload,
      }),
    setEnabled: (enabled: boolean) =>
      invoke("remote_access_set_enabled", enabled, {
        path: "/enabled",
        method: "POST",
        body: { enabled },
      }),
    approve: (requestId: string) =>
      invoke("remote_access_approve_pairing", requestId, {
        path: `/pairings/${encodeURIComponent(requestId)}/approve`,
        method: "POST",
      }),
    reject: (requestId: string) =>
      invoke("remote_access_reject_pairing", requestId, {
        path: `/pairings/${encodeURIComponent(requestId)}/reject`,
        method: "POST",
      }),
    revoke: (grantId: string) =>
      invoke("remote_access_revoke_grant", grantId, {
        path: `/grants/${encodeURIComponent(grantId)}/revoke`,
        method: "POST",
      }),
  };
}
