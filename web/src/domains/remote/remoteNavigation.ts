import type { LocationQueryRaw } from "vue-router";

import {
  canManageAndroidDevices,
  canSyncAndroidDeviceEndpointState,
  getAndroidShellInfo,
  isAndroidShell,
  syncAndroidDeviceEndpointState,
  type AndroidEndpointAuthState,
} from "@/services/capacitorShell";
import {
  checkGateAccess,
  checkLanAccess,
  probeGateAccess,
  type GateAccessState,
} from "@/services/pairingApi";
import {
  INSTANCE_QUERY_PARAM,
  enableLanMode,
  getRemoteSessionGeneration,
  isDesktopShell,
  isRemoteMode,
  isRemotePath,
  isValidInstanceId,
  markAuthorized,
  markOffline,
  markUnpaired,
  notifyRemoteRevoked,
  selectInstance,
  useRemoteContext,
  type RemoteRevocationTarget,
} from "@/services/remoteContext";
import { ApiClientError } from "@/services/api";
import { mobileSessionCacheKey } from "@/services/cacheKeys";

export function sanitizeRedirectTarget(raw: unknown): string | undefined {
  const candidate = Array.isArray(raw) ? raw[0] : raw;
  if (typeof candidate !== "string") {
    return undefined;
  }
  const trimmed = candidate.trim();
  if (!trimmed.startsWith("/") || trimmed.startsWith("//") || isRemotePath(trimmed.split("?")[0])) {
    return undefined;
  }
  return trimmed;
}

export function buildAuthorizedTarget(
  instanceId: string,
  redirect?: unknown,
):
  | { name: "room"; query: LocationQueryRaw }
  | { path: string; query: LocationQueryRaw; hash?: string } {
  const safeRedirect = sanitizeRedirectTarget(redirect);
  const isLan = useRemoteContext().accessMode.value === "lan";
  if (!safeRedirect) {
    return { name: "room", query: isLan ? {} : { [INSTANCE_QUERY_PARAM]: instanceId } };
  }
  const parsed = new URL(safeRedirect, "http://conflua.local");
  const query: LocationQueryRaw = {};
  for (const [key, value] of parsed.searchParams.entries()) {
    query[key] = value;
  }
  if (isLan) {
    delete query[INSTANCE_QUERY_PARAM];
  } else {
    query[INSTANCE_QUERY_PARAM] = instanceId;
  }
  return {
    path: parsed.pathname,
    query,
    ...(parsed.hash ? { hash: parsed.hash } : {}),
  };
}

let probePromise: Promise<void> | undefined;
let legacyMigrationDone = false;
let lastSyncedAndroidEndpointKey: string | undefined;

export function syncCurrentEndpointToAndroid(
  authState?: AndroidEndpointAuthState,
  options?: { mode?: "lan" | "gate"; instanceId?: string; label?: string },
): void {
  if (typeof window === "undefined" || isDesktopShell() || !canSyncAndroidDeviceEndpointState()) {
    return;
  }
  const remote = useRemoteContext();
  const mode = options?.mode ?? (remote.accessMode.value === "lan" ? "lan" : "gate");
  const origin = (window.location?.origin ?? "").replace(/\/+$/, "");
  if (!origin) {
    return;
  }
  const instanceId = (options?.instanceId ?? remote.instanceId.value ?? "").trim();
  if (mode === "gate" && !instanceId) {
    return;
  }
  const label = (
    options?.label ??
    (mode === "lan"
      ? (remote.lanLabel.value ?? "")
      : (remote.knownInstances.value.find((item) => item.instanceId === instanceId)?.label ?? ""))
  ).trim();
  const mappedState: AndroidEndpointAuthState =
    authState ??
    (remote.authState.value === "authorized" ||
    remote.authState.value === "unpaired" ||
    remote.authState.value === "revoked"
      ? remote.authState.value
      : "unknown");
  const syncKey = `${mode}|${origin.toLowerCase()}|${instanceId}|${label}|${mappedState}`;
  if (syncKey === lastSyncedAndroidEndpointKey) {
    return;
  }
  const result = syncAndroidDeviceEndpointState(mode, origin, instanceId, label, mappedState);
  if (result.ok) {
    lastSyncedAndroidEndpointKey = syncKey;
  }
}

