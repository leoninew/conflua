import type { LocationQueryRaw } from "vue-router";

import { normalizeEndpointOrigin } from "@/domains/settings/unifiedDeviceTypes";
import {
  canSyncAndroidDeviceEndpointState,
  getAndroidDeviceIdentity,
  isAndroidShell,
  syncAndroidDeviceEndpointState,
  type AndroidEndpointAuthState,
} from "@/services/capacitorShell";
import {
  attemptSilentDeviceAuth,
  checkGateAccess,
  checkLanAccess,
  probeGateAccess,
  type GateAccessState,
} from "@/services/pairingApi";
import {
  DEVICE_QUERY_PARAM,
  enableLanMode,
  getRemoteSessionGeneration,
  isDesktopShell,
  isRemoteMode,
  isRemotePath,
  isValidServerDeviceId,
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
  serverDeviceId: string,
  redirect?: unknown,
):
  | { name: "room"; query: LocationQueryRaw }
  | { path: string; query: LocationQueryRaw; hash?: string } {
  const safeRedirect = sanitizeRedirectTarget(redirect);
  const isLan = useRemoteContext().accessMode.value === "lan";
  if (!safeRedirect) {
    return { name: "room", query: isLan ? {} : { [DEVICE_QUERY_PARAM]: serverDeviceId } };
  }
  const parsed = new URL(safeRedirect, "http://conflua.local");
  const query: LocationQueryRaw = {};
  for (const [key, value] of parsed.searchParams.entries()) {
    query[key] = value;
  }
  if (isLan) {
    delete query[DEVICE_QUERY_PARAM];
  } else {
    query[DEVICE_QUERY_PARAM] = serverDeviceId;
  }
  return {
    path: parsed.pathname,
    query,
    ...(parsed.hash ? { hash: parsed.hash } : {}),
  };
}

let probePromise: Promise<void> | undefined;
let lastSyncedAndroidEndpointKey: string | undefined;
let silentAuthAttempt: { key: string; promise: Promise<boolean> } | undefined;
let lastFailedSilentAuthKey: string | undefined;

export function syncCurrentEndpointToAndroid(
  authState?: AndroidEndpointAuthState,
  options?: { mode?: "lan" | "gate"; serverDeviceId?: string; label?: string },
): void {
  if (typeof window === "undefined" || isDesktopShell() || !canSyncAndroidDeviceEndpointState()) {
    return;
  }
  const remote = useRemoteContext();
  const mode = options?.mode ?? (remote.accessMode.value === "lan" ? "lan" : "gate");
  const origin = normalizeEndpointOrigin(window.location?.origin ?? "");
  if (!origin) {
    return;
  }
  const serverDeviceId = (options?.serverDeviceId ?? remote.serverDeviceId.value ?? "").trim();
  if (mode === "gate" && !serverDeviceId) {
    return;
  }
  const label = (
    options?.label ??
    (mode === "lan"
      ? (remote.lanLabel.value ?? "")
      : (remote.knownInstances.value.find((item) => item.serverDeviceId === serverDeviceId)
          ?.label ?? ""))
  ).trim();
  const mappedState: AndroidEndpointAuthState =
    authState ??
    (remote.authState.value === "authorized" ||
    remote.authState.value === "unpaired" ||
    remote.authState.value === "revoked"
      ? remote.authState.value
      : "unknown");
  const syncKey = `${mode}|${origin.toLowerCase()}|${serverDeviceId}|${label}|${mappedState}`;
  if (syncKey === lastSyncedAndroidEndpointKey) {
    return;
  }
  const result = syncAndroidDeviceEndpointState(mode, origin, serverDeviceId, label, mappedState);
  if (result.ok) {
    lastSyncedAndroidEndpointKey = syncKey;
  }
}

export function applyAccessState(
  state: GateAccessState,
  target: RemoteRevocationTarget,
  options?: { mode?: "lan" | "gate"; label?: string },
): void {
  switch (state) {
    case "authorized":
      lastFailedSilentAuthKey = undefined;
      markAuthorized(target.serverDeviceId, options?.label);
      syncCurrentEndpointToAndroid("authorized", {
        mode: options?.mode,
        serverDeviceId: target.serverDeviceId,
        label: options?.label,
      });
      break;
    case "revoked":
      notifyRemoteRevoked("grant_revoked", target);
      syncCurrentEndpointToAndroid("revoked", {
        mode: options?.mode,
        serverDeviceId: target.serverDeviceId,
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
        serverDeviceId: target.serverDeviceId,
        label: options?.label,
      });
  }
}

export type GateAccessErrorClassification =
  | { state: "revoked"; errorCode: "grant_revoked" }
  | { state: "unpaired"; errorCode: "grant_missing" }
  | { state: "not_found"; errorCode: "device_not_found" }
  | { state: "offline"; errorCode: "device_offline" | "upstream_timeout" | "network_error" }
  | { state: "error"; errorCode: string | undefined };

