import type { LocationQuery, LocationQueryRaw } from "vue-router";

const POSITIVE_INT_PATTERN = /^[1-9]\d*$/;

/** Parse a positive integer message sequence from router query `?seq=`. */
export function readSeqQuery(query: LocationQuery): number | undefined {
  const raw = Array.isArray(query.seq) ? query.seq[0] : query.seq;
  if (typeof raw !== "string") {
    return undefined;
  }
  const trimmed = raw.trim();
  if (!POSITIVE_INT_PATTERN.test(trimmed)) {
    return undefined;
  }
  const parsed = Number(trimmed);
  return Number.isSafeInteger(parsed) && parsed > 0 ? parsed : undefined;
}

/** Return a shallow query copy without the `seq` parameter while preserving other keys (e.g. `device`). */
export function stripSeqQuery(query: LocationQuery): LocationQueryRaw {
  const next: LocationQueryRaw = { ...query };
  delete next.seq;
  return next;
}

export interface BuildMessageDeepLinkOptions {
  channelId: string;
  seq: number;
  origin?: string;
  baseUrl?: string;
  serverDeviceId?: string;
  isRemoteGate?: boolean;
}

/** Build a shareable deep link targeting `/channel/:channelId?seq=...` (and `device=` for remote GATE). */
export function buildMessageDeepLink(options: BuildMessageDeepLinkOptions): string {
  const rawBase = (options.baseUrl ?? "/").trim() || "/";
  const baseWithLeading = rawBase.startsWith("/") ? rawBase : `/${rawBase}`;
  const basePrefix = baseWithLeading.endsWith("/") ? baseWithLeading : `${baseWithLeading}/`;

  const params = new URLSearchParams();
  params.set("seq", String(options.seq));
  if (options.isRemoteGate && options.serverDeviceId?.trim()) {
    params.set("device", options.serverDeviceId.trim());
  }

  const relativePath = `${basePrefix}channel/${encodeURIComponent(options.channelId)}?${params.toString()}`;
  const origin = options.origin?.trim();
  if (!origin) {
    return relativePath;
  }
  return `${origin.replace(/\/+$/, "")}${relativePath}`;
}
