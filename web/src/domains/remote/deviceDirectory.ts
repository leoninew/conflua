import type { GateAccessState } from "@/services/pairingApi";
import { isValidInstanceId } from "@/services/remoteContext";
import type { RemotePeerTargetView } from "@/services/remotePeersApi";

export type DeviceChannelMode = "lan" | "gate";

export type ParsedDeviceAddress =
  | { ok: true; mode: "lan"; origin: string; url: string }
  | { ok: true; mode: "gate"; origin: string; instanceId: string; url: string }
  | { ok: false; reason: "empty" | "missing_instance_id" | "invalid" };

export interface AggregatedPeerDevice {
  id: string;
  instanceId: string;
  label: string;
  endpoints: RemotePeerTargetView[];
  modes: DeviceChannelMode[];
  primaryTarget: RemotePeerTargetView;
  activeEndpoint: RemotePeerTargetView | null;
  isCurrent: boolean;
  status: RemotePeerTargetView["status"];
  addressSummary: string;
}

export interface ChannelProbeCandidate<T extends { mode: DeviceChannelMode }> {
  endpoint: T;
  state: GateAccessState | "error";
}

export interface PreferredPeerProbeOutcome {
  preferred: ChannelProbeCandidate<RemotePeerTargetView> | null;
  results: ChannelProbeCandidate<RemotePeerTargetView>[];
  firstError: unknown;
}

function isPrivateOrLoopbackIpv4(host: string): boolean {
  const parts = host.split(".");
  if (parts.length !== 4 || !parts.every((part) => /^(?:0|[1-9]\d{0,2})$/.test(part))) {
    return false;
  }
  const octets = parts.map(Number);
  if (octets.some((octet) => octet > 255)) {
    return false;
  }
  const [first, second] = octets;
  return (
    first === 127 ||
    first === 10 ||
    (first === 172 && second >= 16 && second <= 31) ||
    (first === 192 && second === 168)
  );
}

function isLanIpv6(hostname: string): boolean {
  if (!hostname.startsWith("[") || !hostname.endsWith("]")) {
    return false;
  }
  const raw = hostname.slice(1, -1).toLowerCase();
  if (raw === "::1" || raw === "0:0:0:0:0:0:0:1") {
    return true;
  }
  const firstSegment = raw.split(":")[0];
  if (/^fe[89ab][0-9a-f]$/.test(firstSegment) || /^f[cd][0-9a-f]{2}$/.test(firstSegment)) {
    return true;
  }
  const mappedPrefix = "::ffff:";
  if (raw.startsWith(mappedPrefix)) {
    const mapped = raw.slice(mappedPrefix.length);
    if (isPrivateOrLoopbackIpv4(mapped)) {
      return true;
    }
    const hexParts = mapped.split(":");
    if (hexParts.length === 2 && hexParts.every((part) => /^[0-9a-f]{1,4}$/.test(part))) {
      const high = Number.parseInt(hexParts[0], 16);
      const low = Number.parseInt(hexParts[1], 16);
      const ipv4 = `${high >> 8}.${high & 0xff}.${low >> 8}.${low & 0xff}`;
      return isPrivateOrLoopbackIpv4(ipv4);
    }
  }
  return false;
}

export function isLanHostname(hostname: string): boolean {
  const lower = hostname.toLowerCase().replace(/\.$/, "");
  if (lower === "localhost" || (lower.length > 6 && lower.endsWith(".local"))) {
    return true;
  }
  return isPrivateOrLoopbackIpv4(lower) || isLanIpv6(lower);
}

function normalizePathname(pathname: string): string {
  return pathname.replace(/\/+$/, "");
}

