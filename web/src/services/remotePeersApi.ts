import { ApiClientError, apiClient } from "@/services/api";
import { isPairingTicket, type GateAccessState } from "@/services/pairingApi";

export type RemotePeerTargetView = {
  targetId: string;
  label: string;
  mode: "lan" | "gate";
  baseUrl: string;
  serverDeviceId: string;
  grantId: string | null;
  hasGrant: boolean;
  status: Exclude<GateAccessState, "offline">;
  createdAt: string;
  updatedAt: string;
  lastUsedAt: string | null;
};

export type RemotePeerDirectory = {
  targets: RemotePeerTargetView[];
  localLabel: string;
};

type NewPeer = Pick<RemotePeerTargetView, "mode" | "baseUrl"> & {
  label?: string;
  serverDeviceId?: string;
};
const collection = "/local/remote-peers";
const peerPath = (id: string) => `${collection}/${encodeURIComponent(id)}`;
const pairingPath = (id: string, requestId: string) =>
  `${peerPath(id)}/pairing/${encodeURIComponent(requestId)}`;

function invalid(): never {
  throw new ApiClientError("Unexpected remote peer response.", "contract_mismatch");
}

function targetView(value: unknown, expectedId?: string): RemotePeerTargetView {
  if (!value || typeof value !== "object") {
    return invalid();
  }
  const {
    targetId,
    label,
    mode,
    baseUrl,
    serverDeviceId,
    grantId,
    hasGrant,
    status,
    createdAt,
    updatedAt,
    lastUsedAt,
  } = value as Record<string, unknown>;
  if (
    typeof targetId !== "string" ||
    !targetId ||
    (expectedId !== undefined && targetId !== expectedId) ||
    typeof label !== "string" ||
    (mode !== "lan" && mode !== "gate") ||
    typeof baseUrl !== "string" ||
    typeof serverDeviceId !== "string" ||
    (typeof grantId !== "string" && grantId !== null) ||
    typeof hasGrant !== "boolean" ||
    (status !== "authorized" && status !== "unpaired" && status !== "revoked") ||
    typeof createdAt !== "string" ||
    typeof updatedAt !== "string" ||
    (typeof lastUsedAt !== "string" && lastUsedAt !== null)
  ) {
    return invalid();
  }
  return {
    targetId,
    label,
    mode,
    baseUrl,
    serverDeviceId,
    grantId,
    hasGrant,
    status,
    createdAt,
    updatedAt,
    lastUsedAt,
  };
}

export async function listPeerDirectory(signal?: AbortSignal): Promise<RemotePeerDirectory> {
  const { data } = await apiClient.get(collection, { signal });
  if (
    !Array.isArray(data?.targets) ||
    (data.localLabel !== undefined && typeof data.localLabel !== "string")
  ) {
    return invalid();
  }
  return {
    targets: data.targets.map((target: unknown) => targetView(target)),
    localLabel: typeof data.localLabel === "string" ? data.localLabel.trim() : "",
  };
}

export type PreparedPeerResult = {
  state: Exclude<GateAccessState, "offline">;
  target: RemotePeerTargetView;
};

export async function preparePeer(
  fields: NewPeer,
  signal?: AbortSignal,
): Promise<PreparedPeerResult> {
  const { data } = await apiClient.post(`${collection}/prepare`, fields, { signal });
  if (data?.state !== "authorized" && data?.state !== "unpaired" && data?.state !== "revoked") {
    return invalid();
  }
  return { state: data.state, target: targetView(data.target) };
}

export async function renamePeer(id: string, label: string) {
  return targetView((await apiClient.patch(peerPath(id), { label })).data, id);
}

export type DeletePeerScope = "endpoint" | "device";

export async function deletePeer(id: string, options?: { scope?: DeletePeerScope }) {
  if (options?.scope) {
    await apiClient.delete(peerPath(id), { params: { scope: options.scope } });
    return;
  }
  await apiClient.delete(peerPath(id));
}

export async function checkPeerAccess(
  id: string,
  signal?: AbortSignal,
): Promise<{ state: GateAccessState; target: RemotePeerTargetView }> {
  const { data } = await apiClient.get(`${peerPath(id)}/access`, { signal });
  if (!["authorized", "unpaired", "revoked", "offline"].includes(data?.state)) {
    return invalid();
  }
  return { state: data.state, target: targetView(data.target, id) };
}

export async function requestPeerPairing(id: string, signal?: AbortSignal) {
  const { data } = await apiClient.post(`${peerPath(id)}/pairing`, {}, { signal });
  return isPairingTicket(data) ? data : invalid();
}

export async function pollPeerPairing(id: string, requestId: string, signal?: AbortSignal) {
  const { data } = await apiClient.get(pairingPath(id, requestId), { signal });
  return isPairingTicket(data) && data.requestId === requestId ? data : invalid();
}

export async function claimPeerPairing(id: string, requestId: string, signal?: AbortSignal) {
  const { data } = await apiClient.post(`${pairingPath(id, requestId)}/claim`, undefined, {
    signal,
  });
  if (data?.status !== "claimed") {
    return invalid();
  }
  return targetView(data.target);
}
