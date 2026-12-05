import type { LocationQueryRaw } from "vue-router";

import { checkGateAccess, probeGateAccess } from "@/services/pairingApi";
import {
  INSTANCE_QUERY_PARAM,
  getRemoteSessionGeneration,
  isDesktopNative,
  isRemoteMode,
  isRemotePath,
  isValidInstanceId,
  markAuthorized,
  markOffline,
  markUnpaired,
  notifyRemoteRevoked,
  selectInstance,
  useRemoteContext,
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
  if (!safeRedirect) {
    return { name: "room", query: { [INSTANCE_QUERY_PARAM]: instanceId } };
  }
  const parsed = new URL(safeRedirect, "http://conflua.local");
  const query: LocationQueryRaw = {};
  for (const [key, value] of parsed.searchParams.entries()) {
    query[key] = value;
  }
  query[INSTANCE_QUERY_PARAM] = instanceId;
  return {
    path: parsed.pathname,
    query,
    ...(parsed.hash ? { hash: parsed.hash } : {}),
  };
}

let gateProbePromise: Promise<void> | undefined;

export async function ensureRemoteModeDetected(to: {
  path: string;
  query: Record<string, unknown>;
}): Promise<boolean> {
  if (isDesktopNative()) {
    return false;
  }
  const remote = useRemoteContext();
  if (isRemotePath(to.path) || INSTANCE_QUERY_PARAM in to.query) {
    const rawQuery = Array.isArray(to.query[INSTANCE_QUERY_PARAM])
      ? to.query[INSTANCE_QUERY_PARAM][0]
      : to.query[INSTANCE_QUERY_PARAM];
    remote.enableRemoteMode(isValidInstanceId(rawQuery) ? rawQuery : undefined);
    return true;
  }
  if (remote.remoteMode.value) {
    return true;
  }
  if (remote.gateAvailable.value !== undefined) {
    return remote.gateAvailable.value;
  }
  const probeInstanceId = remote.instanceId.value;
  const probeGeneration = getRemoteSessionGeneration();
  gateProbePromise ??= probeGateAccess(probeInstanceId)
    .then((result) => {
      remote.setGateAvailable(result.available);
      if (
        !result.available ||
        !result.access ||
        getRemoteSessionGeneration() !== probeGeneration ||
        (remote.instanceId.value !== undefined && remote.instanceId.value !== probeInstanceId)
      ) {
        return;
      }
      if (result.access.state === "authorized") {
        markAuthorized(result.access.instanceId);
      } else if (result.access.state === "revoked") {
        selectInstance(result.access.instanceId);
        notifyRemoteRevoked("grant_revoked", {
          instanceId: result.access.instanceId,
          generation: getRemoteSessionGeneration(),
        });
      } else if (result.access.state === "offline") {
        selectInstance(result.access.instanceId);
        markOffline("instance_offline");
      } else {
        selectInstance(result.access.instanceId);
        markUnpaired();
      }
    })
    .finally(() => {
      gateProbePromise = undefined;
    });
  await gateProbePromise;
  return isRemoteMode();
}

export function resetRemoteProbeForTest(): void {
  gateProbePromise = undefined;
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
    const result = await checkGateAccess(instanceId, signal);
    if (!isCurrent()) {
      return result.state;
    }
    if (result.state === "authorized") {
      markAuthorized(result.instanceId);
      return "authorized";
    }
    if (result.state === "revoked") {
      notifyRemoteRevoked("grant_revoked", target);
      return "revoked";
    }
    if (result.state === "offline") {
      markOffline("instance_offline");
      return "offline";
    }
    markUnpaired();
    return "unpaired";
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