export function parseDeviceAddress(raw: string): ParsedDeviceAddress {
  const trimmed = raw.trim();
  if (!trimmed) {
    return { ok: false, reason: "empty" };
  }
  if (/[\s#\\]/.test(trimmed) || !trimmed.includes("://")) {
    return { ok: false, reason: "invalid" };
  }
  let url: URL;
  try {
    url = new URL(trimmed);
  } catch {
    return { ok: false, reason: "invalid" };
  }
  if (
    (url.protocol !== "http:" && url.protocol !== "https:") ||
    !url.hostname ||
    url.origin === "null" ||
    url.username ||
    url.password ||
    url.port === "0"
  ) {
    return { ok: false, reason: "invalid" };
  }

  const cleanPath = normalizePathname(url.pathname);
  const params = [...url.searchParams.entries()];
  const hasQuery = trimmed.includes("?");

  if (params.length > 0 || hasQuery) {
    if (
      url.protocol === "https:" &&
      params.length === 1 &&
      params[0][0] === "instance" &&
      (cleanPath === "" || cleanPath === "/static" || cleanPath === "/remote/pair")
    ) {
      const instanceId = params[0][1].trim();
      if (isValidInstanceId(instanceId)) {
        return {
          ok: true,
          mode: "gate",
          origin: url.origin,
          instanceId,
          url: `${url.origin}/remote/pair?instance=${encodeURIComponent(instanceId)}`,
        };
      }
    }
    return { ok: false, reason: "invalid" };
  }

  if ((cleanPath === "" || cleanPath === "/static") && isLanHostname(url.hostname)) {
    return {
      ok: true,
      mode: "lan",
      origin: url.origin,
      url: url.origin,
    };
  }

  if (
    url.protocol === "https:" &&
    (cleanPath === "" || cleanPath === "/static" || cleanPath === "/remote/pair")
  ) {
    return { ok: false, reason: "missing_instance_id" };
  }

  return { ok: false, reason: "invalid" };
}

function endpointSortWeight(mode: DeviceChannelMode): number {
  return mode === "lan" ? 0 : 1;
}

function summarizeStatus(
  endpoints: readonly RemotePeerTargetView[],
  activeEndpoint: RemotePeerTargetView | null,
): RemotePeerTargetView["status"] {
  if (activeEndpoint) {
    return activeEndpoint.status;
  }
  if (endpoints.some((endpoint) => endpoint.status === "authorized")) {
    return "authorized";
  }
  if (endpoints.some((endpoint) => endpoint.status === "revoked")) {
    return "revoked";
  }
  return "unpaired";
}

function resolvePrimaryTarget(
  endpoints: readonly RemotePeerTargetView[],
  activeEndpoint: RemotePeerTargetView | null,
): RemotePeerTargetView {
  if (activeEndpoint) {
    return activeEndpoint;
  }
  return (
    endpoints.find((item) => item.mode === "lan" && item.status === "authorized") ??
    endpoints.find((item) => item.mode === "gate" && item.status === "authorized") ??
    endpoints.find((item) => item.mode === "lan") ??
    endpoints[0]
  );
}

function resolveDeviceLabel(
  endpoints: readonly RemotePeerTargetView[],
  activeEndpoint: RemotePeerTargetView | null,
): string {
  if (activeEndpoint?.label.trim()) {
    return activeEndpoint.label.trim();
  }
  const preferred = endpoints.find((item) => {
    const label = item.label.trim();
    return Boolean(label && label !== item.baseUrl);
  });
  return preferred?.label.trim() || endpoints[0]?.label.trim() || endpoints[0]?.baseUrl || "";
}

function formatEndpointSummary(target: RemotePeerTargetView): string {
  if (target.mode === "gate" && target.instanceId) {
    return `${target.baseUrl} · ${target.instanceId}`;
  }
  return target.baseUrl;
}

export function aggregatePeerDevices(
  targets: readonly RemotePeerTargetView[],
  activePeerId?: string | null,
): AggregatedPeerDevice[] {
  const buckets = new Map<string, RemotePeerTargetView[]>();
  for (const target of targets) {
    const normalizedInstanceId = target.instanceId.trim();
    const key = normalizedInstanceId
      ? `instance:${normalizedInstanceId}`
      : `target:${target.targetId}`;
    const existing = buckets.get(key);
    if (existing) {
      existing.push(target);
    } else {
      buckets.set(key, [target]);
    }
  }

  const devices: AggregatedPeerDevice[] = [];
  for (const [id, group] of buckets.entries()) {
    const endpoints = [...group].sort(
      (left, right) => endpointSortWeight(left.mode) - endpointSortWeight(right.mode),
    );
    const activeEndpoint =
      (activePeerId
        ? endpoints.find((endpoint) => endpoint.targetId === activePeerId)
        : undefined) ?? null;
    const modes: DeviceChannelMode[] = [];
    for (const endpoint of endpoints) {
      if (!modes.includes(endpoint.mode)) {
        modes.push(endpoint.mode);
      }
    }
    const instanceId =
      endpoints.find((endpoint) => endpoint.instanceId.trim())?.instanceId.trim() ?? "";
    devices.push({
      id,
      instanceId,
      label: resolveDeviceLabel(endpoints, activeEndpoint),
      endpoints,
      modes,
      primaryTarget: resolvePrimaryTarget(endpoints, activeEndpoint),
      activeEndpoint,
      isCurrent: Boolean(activeEndpoint),
      status: summarizeStatus(endpoints, activeEndpoint),
      addressSummary: endpoints.map(formatEndpointSummary).join(" / "),
    });
  }
  return devices;
}

export function resolvePreferredChannel<T extends { mode: DeviceChannelMode }>(
  probes: readonly ChannelProbeCandidate<T>[],
): ChannelProbeCandidate<T> | null {
  const isOnlineUnauthorized = (state: GateAccessState | "error") =>
    state === "unpaired" || state === "revoked";

  return (
    probes.find((item) => item.endpoint.mode === "lan" && item.state === "authorized") ??
    probes.find((item) => item.endpoint.mode === "gate" && item.state === "authorized") ??
    probes.find((item) => item.endpoint.mode === "lan" && isOnlineUnauthorized(item.state)) ??
    probes.find((item) => item.endpoint.mode === "gate" && isOnlineUnauthorized(item.state)) ??
    null
  );
}

export async function probePreferredPeerTarget(
  endpoints: readonly RemotePeerTargetView[],
  probe: (
    targetId: string,
    signal?: AbortSignal,
  ) => Promise<{ state: GateAccessState; target: RemotePeerTargetView }>,
  signal?: AbortSignal,
): Promise<PreferredPeerProbeOutcome> {
  const settled = await Promise.allSettled(
    endpoints.map(async (endpoint) => {
      const checked = await probe(endpoint.targetId, signal);
      return {
        endpoint: checked.target,
        state: checked.state,
      } satisfies ChannelProbeCandidate<RemotePeerTargetView>;
    }),
  );

  const results: ChannelProbeCandidate<RemotePeerTargetView>[] = [];
  let firstError: unknown = null;

  settled.forEach((outcome, index) => {
    if (outcome.status === "fulfilled") {
      results.push(outcome.value);
      return;
    }
    if (firstError === null) {
      firstError = outcome.reason;
    }
    results.push({
      endpoint: endpoints[index],
      state: "error",
    });
  });

  return {
    preferred: resolvePreferredChannel(results),
    results,
    firstError,
  };
}
