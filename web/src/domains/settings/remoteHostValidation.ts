import { extractGateInstanceId, parseRemotePeerAddress } from "@/domains/remote/desktopPeerAddress";

export function normalizeHttpsGateOrigin(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed || /[\s#\\]/.test(trimmed)) {
    return null;
  }
  let url: URL;
  try {
    url = new URL(trimmed);
  } catch {
    return null;
  }
  if (
    url.protocol !== "https:" ||
    !url.hostname ||
    url.origin === "null" ||
    url.username ||
    url.password ||
    url.search ||
    url.hash ||
    url.port === "0" ||
    (url.pathname !== "" && url.pathname !== "/")
  ) {
    return null;
  }
  return url.origin;
}

export function normalizePcGatewayUrl(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed || /[\s#\\]/.test(trimmed)) {
    return null;
  }
  const normalized = trimmed.replace(/\/+$/, "");
  let url: URL;
  try {
    url = new URL(normalized);
  } catch {
    return null;
  }
  if (
    !["http:", "https:"].includes(url.protocol) ||
    !url.hostname ||
    url.origin === "null" ||
    url.username ||
    url.password ||
    url.search ||
    url.hash ||
    url.port === "0"
  ) {
    return null;
  }
  return normalized;
}

export type AndroidGatewayValidationResult =
  | { ok: true; origin: string; isLan: boolean }
  | { ok: false; reason: "empty" | "instance_not_allowed" | "invalid" };

export function normalizeAndroidGatewayOrigin(raw: string): AndroidGatewayValidationResult {
  const trimmed = raw.trim();
  if (!trimmed) {
    return { ok: false, reason: "empty" };
  }
  if (/[\s#\\]/.test(trimmed)) {
    return { ok: false, reason: "invalid" };
  }
  if (!trimmed.includes("://")) {
    if (extractGateInstanceId(trimmed)) {
      return { ok: false, reason: "instance_not_allowed" };
    }
    return { ok: false, reason: "invalid" };
  }
  let url: URL;
  try {
    url = new URL(trimmed);
  } catch {
    return { ok: false, reason: "invalid" };
  }
  if (url.searchParams.has("instance")) {
    return { ok: false, reason: "instance_not_allowed" };
  }
  if (
    !url.hostname ||
    url.origin === "null" ||
    url.username ||
    url.password ||
    url.search ||
    url.hash ||
    url.port === "0"
  ) {
    return { ok: false, reason: "invalid" };
  }
  const cleanPath = url.pathname.replace(/\/+$/, "");
  if (cleanPath !== "" && cleanPath !== "/static") {
    return { ok: false, reason: "invalid" };
  }
  if (url.protocol === "https:") {
    return { ok: true, origin: url.origin, isLan: false };
  }
  if (url.protocol === "http:") {
    const lan = parseRemotePeerAddress("lan", url.origin);
    if (lan && lan.mode === "lan") {
      return { ok: true, origin: lan.baseUrl, isLan: true };
    }
  }
  return { ok: false, reason: "invalid" };
}

export type ParsedClientHostInput =
  | { kind: "lan"; url: string }
  | { kind: "gate-link"; url: string; origin: string; instanceId: string }
  | { kind: "instance-id"; instanceId: string };

export function parseClientHostInput(raw: string): ParsedClientHostInput | null {
  const trimmed = raw.trim();
  if (!trimmed) {
    return null;
  }
  const lanCandidate = trimmed.replace(/\/static\/?$/i, "");
  const lan = parseRemotePeerAddress("lan", lanCandidate);
  if (lan && lan.mode === "lan") {
    return { kind: "lan", url: lan.baseUrl };
  }
  const gate = parseRemotePeerAddress("gate", trimmed);
  if (gate && gate.mode === "gate") {
    return {
      kind: "gate-link",
      url: `${gate.baseUrl}/remote/pair?instance=${encodeURIComponent(gate.instanceId)}`,
      origin: gate.baseUrl,
      instanceId: gate.instanceId,
    };
  }
  const instanceId = extractGateInstanceId(trimmed);
  if (instanceId && !trimmed.includes("://")) {
    return { kind: "instance-id", instanceId };
  }
  return null;
}

export function normalizeGatewayOrigin(raw: string | undefined): string {
  if (!raw) {
    return "";
  }
  const trimmed = raw.trim().replace(/\/+$/, "");
  if (!trimmed) {
    return "";
  }
  try {
    return new URL(trimmed).origin.toLowerCase();
  } catch {
    return trimmed.toLowerCase();
  }
}

export function filterLocalPeersByGateway<T extends { mode: "lan" | "gate"; baseUrl: string }>(
  peers: readonly T[],
  activeGatewayUrl: string | undefined,
  enabled: boolean,
): T[] {
  const activeOrigin = enabled ? normalizeGatewayOrigin(activeGatewayUrl) : "";
  return peers.filter((peer) => {
    if (peer.mode !== "gate") {
      return true;
    }
    return Boolean(activeOrigin) && normalizeGatewayOrigin(peer.baseUrl) === activeOrigin;
  });
}

export function isLanGatewayOrigin(origin: string | undefined): boolean {
  return Boolean(origin && /^http:\/\//i.test(origin.trim()));
}

export function shouldStayOnConnectionsAfterGatewaySwitch(
  origin: string | undefined,
  stayOnConnectionsOnSwitch: boolean,
): boolean {
  if (!stayOnConnectionsOnSwitch) {
    return false;
  }
  return !isLanGatewayOrigin(origin);
}
