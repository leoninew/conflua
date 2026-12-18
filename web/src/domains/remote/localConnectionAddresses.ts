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
    readonly enabledInterfaces?: readonly string[];
    readonly addresses: readonly {
      readonly host: string;
      readonly label: string;
      readonly url?: string;
      readonly preferred?: boolean;
      readonly enabled?: boolean;
      readonly listening?: boolean;
      readonly isVirtual?: boolean;
      readonly error?: string | null;
    }[];
    readonly pairingUrl: string | null;
  };
  readonly config: {
    readonly enabled: boolean;
    readonly gateUrl: string;
    readonly serverDeviceId: string;
    readonly pairingUrl: string | null;
  };
  readonly gateways?: readonly {
    readonly id: string;
    readonly label: string;
    readonly url: string;
    readonly enabled?: boolean;
    readonly connectionStatus?: RemoteConnectionStatus;
    readonly lastError?: string | null;
    readonly connectedAt?: string | null;
    readonly pairingUrl?: string | null;
  }[];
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

export interface LocalLanEndpointView {
  host: string;
  label: string;
  url: string;
  liveState: LocalChannelLiveState;
  status: LanAccessState["status"];
  error: string | null;
}

export interface LocalGateEndpointView {
  id: string;
  label: string;
  url: string;
  liveState: LocalChannelLiveState;
  status: RemoteConnectionStatus;
  error: string | null;
}

export interface LocalConnectionAddressesView {
  lan: LocalLanAddressView;
  lanItems: LocalLanEndpointView[];
  gate: LocalGateAddressView;
  gateItems: LocalGateEndpointView[];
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

function normalizeLanUrl(value: string | null | undefined): string {
  return value ? value.trim().replace(/\/+$/, "") : "";
}

function resolveLanItems(
  lan: LocalConnectionAddressSnapshot["lan"],
  resolvedLan: LocalLanAddressView,
): LocalLanEndpointView[] {
  if (!lan || !lan.enabled) {
    return [];
  }

  const hasAdapterEnabledFlag = lan.addresses.some((item) => typeof item.enabled === "boolean");
  const selectedHost = lan.selectedHost?.trim() || null;

  if (hasAdapterEnabledFlag) {
    const items: LocalLanEndpointView[] = [];
    for (const item of lan.addresses) {
      if (item.enabled !== true) {
        continue;
      }
      const host = item.host.trim();
      const rawUrl =
        normalizeLanUrl(item.url) ||
        (selectedHost && host === selectedHost ? normalizeLanUrl(lan.pairingUrl) : "");
      if (!rawUrl) {
        continue;
      }
      const error = item.error?.trim() || null;
      const isListening =
        typeof item.listening === "boolean" ? item.listening : lan.status === "listening";
      let liveState: LocalChannelLiveState;
      let status: LanAccessState["status"];
      if (error) {
        liveState = "error";
        status = "error";
      } else if (isListening) {
        liveState = "online";
        status = "listening";
      } else {
        liveState = "offline";
        status = "disabled";
      }
      items.push({
        host,
        label: item.label.trim() || host,
        url: rawUrl,
        liveState,
        status,
        error,
      });
    }
    return items;
  }

  if (!resolvedLan.url) {
    return [];
  }

  const matched = selectedHost
    ? lan.addresses.find((item) => item.host.trim() === selectedHost)
    : undefined;
  const host = selectedHost || matched?.host.trim() || "";
  const label = matched?.label.trim() || host;

  return [
    {
      host,
      label,
      url: resolvedLan.url,
      liveState: resolvedLan.liveState,
      status: resolvedLan.status,
      error: resolvedLan.error,
    },
  ];
}

function resolveGateItems(
  snapshot: LocalConnectionAddressSnapshot | null | undefined,
  resolvedGate: LocalGateAddressView,
): LocalGateEndpointView[] {
  if (!snapshot) {
    return [];
  }

  const gateways = snapshot.gateways ?? [];
  const hasGatewayEnabledFlag = gateways.some((item) => typeof item.enabled === "boolean");
  const normalizedConfigOrigin = snapshot.config.gateUrl
    ? normalizeEndpointOrigin(snapshot.config.gateUrl)
    : "";

  if (hasGatewayEnabledFlag) {
    const items: LocalGateEndpointView[] = [];
    const serverDeviceId = snapshot.config.serverDeviceId.trim();
    const configPairingUrl = snapshot.config.pairingUrl?.trim() || "";
    for (const gw of gateways) {
      if (gw.enabled !== true) {
        continue;
      }
      const normalizedOrigin = gw.url ? normalizeEndpointOrigin(gw.url) : "";
      const directPairingUrl = gw.pairingUrl?.trim() || "";
      const url =
        directPairingUrl ||
        (normalizedOrigin && normalizedOrigin === normalizedConfigOrigin && configPairingUrl
          ? configPairingUrl
          : "") ||
        (normalizedOrigin && serverDeviceId
          ? buildGateAccessUrl(normalizedOrigin, serverDeviceId)
          : "");
      if (!url) {
        continue;
      }
      const status: RemoteConnectionStatus = gw.connectionStatus ?? snapshot.connectionStatus;
      const error = gw.lastError?.trim() || null;
      items.push({
        id: gw.id,
        label: gw.label.trim() || normalizedOrigin || gw.url.trim(),
        url,
        liveState: resolveGateLiveState(status),
        status,
        error,
      });
    }
    return items;
  }

  if (!resolvedGate.url) {
    return [];
  }

  const matched = gateways.find(
    (item) =>
      item.url === snapshot.config.gateUrl ||
      (normalizedConfigOrigin && normalizeEndpointOrigin(item.url) === normalizedConfigOrigin),
  );

  return [
    {
      id: matched?.id ?? (normalizedConfigOrigin || "gate"),
      label: matched?.label.trim() ?? "",
      url: resolvedGate.url,
      liveState: resolvedGate.liveState,
      status: resolvedGate.status,
      error: resolvedGate.error,
    },
  ];
}

export function resolveLocalConnectionAddresses(
  snapshot: LocalConnectionAddressSnapshot | null | undefined,
): LocalConnectionAddressesView {
  const lan = resolveLanAddress(snapshot?.lan);
  const gate = resolveGateAddress(snapshot);
  return {
    lan,
    lanItems: resolveLanItems(snapshot?.lan, lan),
    gate,
    gateItems: resolveGateItems(snapshot, gate),
  };
}
