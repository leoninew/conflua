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

export type PeerProjectRoom = {
  id: string;
  name: string;
  workspacePath: string;
  rawWorkspacePath: string;
  repositoryKey: string | null;
};

export type PeerProjectsLiveStatus = "online" | "offline" | "unauthorized";

export type LocalDeviceProjects = {
  serverDeviceId: string;
  label: string;
  rooms: PeerProjectRoom[];
};

export type RemotePeerProjectsGroup = {
  deviceKey: string;
  serverDeviceId: string;
  label: string;
  liveStatus: PeerProjectsLiveStatus;
  preferredTargetId: string;
  targetIds: string[];
  rooms: PeerProjectRoom[];
  syncedAt: string | null;
};

export type PeerProjectsIndex = {
  localDevice: LocalDeviceProjects;
  peers: RemotePeerProjectsGroup[];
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

function peerProjectRoom(value: unknown): PeerProjectRoom {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return invalid();
  }
  const raw = value as Record<string, unknown>;
  const id = typeof raw.id === "string" ? raw.id.trim() : "";
  const name = typeof raw.name === "string" ? raw.name : null;
  const workspacePath = typeof raw.workspacePath === "string" ? raw.workspacePath : null;
  const rawWorkspacePath =
    raw.rawWorkspacePath === undefined
      ? workspacePath
      : typeof raw.rawWorkspacePath === "string"
        ? raw.rawWorkspacePath
        : null;
  const repositoryKey =
    raw.repositoryKey === undefined || raw.repositoryKey === null
      ? null
      : typeof raw.repositoryKey === "string"
        ? raw.repositoryKey.trim() || null
        : undefined;
  if (
    !id ||
    name === null ||
    workspacePath === null ||
    rawWorkspacePath === null ||
    repositoryKey === undefined
  ) {
    return invalid();
  }
  return {
    id,
    name,
    workspacePath,
    rawWorkspacePath,
    repositoryKey,
  };
}

function peerProjectsGroup(value: unknown): RemotePeerProjectsGroup {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return invalid();
  }
  const raw = value as Record<string, unknown>;
  const deviceKey = typeof raw.deviceKey === "string" ? raw.deviceKey.trim() : "";
  const serverDeviceId = typeof raw.serverDeviceId === "string" ? raw.serverDeviceId.trim() : null;
  const label = typeof raw.label === "string" ? raw.label.trim() : null;
  const liveStatus = raw.liveStatus;
  const preferredTargetId =
    raw.preferredTargetId === undefined || raw.preferredTargetId === null
      ? ""
      : typeof raw.preferredTargetId === "string"
        ? raw.preferredTargetId.trim()
        : null;
  const syncedAt =
    raw.syncedAt === undefined || raw.syncedAt === null
      ? null
      : typeof raw.syncedAt === "string"
        ? raw.syncedAt.trim() || null
        : undefined;
  if (
    !deviceKey ||
    serverDeviceId === null ||
    label === null ||
    (liveStatus !== "online" && liveStatus !== "offline" && liveStatus !== "unauthorized") ||
    preferredTargetId === null ||
    !Array.isArray(raw.targetIds) ||
    !raw.targetIds.every((item) => typeof item === "string" && item.trim().length > 0) ||
    !Array.isArray(raw.rooms) ||
    syncedAt === undefined
  ) {
    return invalid();
  }
  return {
    deviceKey,
    serverDeviceId,
    label,
    liveStatus,
    preferredTargetId,
    targetIds: raw.targetIds.map((item) => item.trim()),
    rooms: raw.rooms.map((room) => peerProjectRoom(room)),
    syncedAt,
  };
}

export async function fetchPeerProjectsIndex(options?: {
  refresh?: boolean;
  signal?: AbortSignal;
}): Promise<PeerProjectsIndex> {
  const { data } = await apiClient.get(`${collection}/projects`, {
    params: { refresh: Boolean(options?.refresh) },
    signal: options?.signal,
  });
  if (
    !data ||
    typeof data !== "object" ||
    Array.isArray(data) ||
    !data.localDevice ||
    typeof data.localDevice !== "object" ||
    Array.isArray(data.localDevice) ||
    !Array.isArray(data.peers)
  ) {
    return invalid();
  }
  const local = data.localDevice as Record<string, unknown>;
  if (
    typeof local.serverDeviceId !== "string" ||
    typeof local.label !== "string" ||
    !Array.isArray(local.rooms)
  ) {
    return invalid();
  }
  return {
    localDevice: {
      serverDeviceId: local.serverDeviceId.trim(),
      label: local.label.trim(),
      rooms: local.rooms.map((room: unknown) => peerProjectRoom(room)),
    },
    peers: data.peers.map((peer: unknown) => peerProjectsGroup(peer)),
  };
}
