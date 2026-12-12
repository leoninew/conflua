import type { RemotePeerTargetView } from "@/services/remotePeersApi";

export function desktopPeer(fields: Partial<RemotePeerTargetView> = {}): RemotePeerTargetView {
  return {
    targetId: "peer /2",
    label: "Studio PC",
    mode: "lan",
    baseUrl: "http://studio.local:8100",
    serverDeviceId: "studio",
    grantId: "grant-1",
    hasGrant: true,
    status: "authorized",
    createdAt: "2026-12-07T00:00:00Z",
    updatedAt: "2026-12-07T00:00:00Z",
    lastUsedAt: null,
    ...fields,
  };
}