export function classifyGateAccessError(caught: unknown): GateAccessErrorClassification {
  if (caught instanceof ApiClientError && caught.kind === "http_error") {
    if (caught.code === "grant_revoked") {
      return { state: "revoked", errorCode: "grant_revoked" };
    }
    if (caught.code === "grant_missing") {
      return { state: "unpaired", errorCode: "grant_missing" };
    }
    if (caught.code === "device_offline") {
      return { state: "offline", errorCode: "device_offline" };
    }
    if (caught.code === "device_not_found") {
      return { state: "not_found", errorCode: "device_not_found" };
    }
    if (caught.code === "upstream_timeout") {
      return { state: "offline", errorCode: "upstream_timeout" };
    }
    return { state: "error", errorCode: caught.code };
  }
  const errorCode =
    caught instanceof ApiClientError && caught.kind === "network_error"
      ? "network_error"
      : "upstream_timeout";
  return { state: "offline", errorCode };
}

const ACCESS_MODE_GATE_GRACE_FOR_LAN_MS = 400;

export type ServerAccessModeHint = "local" | "lan" | "gate";

export function readServerAccessModeHint(): ServerAccessModeHint | undefined {
  if (typeof document === "undefined" || typeof document.querySelector !== "function") {
    return undefined;
  }
  const raw = document
    .querySelector('meta[name="conflua-access-mode"]')
    ?.getAttribute("content")
    ?.trim()
    .toLowerCase();
  if (raw === "local" || raw === "lan" || raw === "gate") {
    return raw;
  }
  return undefined;
}

function applyDetectedLanAccess(
  lan: NonNullable<Awaited<ReturnType<typeof checkLanAccess>>>,
): void {
  enableLanMode(lan.serverDeviceId, lan.label);
  applyAccessState(
    lan.state,
    { serverDeviceId: lan.serverDeviceId },
    { mode: "lan", label: lan.label },
  );
}

function applyDetectedGateAccess(result: Awaited<ReturnType<typeof probeGateAccess>>): void {
  const remote = useRemoteContext();
  remote.setGateAvailable(result.available);
  if (!result.available || !result.access) {
    return;
  }
  const { state, serverDeviceId } = result.access;
  if (remote.serverDeviceId.value && remote.serverDeviceId.value !== serverDeviceId) {
    return;
  }
  if (selectInstance(serverDeviceId)) {
    applyAccessState(state, { serverDeviceId }, { mode: "gate" });
  }
}

