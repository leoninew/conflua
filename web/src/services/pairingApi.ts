import { ApiClientError, apiClient } from "@/services/api";
import { clientCacheKey } from "@/services/cacheKeys";
import { getAndroidShellInfo } from "@/services/capacitorShell";
import {
  GATE_ERROR_CODES,
  INSTANCE_HEADER,
  isValidInstanceId,
  useRemoteContext,
} from "@/services/remoteContext";
import { browserStorage } from "@/services/storage";

export type GateAccessState = "authorized" | "unpaired" | "revoked" | "offline";

export type GateAccessResponse = {
  state: GateAccessState;
  instanceId: string;
};

export type PairingStatus = "pending" | "approved" | "rejected" | "expired" | "offline";

type LanAccessResponse = GateAccessResponse & { mode: "lan"; label?: string };

export type PairingTicket = {
  requestId: string;
  instanceId: string;
  confirmCode: string;
  status: PairingStatus;
  expiresAt: string;
};

export type CreatePairingRequest = {
  deviceLabel?: string;
};

export type ClaimPairingResponse = {
  status: "claimed";
  instanceId: string;
  grantId: string;
};

export type GateProbeResult =
  { available: true; access?: GateAccessResponse; error?: ApiClientError } | { available: false };

const ACCESS_STATES = new Set<GateAccessState>(["authorized", "unpaired", "revoked", "offline"]);
const PAIRING_STATUSES = new Set<PairingStatus>([
  "pending",
  "approved",
  "rejected",
  "expired",
  "offline",
]);

function assertValidInstanceId(instanceId: string): void {
  if (!isValidInstanceId(instanceId)) {
    throw new ApiClientError("Conflicting or invalid target instance identifier.", "http_error", {
      code: "invalid_instance_routing",
      status: 400,
    });
  }
}

export const CLIENT_DEVICE_LABEL_STORAGE_KEY = clientCacheKey("device-label");
const CLIENT_DEVICE_LABEL_MAX_LENGTH = 64;

export function hasClientDeviceLabelControlCharacters(value: string): boolean {
  for (const character of value) {
    const code = character.charCodeAt(0);
    if (code < 32 || code === 127) {
      return true;
    }
  }
  return false;
}

function normalizeClientDeviceLabel(value: string): string {
  return Array.from(value.trim()).slice(0, CLIENT_DEVICE_LABEL_MAX_LENGTH).join("");
}

export function getDefaultSystemDeviceLabel(): string {
  const shellLabel = getAndroidShellInfo()?.deviceLabel?.trim();
  if (shellLabel) {
    return shellLabel;
  }
  if (typeof navigator === "undefined") {
    return "Web Browser";
  }
  const ua = navigator.userAgent || "";
  if (/iPhone|iPad|iPod/i.test(ua)) {
    return /CriOS/i.test(ua) ? "iOS Chrome" : "iPhone Safari";
  }
  if (/Android/i.test(ua)) {
    return /Firefox/i.test(ua) ? "Android Firefox" : "Android Chrome";
  }
  if (/Edg/i.test(ua)) {
    return "Edge Browser";
  }
  if (/Chrome/i.test(ua)) {
    return "Chrome Browser";
  }
  if (/Safari/i.test(ua)) {
    return "Safari Browser";
  }
  if (/Firefox/i.test(ua)) {
    return "Firefox Browser";
  }
  return "Web Browser";
}

export function readClientDeviceLabel(): string | null {
  try {
    const storage = browserStorage();
    if (!storage) {
      return null;
    }
    const raw = storage.getItem(CLIENT_DEVICE_LABEL_STORAGE_KEY);
    if (!raw) {
      return null;
    }
    const normalized = normalizeClientDeviceLabel(raw);
    return normalized || null;
  } catch {
    return null;
  }
}

export function writeClientDeviceLabel(value: string): string | null {
  const normalized = normalizeClientDeviceLabel(value);
  try {
    const storage = browserStorage();
    if (!storage) {
      return normalized || null;
    }
    if (!normalized) {
      storage.removeItem(CLIENT_DEVICE_LABEL_STORAGE_KEY);
      return null;
    }
    storage.setItem(CLIENT_DEVICE_LABEL_STORAGE_KEY, normalized);
    return normalized;
  } catch {
    return normalized || null;
  }
}

export function defaultDeviceLabel(): string {
  return readClientDeviceLabel() ?? getDefaultSystemDeviceLabel();
}

function isGateAccessResponse(value: unknown): value is GateAccessResponse {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return false;
  }
  const body = value as Record<string, unknown>;
  return (
    typeof body.state === "string" &&
    ACCESS_STATES.has(body.state as GateAccessState) &&
    typeof body.instanceId === "string" &&
    body.instanceId.length > 0
  );
}

