import { isValidServerDeviceId } from "@/services/remoteContext";

export type DeviceChannelMode = "lan" | "gate";

export type ParsedDeviceAddress =
  | { ok: true; mode: "lan"; origin: string; url: string }
  | { ok: true; mode: "gate"; origin: string; serverDeviceId: string; url: string }
  | { ok: false; reason: "empty" | "missing_server_device_id" | "invalid" };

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
      params[0][0] === "device" &&
      (cleanPath === "" || cleanPath === "/static" || cleanPath === "/remote/pair")
    ) {
      const serverDeviceId = params[0][1].trim();
      if (isValidServerDeviceId(serverDeviceId)) {
        return {
          ok: true,
          mode: "gate",
          origin: url.origin,
          serverDeviceId,
          url: `${url.origin}/remote/pair?device=${encodeURIComponent(serverDeviceId)}`,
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
    return { ok: false, reason: "missing_server_device_id" };
  }

  return { ok: false, reason: "invalid" };
}
