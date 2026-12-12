import { afterEach, expect, it, vi } from "vitest";
import { apiClient } from "@/services/api";
import {
  checkPeerAccess,
  claimPeerPairing,
  deletePeer,
  listPeerDirectory,
  pollPeerPairing,
  preparePeer,
  renamePeer,
  requestPeerPairing,
} from "@/services/remotePeersApi";
import { desktopPeer } from "../fixtures/desktopPeer";

afterEach(() => vi.restoreAllMocks());

it("accepts draft-to-persisted targetId transition on claimPeerPairing and rejects malformed responses", async () => {
  const persisted = desktopPeer({ targetId: "peer-persisted-1" });
  const post = vi
    .spyOn(apiClient, "post")
    .mockResolvedValueOnce({ data: { status: "claimed", target: persisted } })
    .mockResolvedValueOnce({ data: { status: "pending", target: persisted } })
    .mockResolvedValueOnce({ data: { status: "claimed", target: { targetId: "" } } });

  expect(await claimPeerPairing("draft-123", "request-1")).toEqual(persisted);
  expect(post).toHaveBeenCalledWith(
    "/local/remote-peers/draft-123/pairing/request-1/claim",
    undefined,
    { signal: undefined },
  );
  await expect(claimPeerPairing("draft-123", "request-2")).rejects.toMatchObject({
    kind: "contract_mismatch",
  });
  await expect(claimPeerPairing("draft-123", "request-3")).rejects.toMatchObject({
    kind: "contract_mismatch",
  });
});

it("prepares a remote peer via /local/remote-peers/prepare and validates state", async () => {
  const draft = desktopPeer({ targetId: "draft-99", status: "unpaired", hasGrant: false });
  const authorized = desktopPeer({ targetId: "peer-real-1", status: "authorized" });
  const controller = new AbortController();
  const post = vi
    .spyOn(apiClient, "post")
    .mockResolvedValueOnce({ data: { state: "unpaired", target: draft } })
    .mockResolvedValueOnce({ data: { state: "authorized", target: authorized } })
    .mockResolvedValueOnce({ data: { state: "offline", target: draft } });

  const input = { mode: "lan" as const, baseUrl: draft.baseUrl, label: "Office Mac" };
  expect(await preparePeer(input, controller.signal)).toEqual({ state: "unpaired", target: draft });
  expect(post).toHaveBeenNthCalledWith(1, "/local/remote-peers/prepare", input, {
    signal: controller.signal,
  });
  expect(await preparePeer(input)).toEqual({ state: "authorized", target: authorized });
  await expect(preparePeer(input)).rejects.toMatchObject({ kind: "contract_mismatch" });
});

it("uses loopback management endpoints and projects only public target fields", async () => {
  const view = desktopPeer();
  const target = { ...view, unexpectedPrivateField: "must not reach reactive state" };
  const ticket = {
    requestId: "id/1",
    serverDeviceId: "studio",
    status: "pending",
    confirmCode: "000012",
    expiresAt: "2099-01-01",
  };
  const get = vi
    .spyOn(apiClient, "get")
    .mockResolvedValueOnce({ data: { targets: [target] } })
    .mockResolvedValueOnce({ data: { state: "authorized", target } })
    .mockResolvedValueOnce({ data: ticket });
  const post = vi
    .spyOn(apiClient, "post")
    .mockResolvedValueOnce({ data: { state: "authorized", target } })
    .mockResolvedValueOnce({ data: ticket })
    .mockResolvedValueOnce({ data: { status: "claimed", target } });
  const patch = vi.spyOn(apiClient, "patch").mockResolvedValueOnce({ data: target });
  const remove = vi.spyOn(apiClient, "delete").mockResolvedValueOnce({ status: 204 });
  const base = "/local/remote-peers/peer%20%2F2";
  const id = view.targetId;
  const input = { mode: "lan" as const, baseUrl: view.baseUrl };
  expect(await listPeerDirectory()).toEqual({ targets: [view], localLabel: "" });
  expect(await preparePeer(input)).toEqual({ state: "authorized", target: view });
  expect(await renamePeer(id, view.label)).toEqual(view);
  await deletePeer(id);
  expect(await checkPeerAccess(id)).toEqual({ state: "authorized", target: view });
  expect(await requestPeerPairing(id)).toEqual(ticket);
  expect(await pollPeerPairing(id, ticket.requestId)).toEqual(ticket);
  expect(await claimPeerPairing(id, ticket.requestId)).toEqual(view);
  expect(get.mock.calls.map(([url]) => url)).toEqual([
    "/local/remote-peers",
    `${base}/access`,
    `${base}/pairing/id%2F1`,
  ]);
  expect(post.mock.calls.map(([url]) => url)).toEqual([
    "/local/remote-peers/prepare",
    `${base}/pairing`,
    `${base}/pairing/id%2F1/claim`,
  ]);
  expect(patch).toHaveBeenCalledWith(base, { label: view.label });
  expect(remove).toHaveBeenCalledWith(base);
});

it("reads the local host label from listPeerDirectory and rejects invalid labels", async () => {
  const view = desktopPeer();
  vi.spyOn(apiClient, "get")
    .mockResolvedValueOnce({ data: { targets: [view], localLabel: "  MY-WORKSTATION  " } })
    .mockResolvedValueOnce({ data: { targets: [view] } })
    .mockResolvedValueOnce({ data: { targets: [view], localLabel: 42 } });

  expect(await listPeerDirectory()).toEqual({ targets: [view], localLabel: "MY-WORKSTATION" });
  expect(await listPeerDirectory()).toEqual({ targets: [view], localLabel: "" });
  await expect(listPeerDirectory()).rejects.toMatchObject({ kind: "contract_mismatch" });
});

it("forwards optional scope query param on deletePeer for endpoint and device removal", async () => {
  const remove = vi.spyOn(apiClient, "delete").mockResolvedValue({ status: 204 });
  await deletePeer("peer-1", { scope: "device" });
  await deletePeer("peer-2", { scope: "endpoint" });

  expect(remove).toHaveBeenNthCalledWith(1, "/local/remote-peers/peer-1", {
    params: { scope: "device" },
  });
  expect(remove).toHaveBeenNthCalledWith(2, "/local/remote-peers/peer-2", {
    params: { scope: "endpoint" },
  });
});