export function isPairingTicket(value: unknown): value is PairingTicket {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return false;
  }
  const body = value as Record<string, unknown>;
  return (
    typeof body.requestId === "string" &&
    body.requestId.length > 0 &&
    typeof body.instanceId === "string" &&
    body.instanceId.length > 0 &&
    typeof body.confirmCode === "string" &&
    /^\d{6}$/.test(body.confirmCode) &&
    typeof body.status === "string" &&
    PAIRING_STATUSES.has(body.status as PairingStatus) &&
    typeof body.expiresAt === "string" &&
    Number.isFinite(Date.parse(body.expiresAt))
  );
}

function isClaimPairingResponse(value: unknown): value is ClaimPairingResponse {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return false;
  }
  const body = value as Record<string, unknown>;
  return (
    body.status === "claimed" &&
    typeof body.instanceId === "string" &&
    body.instanceId.length > 0 &&
    typeof body.grantId === "string" &&
    body.grantId.length > 0
  );
}

export async function checkGateAccess(
  instanceId: string,
  signal?: AbortSignal,
): Promise<GateAccessResponse> {
  assertValidInstanceId(instanceId);
  const { data } = await apiClient.get<unknown>("/gate/access", {
    headers: { [INSTANCE_HEADER]: instanceId },
    signal,
  });
  if (!isGateAccessResponse(data)) {
    throw new ApiClientError("Invalid gate access response.", "contract_mismatch");
  }
  return data;
}

export async function checkLanAccess(signal?: AbortSignal): Promise<LanAccessResponse> {
  const { data } = await apiClient.get<unknown>("/lan/access", { signal, timeout: 5_000 });
  if (
    !isGateAccessResponse(data) ||
    !("mode" in data) ||
    data.mode !== "lan" ||
    data.state === "offline" ||
    ("label" in data && typeof data.label !== "string")
  ) {
    throw new ApiClientError("Invalid LAN access response.", "contract_mismatch");
  }
  return data as LanAccessResponse;
}

function pairingEndpoint(instanceId: string) {
  if (useRemoteContext().accessMode.value === "lan") {
    return { path: "/lan/pairing", headers: undefined };
  }
  assertValidInstanceId(instanceId);
  return { path: "/gate/pairing", headers: { [INSTANCE_HEADER]: instanceId } };
}

export async function probeGateAccess(
  instanceId?: string,
  signal?: AbortSignal,
): Promise<GateProbeResult> {
  const headers =
    instanceId && isValidInstanceId(instanceId) ? { [INSTANCE_HEADER]: instanceId } : undefined;
  try {
    const { data } = await apiClient.get<unknown>("/gate/access", {
      headers,
      signal,
      timeout: 5_000,
    });
    if (isGateAccessResponse(data)) {
      return { available: true, access: data };
    }
    return { available: false };
  } catch (caught) {
    if (
      caught instanceof ApiClientError &&
      caught.kind === "http_error" &&
      caught.code &&
      GATE_ERROR_CODES.has(caught.code)
    ) {
      return { available: true, error: caught };
    }
    return { available: false };
  }
}

export async function createPairing(
  instanceId: string,
  request: CreatePairingRequest = {},
  signal?: AbortSignal,
): Promise<PairingTicket> {
  const { path, headers } = pairingEndpoint(instanceId);
  const label = request.deviceLabel?.trim() || defaultDeviceLabel();
  const { data } = await apiClient.post<unknown>(
    path,
    { deviceLabel: label },
    {
      headers,
      signal,
    },
  );
  if (!isPairingTicket(data)) {
    throw new ApiClientError("Invalid pairing creation response.", "contract_mismatch");
  }
  return data;
}

export async function fetchPairingStatus(
  instanceId: string,
  requestId: string,
  signal?: AbortSignal,
): Promise<PairingTicket> {
  const { path, headers } = pairingEndpoint(instanceId);
  const { data } = await apiClient.get<unknown>(`${path}/${encodeURIComponent(requestId)}`, {
    headers,
    signal,
  });
  if (!isPairingTicket(data)) {
    throw new ApiClientError("Invalid pairing status response.", "contract_mismatch");
  }
  return data;
}

export async function claimPairing(
  instanceId: string,
  requestId: string,
  signal?: AbortSignal,
): Promise<ClaimPairingResponse> {
  const { path, headers } = pairingEndpoint(instanceId);
  const { data } = await apiClient.post<unknown>(
    `${path}/${encodeURIComponent(requestId)}/claim`,
    undefined,
    {
      headers,
      signal,
    },
  );
  if (!isClaimPairingResponse(data)) {
    throw new ApiClientError("Invalid pairing claim response.", "contract_mismatch");
  }
  return data;
}