export function migrateLegacyKnownInstancesToAndroid(): number {
  if (
    legacyMigrationDone ||
    typeof window === "undefined" ||
    isDesktopShell() ||
    !canManageAndroidDevices()
  ) {
    return 0;
  }
  const remote = useRemoteContext();
  if (remote.accessMode.value === "lan") {
    return 0;
  }
  const origin = (window.location?.origin ?? "").replace(/\/+$/, "");
  if (!origin) {
    return 0;
  }
  const info = getAndroidShellInfo();
  const existingKeys = new Set<string>();
  for (const device of info?.devices ?? []) {
    for (const endpoint of device.endpoints) {
      if (endpoint.mode === "gate" && endpoint.instanceId) {
        existingKeys.add(
          `${endpoint.origin.replace(/\/+$/, "").toLowerCase()}|${endpoint.instanceId}`,
        );
      }
    }
  }
  legacyMigrationDone = true;
  let migrated = 0;
  const normalizedOrigin = origin.toLowerCase();
  for (const record of remote.knownInstances.value) {
    const key = `${normalizedOrigin}|${record.instanceId}`;
    if (existingKeys.has(key)) {
      continue;
    }
    const result = syncAndroidDeviceEndpointState(
      "gate",
      origin,
      record.instanceId,
      record.label ?? "",
      "unknown",
    );
    if (result.ok) {
      migrated++;
      existingKeys.add(key);
    }
  }
  return migrated;
}

function applyAccessState(
  state: GateAccessState,
  target: RemoteRevocationTarget,
  options?: { mode?: "lan" | "gate"; label?: string },
): void {
  switch (state) {
    case "authorized":
      markAuthorized(target.instanceId);
      syncCurrentEndpointToAndroid("authorized", {
        mode: options?.mode,
        instanceId: target.instanceId,
        label: options?.label,
      });
      break;
    case "revoked":
      notifyRemoteRevoked("grant_revoked", target);
      syncCurrentEndpointToAndroid("revoked", {
        mode: options?.mode,
        instanceId: target.instanceId,
        label: options?.label,
      });
      break;
    case "offline":
      markOffline();
      break;
    case "unpaired":
      markUnpaired();
      syncCurrentEndpointToAndroid("unpaired", {
        mode: options?.mode,
        instanceId: target.instanceId,
        label: options?.label,
      });
  }
}

async function detectAccessMode(): Promise<void> {
  const remote = useRemoteContext();
  const gateController = new AbortController();
  const gateProbe = probeGateAccess(remote.instanceId.value, gateController.signal);
  const lan = await checkLanAccess().catch(() => undefined);
  if (isDesktopShell() || isRemoteMode()) {
    gateController.abort();
    return;
  }
  if (lan) {
    gateController.abort();
    enableLanMode(lan.instanceId, lan.label);
    applyAccessState(lan.state, { instanceId: lan.instanceId }, { mode: "lan", label: lan.label });
    return;
  }
  const result = await gateProbe;
  if (isDesktopShell() || isRemoteMode()) {
    return;
  }
  remote.setGateAvailable(result.available);
  if (!result.available || !result.access) {
    return;
  }
  const { state, instanceId } = result.access;
  if (remote.instanceId.value && remote.instanceId.value !== instanceId) {
    return;
  }
  if (selectInstance(instanceId)) {
    applyAccessState(state, { instanceId }, { mode: "gate" });
  }
}

export async function ensureRemoteModeDetected(to: {
  path: string;
  query: Record<string, unknown>;
}): Promise<boolean> {
  if (isDesktopShell()) {
    return false;
  }
  const remote = useRemoteContext();
  if (remote.accessMode.value === "lan") {
    return true;
  }
  if (to.path.replace(/\/$/, "") === "/remote" || INSTANCE_QUERY_PARAM in to.query) {
    const rawQuery = Array.isArray(to.query[INSTANCE_QUERY_PARAM])
      ? to.query[INSTANCE_QUERY_PARAM][0]
      : to.query[INSTANCE_QUERY_PARAM];
    remote.enableRemoteMode(isValidInstanceId(rawQuery) ? rawQuery : undefined);
    return true;
  }
  if (remote.remoteMode.value) {
    return true;
  }
  if (remote.gateAvailable.value === undefined) {
    probePromise ??= detectAccessMode().finally(() => {
      probePromise = undefined;
    });
    await probePromise;
  }
  if (!isRemoteMode() && isRemotePath(to.path)) {
    remote.enableRemoteMode();
  }
  return isRemoteMode();
}

