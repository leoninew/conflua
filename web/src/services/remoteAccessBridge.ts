import { readonly, ref, watch } from "vue";

import { fetchAppInfo } from "@/services/appInfoApi";
import {
  isDesktopShell,
  isLocalTarget,
  useRemoteContext,
  type AccessMode,
} from "@/services/remoteContext";

export type RemoteConnectionStatus =
  "disabled" | "disconnected" | "connecting" | "connected" | "auth_error" | "error";

export interface RemoteAccessConfigView {
  enabled: boolean;
  gateUrl: string;
  serverDeviceId: string;
  hasDeviceSecret: boolean;
  pairingUrl: string | null;
}

export interface PendingPairingItem {
  accessMode: Exclude<AccessMode, "local">;
  requestId: string;
  serverDeviceId: string;
  deviceLabel: string;
  fingerprint: string;
  confirmCode: string;
  receivedAt: string;
  expiresAt: string;
}

export interface DeviceGrantItem {
  accessMode: Exclude<AccessMode, "local">;
  grantId: string;
  serverDeviceId: string;
  deviceLabel: string;
  fingerprint: string;
  clientDeviceId: string | null;
  createdAt: string;
  firstUsedAt: string | null;
  lastSeenAt: string | null;
  revokedAt: string | null;
  status: "active" | "revoked";
}

export interface RemoteGatewayItem {
  id: string;
  label: string;
  url: string;
  enabled?: boolean;
  connectionStatus?: RemoteConnectionStatus;
  lastError?: string | null;
  connectedAt?: string | null;
  pairingUrl?: string | null;
}

export interface AddRemoteGatewayInput {
  url: string;
  label?: string;
  activate?: boolean;
}

export interface UpdateRemoteGatewayInput {
  label?: string;
  url?: string;
  enabled?: boolean;
}

export interface RemoteAccessStateSnapshot {
  lan?: LanAccessState;
  config: RemoteAccessConfigView;
  gateways?: RemoteGatewayItem[];
  connectionStatus: RemoteConnectionStatus;
  lastError: string | null;
  connectedAt: string | null;
  pendingPairings: PendingPairingItem[];
  grants: DeviceGrantItem[];
}

export interface LanAccessAddress {
  host: string;
  label: string;
  url: string;
  preferred: boolean;
  enabled?: boolean;
  listening?: boolean;
  isVirtual?: boolean;
  error?: string | null;
}

export interface LanAccessState {
  enabled: boolean;
  port: number;
  status: "disabled" | "listening" | "error";
  lastError: string | null;
  selectedHost: string | null;
  enabledInterfaces?: string[];
  addresses: LanAccessAddress[];
  pairingUrl: string | null;
}

export interface LanConfigInput {
  enabled?: boolean;
  port?: number;
  host?: string;
  interfaces?: string[];
}

export interface RemoteAccessConfigInput {
  gateUrl: string;
  serverDeviceId?: string;
  deviceSecret?: string;
  enabled?: boolean;
}

