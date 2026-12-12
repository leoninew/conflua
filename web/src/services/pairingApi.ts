import { ApiClientError, apiClient } from "@/services/api";
import {
  getAndroidDeviceIdentity,
  getAndroidShellInfo,
  signAndroidDeviceAuthChallenge,
  signAndroidDevicePairingProof,
} from "@/services/capacitorShell";
import {
  CLIENT_DEVICE_LABEL_STORAGE_KEY,
  readClientDeviceLabelPreference,
  writeClientDeviceLabelPreference,
} from "@/services/clientPreferences";
import {
  DEVICE_HEADER,
  GATE_ERROR_CODES,
  isValidServerDeviceId,
  useRemoteContext,
} from "@/services/remoteContext";

export type GateAccessState = "authorized" | "unpaired" | "revoked" | "offline";

export type GateAccessResponse = {
  state: GateAccessState;
  serverDeviceId: string;
};

export type PairingStatus = "pending" | "approved" | "rejected" | "expired" | "offline";

type LanAccessResponse = GateAccessResponse & { mode: "lan"; label?: string };

export type PairingTicket = {
  requestId: string;
  serverDeviceId: string;
  confirmCode: string;
  status: PairingStatus;
  expiresAt: string;
};

export type CreatePairingRequest = {
  deviceLabel?: string;
};

export type ClaimPairingResponse = {
  status: "claimed";
  serverDeviceId: string;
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

function assertValidServerDeviceId(serverDeviceId: string): void {
  if (!isValidServerDeviceId(serverDeviceId)) {
    throw new ApiClientError("Conflicting or invalid target device identifier.", "http_error", {
      code: "invalid_device_routing",
      status: 400,
    });
  }
}

export { CLIENT_DEVICE_LABEL_STORAGE_KEY };

export function hasClientDeviceLabelControlCharacters(value: string): boolean {
  for (const character of value) {
    const code = character.charCodeAt(0);
    if (code < 32 || code === 127) {
      return true;
    }
  }
  return false;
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
  return readClientDeviceLabelPreference();
}

export function writeClientDeviceLabel(value: string): string | null {
  return writeClientDeviceLabelPreference(value);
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
    typeof body.serverDeviceId === "string" &&
    body.serverDeviceId.length > 0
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
    typeof body.serverDeviceId === "string" &&
    body.serverDeviceId.length > 0 &&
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
    typeof body.serverDeviceId === "string" &&
    body.serverDeviceId.length > 0 &&
    typeof body.grantId === "string" &&
    body.grantId.length > 0
  );
}

