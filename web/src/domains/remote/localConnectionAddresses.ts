import { normalizeEndpointOrigin } from "@/domains/remote/deviceIdentityPolicy";
import type { LanAccessState, RemoteConnectionStatus } from "@/services/remoteAccessBridge";

export type LocalChannelLiveState = "online" | "connecting" | "offline" | "error";
export type LocalLanUnavailableReason = "disabled" | "no_adapter" | "not_listening" | "error";
export type LocalGateUnavailableReason = "disabled" | "unconfigured";

export interface LocalConnectionAddressSnapshot {
  readonly lan?: {
    readonly enabled: boolean;
    readonly status: LanAccessState["status"];
    readonly lastError: string | null;
    readonly selectedHost: string | null;
    readonly addresses: readonly {
      readonly host: string;
      readonly label: string;
    }[];
    readonly pairingUrl: string | null;
  };
  readonly config: {
    readonly enabled: boolean;
    readonly gateUrl: string;
    readonly serverDeviceId: string;
    readonly pairingUrl: string | null;
  };
  readonly connectionStatus: RemoteConnectionStatus;
  readonly lastError: string | null;
}

export interface LocalLanAddressView {
  status: LanAccessState["status"];
  liveState: LocalChannelLiveState;
  url: string | null;
  error: string | null;
  unavailableReason: LocalLanUnavailableReason | null;
}

export interface LocalGateAddressView {
  status: RemoteConnectionStatus;
  liveState: LocalChannelLiveState;
  url: string | null;
  error: string | null;
  unavailableReason: LocalGateUnavailableReason | null;
}

export interface LocalConnectionAddressesView {
  lan: LocalLanAddressView;
  gate: LocalGateAddressView;
}

function resolveLanAddress(lan: LocalConnectionAddressSnapshot["lan"]): LocalLanAddressView {
  if (!lan) {
    return {
      status: "disabled",
      liveState: "offline",
      url: null,
      error: null,
      unavailableReason: "disabled",
    };
  }

  const error = lan.lastError?.trim() || null;
  const selectedHost = lan.selectedHost?.trim() || null;
  const rawUrl =
    lan.enabled && selectedHost && lan.pairingUrl ? lan.pairingUrl.trim().replace(/\/+$/, "") : "";
  const url = rawUrl || null;

  let unavailableReason: LocalLanUnavailableReason | null = null;
  if (!url) {
    if (!lan.enabled) {
      unavailableReason = "disabled";
    } else if (lan.status === "error") {
      unavailableReason = "error";
    } else if (!selectedHost || lan.addresses.length === 0) {
      unavailableReason = "no_adapter";
    } else {
      unavailableReason = "not_listening";
    }
  }

  let liveState: LocalChannelLiveState;
  if (lan.status === "error") {
    liveState = "error";
  } else if (lan.enabled && lan.status === "listening" && url) {
    liveState = "online";
  } else {
    liveState = "offline";
  }

  return {
    status: lan.status,
    liveState,
    url,
    error,
    unavailableReason,
  };
}

function buildGateAccessUrl(origin: string, serverDeviceId: string): string {
  return `${origin}/remote/pair?device=${encodeURIComponent(serverDeviceId)}`;
}

function resolveGateLiveState(status: RemoteConnectionStatus): LocalChannelLiveState {
  if (status === "connected") {
    return "online";
  }
  if (status === "connecting") {
    return "connecting";
  }
  if (status === "error" || status === "auth_error") {
    return "error";
  }
  return "offline";
}

function resolveGateAddress(
  snapshot: LocalConnectionAddressSnapshot | null | undefined,
): LocalGateAddressView {
  if (!snapshot) {
    return {
      status: "disabled",
      liveState: "offline",
      url: null,
      error: null,
      unavailableReason: "disabled",
    };
  }

  const { config, connectionStatus } = snapshot;
  const error = snapshot.lastError?.trim() || null;
  const normalizedGateOrigin = config.gateUrl ? normalizeEndpointOrigin(config.gateUrl) : "";

  let url: string | null = null;
  if (config.enabled) {
    const direct = config.pairingUrl?.trim();
    const serverDeviceId = config.serverDeviceId.trim();
    if (direct) {
      url = direct;
    } else if (normalizedGateOrigin && serverDeviceId) {
      url = buildGateAccessUrl(normalizedGateOrigin, serverDeviceId);
    }
  }

  const unavailableReason: LocalGateUnavailableReason | null = url
    ? null
    : config.enabled
      ? "unconfigured"
      : "disabled";

  return {
    status: connectionStatus,
    liveState: resolveGateLiveState(connectionStatus),
    url,
    error,
    unavailableReason,
  };
}

export function resolveLocalConnectionAddresses(
  snapshot: LocalConnectionAddressSnapshot | null | undefined,
): LocalConnectionAddressesView {
  return {
    lan: resolveLanAddress(snapshot?.lan),
    gate: resolveGateAddress(snapshot),
  };
}
