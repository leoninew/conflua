import { describe, expect, it } from "vitest";

import {
  ARCHIVED_LOAD_MORE_KEY,
  ARCHIVED_ROOT_KEY,
  buildChannelTree,
  canDragChannelNode,
  canDropChannelNode,
  channelNodeKey,
  computeChannelTreeGuides,
  reorderCustomChannels,
} from "@/domains/channel/channelTree";
import type { Channel } from "@/services/channelApi";

function makeChannel(id: string, name: string, overrides: Partial<Channel> = {}): Channel {
  return {
    id,
    roomId: "room-1",
    name,
    description: "",
    status: "active",
    isDefault: false,
    workingPath: "/repo",
    workspaceKind: "existing",
    archivedAt: null,
    createdAt: "2026-12-01T00:00:00Z",
    ...overrides,
  };
}

describe("channelTree", () => {
  const defaultChannel = makeChannel("ch-default", "默认", { isDefault: true });
  const alpha = makeChannel("ch-a", "alpha");
  const beta = makeChannel("ch-b", "beta");
  const gamma = makeChannel("ch-c", "gamma");
  const archivedA = makeChannel("ch-old-1", "old-1", { status: "archived" });
  const archivedB = makeChannel("ch-old-2", "old-2", { status: "archived" });

  it("builds default, custom, and archived folder tree with load-more node and L-shaped guides", () => {
    const tree = buildChannelTree({
      defaultChannel,
      customChannels: [alpha, beta],
      showArchivedRoot: true,
      archivedExpanded: true,
      archivedChannels: [archivedA, archivedB],
      hasMoreArchived: true,
      loadingMoreArchived: false,
    });
    expect(tree.map((node) => node.key)).toEqual([
      channelNodeKey("ch-default"),
      channelNodeKey("ch-a"),
      channelNodeKey("ch-b"),
      ARCHIVED_ROOT_KEY,
    ]);
    const guides = computeChannelTreeGuides(tree, [ARCHIVED_ROOT_KEY]);
    expect(guides.get(channelNodeKey("ch-default"))).toEqual([]);
    expect(guides.get(channelNodeKey("ch-a"))).toEqual([]);
    expect(guides.get(ARCHIVED_ROOT_KEY)).toEqual([]);
    expect(guides.get(channelNodeKey("ch-old-1"))).toEqual(["tee"]);
    expect(guides.get(channelNodeKey("ch-old-2"))).toEqual(["tee"]);
    expect(guides.get(ARCHIVED_LOAD_MORE_KEY)).toEqual(["elbow"]);
  });

  it("omits load-more node when all archived channels are loaded", () => {
    const tree = buildChannelTree({
      defaultChannel,
      customChannels: [],
      showArchivedRoot: true,
      archivedExpanded: true,
      archivedChannels: [archivedA, archivedB],
      hasMoreArchived: false,
      loadingMoreArchived: false,
    });
    const archivedRoot = tree[1];
    expect(archivedRoot.kind).toBe("archived-root");
    if (archivedRoot.kind === "archived-root") {
      expect(archivedRoot.children.map((node) => node.key)).toEqual([
        channelNodeKey("ch-old-1"),
        channelNodeKey("ch-old-2"),
      ]);
    }
    const guides = computeChannelTreeGuides(tree, [ARCHIVED_ROOT_KEY]);
    expect(guides.get(channelNodeKey("ch-old-1"))).toEqual(["tee"]);
    expect(guides.get(channelNodeKey("ch-old-2"))).toEqual(["elbow"]);
  });

  it("only allows dragging and dropping among custom active channels", () => {
    const tree = buildChannelTree({
      defaultChannel,
      customChannels: [alpha, beta, gamma],
      showArchivedRoot: true,
      archivedExpanded: true,
      archivedChannels: [archivedA],
      hasMoreArchived: true,
    });
    const [defaultNode, alphaNode, betaNode, gammaNode, archivedRoot] = tree;
    const archivedChild =
      archivedRoot.kind === "archived-root" ? archivedRoot.children[0] : undefined;
    const loadMoreChild =
      archivedRoot.kind === "archived-root" ? archivedRoot.children[1] : undefined;

    expect(canDragChannelNode(defaultNode, 3)).toBe(false);
    expect(canDragChannelNode(alphaNode, 3)).toBe(true);
    expect(canDragChannelNode(alphaNode, 1)).toBe(false);
    expect(canDragChannelNode(archivedRoot, 3)).toBe(false);
    expect(archivedChild && canDragChannelNode(archivedChild, 3)).toBe(false);
    expect(loadMoreChild && canDragChannelNode(loadMoreChild, 3)).toBe(false);

    // No-op adjacent drops are rejected.
    expect(canDropChannelNode([alpha, beta, gamma], alphaNode, betaNode, "before")).toBe(false);
    expect(canDropChannelNode([alpha, beta, gamma], betaNode, alphaNode, "after")).toBe(false);
    expect(canDropChannelNode([alpha, beta, gamma], alphaNode, defaultNode, "after")).toBe(false);
    expect(canDropChannelNode([alpha, beta, gamma], alphaNode, archivedRoot, "before")).toBe(false);

    // Valid reorders are allowed.
    expect(canDropChannelNode([alpha, beta, gamma], alphaNode, gammaNode, "after")).toBe(true);
    expect(canDropChannelNode([alpha, beta, gamma], gammaNode, alphaNode, "before")).toBe(true);
  });

  it("reorders custom channels for before and after placements", () => {
    expect(
      reorderCustomChannels([alpha, beta, gamma], "ch-a", "ch-c", "after")?.map((c) => c.id),
    ).toEqual(["ch-b", "ch-c", "ch-a"]);
    expect(
      reorderCustomChannels([alpha, beta, gamma], "ch-c", "ch-a", "before")?.map((c) => c.id),
    ).toEqual(["ch-c", "ch-a", "ch-b"]);
    expect(reorderCustomChannels([alpha, beta, gamma], "ch-a", "ch-b", "before")).toBeUndefined();
  });
});