export async function checkGateAccess(
  serverDeviceId: string,
  signal?: AbortSignal,
): Promise<GateAccessResponse> {
  assertValidServerDeviceId(serverDeviceId);
  const { data } = await apiClient.get<unknown>("/gate/access", {
    headers: { [DEVICE_HEADER]: serverDeviceId },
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

function pairingEndpoint(serverDeviceId: string) {
  if (useRemoteContext().accessMode.value === "lan") {
    return { path: "/lan/pairing", headers: undefined };
  }
  assertValidServerDeviceId(serverDeviceId);
  return { path: "/gate/pairing", headers: { [DEVICE_HEADER]: serverDeviceId } };
}

export async function probeGateAccess(
  serverDeviceId?: string,
  signal?: AbortSignal,
): Promise<GateProbeResult> {
  const headers =
    serverDeviceId && isValidServerDeviceId(serverDeviceId)
      ? { [DEVICE_HEADER]: serverDeviceId }
      : undefined;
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

function authBaseEndpoint(serverDeviceId: string): {
  accessMode: "lan" | "gate";
  basePath: string;
  headers: Record<string, string> | undefined;
} | null {
  if (useRemoteContext().accessMode.value === "lan") {
    return { accessMode: "lan", basePath: "/lan/auth", headers: undefined };
  }
  if (!isValidServerDeviceId(serverDeviceId)) {
    return null;
  }
  return {
    accessMode: "gate",
    basePath: "/gate/auth",
    headers: { [DEVICE_HEADER]: serverDeviceId },
  };
}

function parseDeviceAuthChallengeResponse(
  value: unknown,
): { challengeId: string; nonce: string; serverDeviceId: string } | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return null;
  }
  const body = value as Record<string, unknown>;
  const challengeId = typeof body.challengeId === "string" ? body.challengeId.trim() : "";
  const nonce = typeof body.nonce === "string" ? body.nonce.trim() : "";
  const serverDeviceId = typeof body.serverDeviceId === "string" ? body.serverDeviceId.trim() : "";
  if (!challengeId || !nonce || !serverDeviceId) {
    return null;
  }
  return { challengeId, nonce, serverDeviceId };
}

function isDeviceAuthExchangeResponse(value: unknown, expectedServerDeviceId: string): boolean {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return false;
  }
  const body = value as Record<string, unknown>;
  const serverDeviceId = typeof body.serverDeviceId === "string" ? body.serverDeviceId.trim() : "";
  const grantId = typeof body.grantId === "string" ? body.grantId.trim() : "";
  if (body.status !== "authorized" || !serverDeviceId || !grantId) {
    return false;
  }
  if (expectedServerDeviceId && serverDeviceId !== expectedServerDeviceId) {
    return false;
  }
  return true;
}

export async function attemptSilentDeviceAuth(
  serverDeviceId: string,
  signal?: AbortSignal,
): Promise<boolean> {
  const identity = getAndroidDeviceIdentity();
  if (!identity) {
    return false;
  }
  const trimmedServerDeviceId = serverDeviceId.trim();
  const endpoint = authBaseEndpoint(trimmedServerDeviceId);
  if (!endpoint) {
    return false;
  }
  try {
    const { data: challengeData } = await apiClient.post<unknown>(
      `${endpoint.basePath}/challenge`,
      { clientDeviceId: identity.deviceId },
      {
        headers: endpoint.headers,
        signal,
        timeout: 5_000,
      },
    );
    const challenge = parseDeviceAuthChallengeResponse(challengeData);
    if (
      !challenge ||
      (trimmedServerDeviceId && challenge.serverDeviceId !== trimmedServerDeviceId)
    ) {
      return false;
    }
    const signed = signAndroidDeviceAuthChallenge(
      challenge.challengeId,
      challenge.nonce,
      challenge.serverDeviceId,
      endpoint.accessMode,
    );
    if (!signed || signed.deviceId !== identity.deviceId) {
      return false;
    }
    const { data: exchangeData } = await apiClient.post<unknown>(
      `${endpoint.basePath}/exchange`,
      {
        challengeId: challenge.challengeId,
        clientDeviceId: signed.deviceId,
        signature: signed.signature,
      },
      {
        headers: endpoint.headers,
        signal,
        timeout: 5_000,
      },
    );
    return isDeviceAuthExchangeResponse(exchangeData, challenge.serverDeviceId);
  } catch {
    return false;
  }
}

export async function createPairing(
  serverDeviceId: string,
  request: CreatePairingRequest = {},
  signal?: AbortSignal,
): Promise<PairingTicket> {
  const { path, headers } = pairingEndpoint(serverDeviceId);
  const label = request.deviceLabel?.trim() || defaultDeviceLabel();
  const body: Record<string, unknown> = { deviceLabel: label };
  if (getAndroidDeviceIdentity()) {
    const accessMode: "lan" | "gate" =
      useRemoteContext().accessMode.value === "lan" ? "lan" : "gate";
    const issuedAt = new Date().toISOString().replace(/\.\d{3}Z$/, "Z");
    const proof = signAndroidDevicePairingProof(serverDeviceId.trim(), accessMode, issuedAt);
    if (proof) {
      body.clientDeviceId = proof.deviceId;
      body.clientKeyAlgorithm = proof.keyAlgorithm;
      body.clientPublicKey = proof.publicKey;
      body.clientProof = proof.signature;
      body.clientProofIssuedAt = proof.issuedAt;
    }
  }
  const { data } = await apiClient.post<unknown>(path, body, {
    headers,
    signal,
  });
  if (!isPairingTicket(data)) {
    throw new ApiClientError("Invalid pairing creation response.", "contract_mismatch");
  }
  return data;
}

export async function fetchPairingStatus(
  serverDeviceId: string,
  requestId: string,
  signal?: AbortSignal,
): Promise<PairingTicket> {
  const { path, headers } = pairingEndpoint(serverDeviceId);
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
  serverDeviceId: string,
  requestId: string,
  signal?: AbortSignal,
): Promise<ClaimPairingResponse> {
  const { path, headers } = pairingEndpoint(serverDeviceId);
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
