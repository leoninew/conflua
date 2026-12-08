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

export type ParsedClientHostInput =
  | { kind: "lan"; url: string }
  | { kind: "gate-link"; url: string; origin: string; instanceId: string }
  | { kind: "instance-id"; instanceId: string };

export function parseClientHostInput(raw: string): ParsedClientHostInput | null {
  const trimmed = raw.trim();
  if (!trimmed) {
    return null;
  }
  const lan = parseRemotePeerAddress("lan", trimmed);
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