export const MOBILE_VIEWPORT_MEDIA_QUERY = "(max-width: 720px)";

export function isMobileViewport(): boolean {
  return (
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia(MOBILE_VIEWPORT_MEDIA_QUERY).matches === true
  );
}

export function isMobileClient(mobileViewport = isMobileViewport()): boolean {
  return !isDesktopShell() && (isAndroidShell() || mobileViewport);
}

export function shouldLandOnEmptyConnectionsForAndroid(to: {
  name?: unknown;
  query?: Record<string, unknown>;
}): boolean {
  if (isDesktopShell() || !canManageAndroidDevices()) {
    return false;
  }
  if (to.name === "connections" || to.name === "client-settings") {
    return false;
  }
  const remote = useRemoteContext();
  if (remote.accessMode.value === "lan") {
    return false;
  }
  if (to.query && INSTANCE_QUERY_PARAM in to.query) {
    return false;
  }
  migrateLegacyKnownInstancesToAndroid();
  const info = getAndroidShellInfo();
  return Boolean(info && info.devices.length === 0);
}

export function claimMobileWebColdSplash(): boolean {
  if (
    typeof window === "undefined" ||
    isDesktopShell() ||
    isAndroidShell() ||
    !isMobileViewport()
  ) {
    return false;
  }
  try {
    const storage = window.sessionStorage;
    const splashKey = mobileSessionCacheKey("splash-shown");
    if (!storage || storage.getItem(splashKey) === "1") {
      return false;
    }
    storage.setItem(splashKey, "1");
    return true;
  } catch {
    return false;
  }
}

export function resetRemoteProbeForTest(): void {
  probePromise = undefined;
  legacyMigrationDone = false;
  lastSyncedAndroidEndpointKey = undefined;
}

export type RemoteAccessVerificationResult =
  "authorized" | "unpaired" | "revoked" | "offline" | "not_found" | "error";

export async function verifyRemoteAccess(
  instanceId: string,
  signal?: AbortSignal,
): Promise<RemoteAccessVerificationResult> {
  const remote = useRemoteContext();
  const startGeneration = getRemoteSessionGeneration();
  const isCurrent = () =>
    !signal?.aborted &&
    getRemoteSessionGeneration() === startGeneration &&
    remote.instanceId.value === instanceId;
  const target = { instanceId, generation: startGeneration };

  try {
    const result =
      remote.accessMode.value === "lan"
        ? await checkLanAccess(signal)
        : await checkGateAccess(instanceId, signal);
    if (isCurrent()) {
      applyAccessState(result.state, target, {
        mode: remote.accessMode.value === "lan" ? "lan" : "gate",
        label: remote.accessMode.value === "lan" ? remote.lanLabel.value : undefined,
      });
    }
    return result.state;
  } catch (caught) {
    if (!isCurrent()) {
      return "error";
    }
    if (caught instanceof ApiClientError && caught.kind === "http_error") {
      if (caught.code === "grant_revoked") {
        notifyRemoteRevoked("grant_revoked", target);
        syncCurrentEndpointToAndroid("revoked", { instanceId });
        return "revoked";
      }
      if (caught.code === "grant_missing") {
        markUnpaired("grant_missing");
        syncCurrentEndpointToAndroid("unpaired", { instanceId });
        return "unpaired";
      }
      if (caught.code === "instance_offline") {
        markOffline("instance_offline");
        return "offline";
      }
      if (caught.code === "instance_not_found") {
        markOffline("instance_not_found");
        return "not_found";
      }
      if (caught.code === "upstream_timeout") {
        markOffline("upstream_timeout");
        return "offline";
      }
      remote.setErrorCode(caught.code);
      return "error";
    }
    const errorCode =
      caught instanceof ApiClientError && caught.kind === "network_error"
        ? "network_error"
        : "upstream_timeout";
    markOffline(errorCode);
    return "offline";
  }
}