declare global {
  interface PyWebViewApi {
    remote_access_get_state?: () => Promise<unknown> | unknown;
    remote_access_refresh_state?: () => Promise<unknown> | unknown;
    remote_access_save_config?: (payload: RemoteAccessConfigInput) => Promise<unknown> | unknown;
    remote_access_set_enabled?: (enabled: boolean) => Promise<unknown> | unknown;
    remote_access_add_gateway?: (payload: AddRemoteGatewayInput) => Promise<unknown> | unknown;
    remote_access_update_gateway?: (
      payload: UpdateRemoteGatewayInput & { gatewayId: string },
    ) => Promise<unknown> | unknown;
    remote_access_select_gateway?: (gatewayId: string) => Promise<unknown> | unknown;
    remote_access_delete_gateway?: (gatewayId: string) => Promise<unknown> | unknown;
    remote_access_save_lan_config?: (payload: LanConfigInput) => Promise<unknown> | unknown;
    remote_access_set_lan_enabled?: (enabled: boolean) => Promise<unknown> | unknown;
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
let httpProbePromise: Promise<TransportMode> | null = null;
let httpPollTimer: ReturnType<typeof setInterval> | undefined;
let lastStateEtag: string | null = null;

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
    typeof config.hasDeviceSecret !== "boolean" ||
    !strings(config, ["gateUrl", "serverDeviceId"]) ||
    !nullableStrings(config, ["pairingUrl"]) ||
    typeof state.connectionStatus !== "string" ||
    !statuses.includes(state.connectionStatus) ||
    !nullableStrings(state, ["lastError", "connectedAt"]) ||
    !Array.isArray(state.pendingPairings) ||
    !Array.isArray(state.grants)
  ) {
    throw new Error("Invalid remote access bridge response.");
  }
  if (state.lan !== undefined) {
    const lan = record(state.lan);
    const validEnabledInterfaces =
      lan.enabledInterfaces === undefined ||
      (Array.isArray(lan.enabledInterfaces) &&
        lan.enabledInterfaces.every((item) => typeof item === "string"));
    if (
      typeof lan.enabled !== "boolean" ||
      !Number.isInteger(lan.port) ||
      !["disabled", "listening", "error"].includes(String(lan.status)) ||
      !nullableStrings(lan, ["lastError", "selectedHost", "pairingUrl"]) ||
      !validEnabledInterfaces ||
      !Array.isArray(lan.addresses) ||
      !lan.addresses.every((item) => {
        const address = record(item);
        return (
          strings(address, ["host", "label", "url"]) &&
          typeof address.preferred === "boolean" &&
          (address.enabled === undefined || typeof address.enabled === "boolean") &&
          (address.listening === undefined || typeof address.listening === "boolean") &&
          (address.isVirtual === undefined || typeof address.isVirtual === "boolean") &&
          (address.error === undefined ||
            address.error === null ||
            typeof address.error === "string")
        );
      })
    ) {
      throw new Error("Invalid LAN access response.");
    }
  }
  let gateways: RemoteGatewayItem[] | undefined;
  if (state.gateways !== undefined) {
    if (!Array.isArray(state.gateways)) {
      throw new Error("Invalid gateways response.");
    }
    gateways = state.gateways.map((item) => {
      const gateway = record(item);
      if (
        !strings(gateway, ["id", "label", "url"]) ||
        (gateway.enabled !== undefined && typeof gateway.enabled !== "boolean") ||
        (gateway.connectionStatus !== undefined &&
          (typeof gateway.connectionStatus !== "string" ||
            !statuses.includes(gateway.connectionStatus))) ||
        (gateway.lastError !== undefined &&
          gateway.lastError !== null &&
          typeof gateway.lastError !== "string") ||
        (gateway.connectedAt !== undefined &&
          gateway.connectedAt !== null &&
          typeof gateway.connectedAt !== "string") ||
        (gateway.pairingUrl !== undefined &&
          gateway.pairingUrl !== null &&
          typeof gateway.pairingUrl !== "string")
      ) {
        throw new Error("Invalid gateway item response.");
      }
      const parsedGateway: RemoteGatewayItem = {
        id: String(gateway.id),
        label: String(gateway.label),
        url: String(gateway.url),
      };
      if (gateway.enabled !== undefined) {
        parsedGateway.enabled = gateway.enabled;
      }
      if (gateway.connectionStatus !== undefined) {
        parsedGateway.connectionStatus = gateway.connectionStatus as RemoteConnectionStatus;
      }
      if (gateway.lastError !== undefined) {
        parsedGateway.lastError = gateway.lastError;
      }
      if (gateway.connectedAt !== undefined) {
        parsedGateway.connectedAt = gateway.connectedAt;
      }
      if (gateway.pairingUrl !== undefined) {
        parsedGateway.pairingUrl = gateway.pairingUrl;
      }
      return parsedGateway;
    });
  }
  const pendingPairings = state.pendingPairings.map((item) => {
    const pair = record(item);
    if (
      !strings(pair, [
        "requestId",
        "serverDeviceId",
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
    return { ...pair, accessMode: parseAccessMode(pair.accessMode) };
  });
  const grants = state.grants.map((item) => {
    const grant = record(item);
    if (
      !strings(grant, ["grantId", "serverDeviceId", "deviceLabel", "fingerprint", "createdAt"]) ||
      !nullableStrings(grant, ["firstUsedAt", "lastSeenAt", "revokedAt", "clientDeviceId"]) ||
      (grant.status !== "active" && grant.status !== "revoked")
    ) {
      throw new Error("Invalid device grant response.");
    }
    const clientDeviceId =
      typeof grant.clientDeviceId === "string" && grant.clientDeviceId.trim()
        ? grant.clientDeviceId.trim()
        : null;
    return {
      ...grant,
      clientDeviceId,
      accessMode: parseAccessMode(grant.accessMode),
    };
  });
  return {
    ...state,
    ...(gateways !== undefined ? { gateways } : {}),
    pendingPairings,
    grants,
  } as RemoteAccessStateSnapshot;
}

function parseAccessMode(value: unknown) {
  if (value === undefined || value === "gate") {
    return "gate";
  }
  if (value === "lan") {
    return "lan";
  }
  throw new Error("Invalid device access mode.");
}

function api() {
  return typeof window === "undefined" ? undefined : window.pywebview?.api;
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
  options: {
    method: "GET" | "PUT" | "POST" | "PATCH" | "DELETE";
    body?: unknown;
    etag?: string | null;
  },
): Promise<{ notModified: true } | { notModified: false; payload: unknown; etag: string | null }> {
  if (typeof fetch !== "function") {
    throw new Error("Remote access bridge is unavailable.");
  }
  const headers: Record<string, string> = {};
  if (options.body !== undefined) {
    headers["Content-Type"] = "application/json";
  }
  if (options.etag) {
    headers["If-None-Match"] = options.etag;
  }
  const response = await fetch(`${LOCAL_REMOTE_ACCESS_BASE}${path}`, {
    method: options.method,
    credentials: "same-origin",
    headers: Object.keys(headers).length ? headers : undefined,
    body: options.body !== undefined ? JSON.stringify(options.body) : undefined,
  });
  if (response.status === 304) {
    return { notModified: true };
  }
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
  const etag = typeof response.headers?.get === "function" ? response.headers.get("ETag") : null;
  return { notModified: false, payload, etag };
}

function canUseLocalTransport(): boolean {
  const { accessMode, gateAvailable } = useRemoteContext();
  return isDesktopShell() || (accessMode.value === "local" && gateAvailable.value === false);
}

async function detectTransport(): Promise<TransportMode> {
  if (!canUseLocalTransport()) {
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
  if (httpProbePromise) {
    return httpProbePromise;
  }
  if (httpProbed || !isLocalTarget() || typeof fetch !== "function") {
    return "none";
  }
  httpProbed = true;
  httpProbePromise = (async (): Promise<TransportMode> => {
    try {
      const appInfo = await fetchAppInfo();
      if (typeof api()?.remote_access_get_state === "function") {
        stopHttpPolling();
        transport = "native";
        return "native";
      }
      if (appInfo.remoteAccessVisible === true && canUseLocalTransport()) {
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
  })().finally(() => {
    httpProbePromise = null;
  });
  return httpProbePromise;
}

async function apply(result: Promise<unknown> | unknown, current: number) {
  const parsed = parseRemoteAccessSnapshot(await result);
  if (current === version) {
    snapshot.value = parsed;
    error.value = null;
  }
  return parsed;
}

export async function refreshRemoteAccess(force = false): Promise<void> {
  const current = ++version;
  const activeTransport = await detectTransport();
  if (current !== version) {
    return;
  }
  available.value = activeTransport !== "none";
  if (!available.value) {
    snapshot.value = null;
    lastStateEtag = null;
    return;
  }
  try {
    if (activeTransport === "native") {
      const bridge = api()!;
      const fetchNative =
        force && typeof bridge.remote_access_refresh_state === "function"
          ? bridge.remote_access_refresh_state()
          : bridge.remote_access_get_state!();
      await apply(fetchNative, current);
    } else {
      const result = await requestLocalHttp(force ? "/state?refresh=true" : "/state", {
        method: "GET",
        etag: force ? null : lastStateEtag,
      });
      if (result.notModified) {
        if (current === version) {
          error.value = null;
        }
        return;
      }
      if (current === version) {
        lastStateEtag = result.etag;
      }
      await apply(result.payload, current);
    }
  } catch (caught) {
    if (current === version) {
      error.value = caught instanceof Error ? caught.message : String(caught);
    }
  }
}

export function initRemoteAccessBridge(): void {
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
  watch(
    canUseLocalTransport,
    (local) => {
      if (local || available.value) {
        void refreshRemoteAccess();
      }
    },
    { immediate: true },
  );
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
  httpSpec: { path: string; method: "PUT" | "POST" | "PATCH" | "DELETE"; body?: unknown },
): Promise<void> {
  const activeTransport = await detectTransport();
  if (activeTransport === "none") {
    throw new Error("Remote access bridge is unavailable.");
  }
  const current = ++version;
  try {
    if (activeTransport === "native") {
      await apply(invokeNative(method, argument), current);
    } else {
      lastStateEtag = null;
      const result = await requestLocalHttp(httpSpec.path, {
        method: httpSpec.method,
        body: httpSpec.body,
      });
      if (!result.notModified) {
        await apply(result.payload, current);
      }
    }
  } catch (caught) {
    if (current === version) {
      error.value = caught instanceof Error ? caught.message : String(caught);
    }
    throw caught;
  }
}

export function useRemoteAccessBridge() {
  const updateGateway = (gatewayId: string, payload: UpdateRemoteGatewayInput) =>
    invoke(
      "remote_access_update_gateway",
      { gatewayId, ...payload },
      {
        path: `/gateways/${encodeURIComponent(gatewayId)}`,
        method: "PATCH",
        body: payload,
      },
    );

  return {
    available: readonly(available),
    snapshot: readonly(snapshot),
    error: readonly(error),
    refresh: refreshRemoteAccess,
    saveLanConfig: (payload: LanConfigInput) =>
      invoke("remote_access_save_lan_config", payload, {
        path: "/lan/config",
        method: "PUT",
        body: payload,
      }),
    setLanEnabled: (enabled: boolean) =>
      invoke("remote_access_set_lan_enabled", enabled, {
        path: "/lan/enabled",
        method: "POST",
        body: { enabled },
      }),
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
    addGateway: (payload: AddRemoteGatewayInput) =>
      invoke("remote_access_add_gateway", payload, {
        path: "/gateways",
        method: "POST",
        body: payload,
      }),
    updateGateway,
    setGatewayEnabled: (gatewayId: string, enabled: boolean) =>
      updateGateway(gatewayId, { enabled }),
    selectGateway: (gatewayId: string) =>
      invoke("remote_access_select_gateway", gatewayId, {
        path: `/gateways/${encodeURIComponent(gatewayId)}/select`,
        method: "POST",
      }),
    deleteGateway: (gatewayId: string) =>
      invoke("remote_access_delete_gateway", gatewayId, {
        path: `/gateways/${encodeURIComponent(gatewayId)}`,
        method: "DELETE",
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
