import { readonly, ref } from "vue";
import type { LocationQueryRaw } from "vue-router";

import {
  consumeAndroidInitialDeviceSelection,
  isAndroidShell,
  reportAndroidHostLabel,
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

function applyAccessState(state: GateAccessState, target: RemoteRevocationTarget): void {
  switch (state) {
    case "authorized":
      markAuthorized(target.instanceId);
      break;
    case "revoked":
      notifyRemoteRevoked("grant_revoked", target);
      break;
    case "offline":
      markOffline();
      break;
    case "unpaired":
      markUnpaired();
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
    reportAndroidHostLabel(lan.label);
    applyAccessState(lan.state, { instanceId: lan.instanceId });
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
    applyAccessState(state, { instanceId });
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

const MOBILE_SESSION_STARTED_STORAGE_KEY = "conflua:mobile:session-started";
const MOBILE_WEB_SPLASH_SHOWN_KEY = "conflua:mobile:splash-shown";
const MOBILE_VIEWPORT_MEDIA_QUERY = "(max-width: 720px)";

const awaitingInitialDeviceSelection = ref(false);
export const isAwaitingInitialDeviceSelection = readonly(awaitingInitialDeviceSelection);

export function markInitialDeviceSelectionLanding(): void {
  awaitingInitialDeviceSelection.value = true;
}

export function clearInitialDeviceSelectionLanding(): void {
  awaitingInitialDeviceSelection.value = false;
}

export function isMobileViewport(): boolean {
  return (
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia(MOBILE_VIEWPORT_MEDIA_QUERY).matches === true
  );
}

function consumeMobileWebInitialDeviceSelection(): boolean {
  if (typeof window === "undefined") {
    return false;
  }
  try {
    const storage = window.sessionStorage;
    if (!storage) {
      return false;
    }
    const started = storage.getItem(MOBILE_SESSION_STARTED_STORAGE_KEY) === "1";
    storage.setItem(MOBILE_SESSION_STARTED_STORAGE_KEY, "1");
    return !started;
  } catch {
    return false;
  }
}

export function shouldRedirectStartupToDevicePicker(to: {
  name?: unknown;
  query: Record<string, unknown>;
}): boolean {
  if (isDesktopShell()) {
    return false;
  }
  if (isAndroidShell()) {
    if (to.name !== "room" && to.name !== "room-entry" && to.name !== "channel") {
      return false;
    }
    return consumeAndroidInitialDeviceSelection();
  }
  if (!isMobileViewport()) {
    return false;
  }
  const hasExplicitInstance = INSTANCE_QUERY_PARAM in to.query;
  const consumed = consumeMobileWebInitialDeviceSelection();
  return consumed && to.name === "room" && !hasExplicitInstance;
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
    if (!storage || storage.getItem(MOBILE_WEB_SPLASH_SHOWN_KEY) === "1") {
      return false;
    }
    storage.setItem(MOBILE_WEB_SPLASH_SHOWN_KEY, "1");
    return true;
  } catch {
    return false;
  }
}

export function resetRemoteProbeForTest(): void {
  probePromise = undefined;
  awaitingInitialDeviceSelection.value = false;
}

export async function verifyRemoteAccess(
  instanceId: string,
  signal?: AbortSignal,
): Promise<"authorized" | "unpaired" | "revoked" | "offline" | "error"> {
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
      if ("label" in result && typeof result.label === "string") {
        reportAndroidHostLabel(result.label);
      }
      applyAccessState(result.state, target);
    }
    return result.state;
  } catch (caught) {
    if (!isCurrent()) {
      return "error";
    }
    if (caught instanceof ApiClientError && caught.kind === "http_error") {
      if (caught.code === "grant_revoked") {
        notifyRemoteRevoked("grant_revoked", target);
        return "revoked";
      }
      if (caught.code === "grant_missing") {
        markUnpaired("grant_missing");
        return "unpaired";
      }
      if (caught.code === "instance_offline") {
        markOffline("instance_offline");
        return "offline";
      }
      remote.setErrorCode(caught.code);
      markUnpaired(caught.code);
      return "error";
    }
    markOffline("upstream_timeout");
    return "offline";
  }
}
