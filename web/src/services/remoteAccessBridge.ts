import { readonly, ref } from "vue";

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

const available = ref(false);
const snapshot = ref<RemoteAccessStateSnapshot | null>(null);
const error = ref<string | null>(null);
let initialized = false;
let version = 0;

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
  return typeof api()?.remote_access_get_state === "function";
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
  available.value = isRemoteAccessBridgeAvailable();
  if (!available.value) {
    snapshot.value = null;
    return;
  }
  const current = ++version;
  try {
    await apply(api()!.remote_access_get_state!(), current);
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

async function invoke(method: keyof PyWebViewApi, argument: unknown): Promise<void> {
  const bridge = api();
  const fn = bridge?.[method];
  if (!isRemoteAccessBridgeAvailable() || typeof fn !== "function") {
    throw new Error("Remote access bridge is unavailable.");
  }
  const current = ++version;
  try {
    await apply(
      (fn as (value: unknown) => Promise<unknown> | unknown).call(bridge, argument),
      current,
    );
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
    saveConfig: (payload: RemoteAccessConfigInput) => invoke("remote_access_save_config", payload),
    setEnabled: (enabled: boolean) => invoke("remote_access_set_enabled", enabled),
    approve: (requestId: string) => invoke("remote_access_approve_pairing", requestId),
    reject: (requestId: string) => invoke("remote_access_reject_pairing", requestId),
    revoke: (grantId: string) => invoke("remote_access_revoke_grant", grantId),
  };
}