async function detectAccessMode(): Promise<void> {
  const remote = useRemoteContext();
  const hint = readServerAccessModeHint();
  if (hint === "local") {
    remote.setGateAvailable(false);
    return;
  }
  if (hint === "lan") {
    const lan = await checkLanAccess().catch(() => undefined);
    if (isDesktopShell() || isRemoteMode()) {
      return;
    }
    if (lan) {
      applyDetectedLanAccess(lan);
    } else {
      remote.setGateAvailable(false);
    }
    return;
  }
  if (hint === "gate") {
    const result = await probeGateAccess(remote.serverDeviceId.value);
    if (isDesktopShell() || isRemoteMode()) {
      return;
    }
    applyDetectedGateAccess(result);
    return;
  }

  const lanController = new AbortController();
  const gateController = new AbortController();

  type LanResult = Awaited<ReturnType<typeof checkLanAccess>> | undefined;
  type GateResult = Awaited<ReturnType<typeof probeGateAccess>>;

  const winner = await new Promise<
    { kind: "lan"; lan: NonNullable<LanResult> } | { kind: "gate"; result: GateResult }
  >((resolve) => {
    let settled = false;
    let lanDone = false;
    let gateResult: GateResult | undefined;
    let graceTimer: ReturnType<typeof setTimeout> | null = null;

    const clearGrace = () => {
      if (graceTimer !== null) {
        clearTimeout(graceTimer);
        graceTimer = null;
      }
    };

    const resolveLan = (lan: NonNullable<LanResult>) => {
      if (settled) {
        return;
      }
      settled = true;
      clearGrace();
      gateController.abort();
      resolve({ kind: "lan", lan });
    };

    const resolveGate = (result: GateResult) => {
      if (settled) {
        return;
      }
      settled = true;
      clearGrace();
      lanController.abort();
      resolve({ kind: "gate", result });
    };

    void probeGateAccess(remote.serverDeviceId.value, gateController.signal).then((result) => {
      gateResult = result;
      if (settled) {
        return;
      }
      if (lanDone) {
        resolveGate(result);
        return;
      }
      if (result.available && graceTimer === null) {
        graceTimer = setTimeout(() => {
          resolveGate(result);
        }, ACCESS_MODE_GATE_GRACE_FOR_LAN_MS);
      }
    });

    void checkLanAccess(lanController.signal)
      .catch(() => undefined)
      .then((lan) => {
        lanDone = true;
        if (settled) {
          return;
        }
        if (lan) {
          resolveLan(lan);
          return;
        }
        if (gateResult !== undefined) {
          resolveGate(gateResult);
        }
      });
  });

  if (isDesktopShell() || isRemoteMode()) {
    return;
  }
  if (winner.kind === "lan") {
    applyDetectedLanAccess(winner.lan);
    return;
  }
  applyDetectedGateAccess(winner.result);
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
  if (to.path.replace(/\/$/, "") === "/remote" || DEVICE_QUERY_PARAM in to.query) {
    const rawQuery = Array.isArray(to.query[DEVICE_QUERY_PARAM])
      ? to.query[DEVICE_QUERY_PARAM][0]
      : to.query[DEVICE_QUERY_PARAM];
    remote.enableRemoteMode(isValidServerDeviceId(rawQuery) ? rawQuery : undefined);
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

const MOBILE_VIEWPORT_MEDIA_QUERY = "(max-width: 720px)";

function isMobileViewport(): boolean {
  return (
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia(MOBILE_VIEWPORT_MEDIA_QUERY).matches === true
  );
}

export function isMobileClient(mobileViewport = isMobileViewport()): boolean {
  return !isDesktopShell() && (isAndroidShell() || mobileViewport);
}

const MOBILE_SPLASH_SKIP_KEY = "skip-splash";

export function markSkipMobileWebColdSplash(): void {
  if (typeof window === "undefined") {
    return;
  }
  try {
    window.sessionStorage?.setItem(mobileSessionCacheKey(MOBILE_SPLASH_SKIP_KEY), "1");
  } catch {
    return;
  }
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
    if (!storage) {
      return false;
    }
    const skipKey = mobileSessionCacheKey(MOBILE_SPLASH_SKIP_KEY);
    if (storage.getItem(skipKey) === "1") {
      storage.removeItem(skipKey);
      return false;
    }
    const splashKey = mobileSessionCacheKey("splash-shown");
    if (storage.getItem(splashKey) === "1") {
      return false;
    }
    storage.setItem(splashKey, "1");
    return true;
  } catch {
    return false;
  }
}

export function clearSilentAuthFailureCache(): void {
  lastFailedSilentAuthKey = undefined;
}

export async function trySilentAndroidDeviceAuth(
  serverDeviceId: string,
  signal?: AbortSignal,
): Promise<boolean> {
  if (typeof window === "undefined" || isDesktopShell()) {
    return false;
  }
  if (!getAndroidDeviceIdentity()) {
    return false;
  }
  const remote = useRemoteContext();
  const mode = remote.accessMode.value === "lan" ? "lan" : "gate";
  const generation = getRemoteSessionGeneration();
  const key = `${mode}|${serverDeviceId}|${generation}`;
  if (lastFailedSilentAuthKey === key) {
    return false;
  }
  if (silentAuthAttempt?.key === key) {
    return silentAuthAttempt.promise;
  }
  const promise = (async () => {
    const ok = await attemptSilentDeviceAuth(serverDeviceId, signal);
    if (
      getRemoteSessionGeneration() !== generation ||
      remote.serverDeviceId.value !== serverDeviceId
    ) {
      return false;
    }
    if (ok) {
      lastFailedSilentAuthKey = undefined;
      const label = mode === "lan" ? remote.lanLabel.value : undefined;
      markAuthorized(serverDeviceId, label);
      syncCurrentEndpointToAndroid("authorized", {
        mode,
        serverDeviceId,
        label,
      });
      return true;
    }
    lastFailedSilentAuthKey = key;
    return false;
  })().finally(() => {
    if (silentAuthAttempt?.key === key) {
      silentAuthAttempt = undefined;
    }
  });
  silentAuthAttempt = { key, promise };
  return promise;
}

export function resetRemoteProbeForTest(): void {
  probePromise = undefined;
  lastSyncedAndroidEndpointKey = undefined;
  silentAuthAttempt = undefined;
  lastFailedSilentAuthKey = undefined;
}

export type RemoteAccessVerificationResult =
  "authorized" | "unpaired" | "revoked" | "offline" | "not_found" | "error";

export async function verifyRemoteAccess(
  serverDeviceId: string,
  signal?: AbortSignal,
): Promise<RemoteAccessVerificationResult> {
  const remote = useRemoteContext();
  const startGeneration = getRemoteSessionGeneration();
  const isCurrent = () =>
    !signal?.aborted &&
    getRemoteSessionGeneration() === startGeneration &&
    remote.serverDeviceId.value === serverDeviceId;
  const target = { serverDeviceId, generation: startGeneration };

  try {
    const result =
      remote.accessMode.value === "lan"
        ? await checkLanAccess(signal)
        : await checkGateAccess(serverDeviceId, signal);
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
    const classified = classifyGateAccessError(caught);
    if (classified.state === "revoked") {
      notifyRemoteRevoked("grant_revoked", target);
      syncCurrentEndpointToAndroid("revoked", { serverDeviceId });
      return "revoked";
    }
    if (classified.state === "unpaired") {
      markUnpaired("grant_missing");
      syncCurrentEndpointToAndroid("unpaired", { serverDeviceId });
      return "unpaired";
    }
    if (classified.state === "not_found") {
      markOffline(classified.errorCode);
      return "not_found";
    }
    if (classified.state === "offline") {
      markOffline(classified.errorCode);
      return "offline";
    }
    remote.setErrorCode(classified.errorCode);
    return "error";
  }
}
