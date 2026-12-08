import { INSTANCE_ID_PATTERN, isValidInstanceId } from "@/services/remoteContext";
import type { RemotePeerTargetView } from "@/services/remotePeersApi";

export type ParsedRemotePeerAddress =
  { mode: "lan"; baseUrl: string } | { mode: "gate"; baseUrl: string; instanceId: string };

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

function isLanHostname(hostname: string): boolean {
  const lower = hostname.toLowerCase().replace(/\.$/, "");
  if (lower === "localhost" || (lower.length > 6 && lower.endsWith(".local"))) {
    return true;
  }
  return isPrivateOrLoopbackIpv4(lower) || isLanIpv6(lower);
}

export function parseRemotePeerAddress(
  mode: RemotePeerTargetView["mode"],
  raw: string,
): ParsedRemotePeerAddress | null {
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
    (url.protocol !== "http:" && url.protocol !== "https:") ||
    !url.hostname ||
    url.origin === "null" ||
    url.username ||
    url.password ||
    url.port === "0"
  ) {
    return null;
  }
  if (mode === "gate") {
    const params = [...url.searchParams.entries()];
    if (
      url.protocol !== "https:" ||
      params.length !== 1 ||
      params[0][0] !== "instance" ||
      !["", "/", "/remote/pair", "/remote/pair/"].includes(url.pathname)
    ) {
      return null;
    }
    const instanceId = params[0][1].trim();
    if (!isValidInstanceId(instanceId)) {
      return null;
    }
    return { mode: "gate", baseUrl: url.origin, instanceId };
  }
  if (trimmed.includes("?") || (url.pathname !== "" && url.pathname !== "/")) {
    return null;
  }
  if (!isLanHostname(url.hostname)) {
    return null;
  }
  return { mode: "lan", baseUrl: url.origin };
}

export function extractGateInstanceId(raw: string): string | undefined {
  const trimmed = raw.trim();
  if (!trimmed) {
    return undefined;
  }
  if (INSTANCE_ID_PATTERN.test(trimmed)) {
    return trimmed;
  }
  if (trimmed.startsWith("?")) {
    const candidate = new URLSearchParams(trimmed).get("instance")?.trim();
    return candidate && isValidInstanceId(candidate) ? candidate : undefined;
  }
  try {
    const url = new URL(trimmed);
    const candidate = url.searchParams.get("instance")?.trim();
    return candidate && isValidInstanceId(candidate) ? candidate : undefined;
  } catch {
    return undefined;
  }
}
