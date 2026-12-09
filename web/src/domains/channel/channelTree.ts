import type { TreeGuideSegment } from "@/domains/room/memberTree";
import type { Channel } from "@/services/channelApi";

export type ChannelDropPlacement = "before" | "after";

export type ArchivedStatusKind = "loading" | "empty";

export type ChannelTreeChildNode =
  | { key: "archived-status"; kind: "archived-status"; status: ArchivedStatusKind }
  | { key: string; kind: "archived"; channel: Channel }
  | { key: "archived-load-more"; kind: "archived-load-more"; loading: boolean };

export type ChannelTreeNode =
  | { key: string; kind: "default"; channel: Channel }
  | { key: string; kind: "custom"; channel: Channel }
  | { key: "archived-root"; kind: "archived-root"; children: ChannelTreeChildNode[] }
  | ChannelTreeChildNode;

export const ARCHIVED_ROOT_KEY = "archived-root";
export const ARCHIVED_LOAD_MORE_KEY = "archived-load-more";

export function channelNodeKey(channelId: string): string {
  return `channel:${channelId}`;
}

export interface BuildChannelTreeInput {
  defaultChannel?: Channel;
  customChannels: readonly Channel[];
  showArchivedRoot: boolean;
  archivedExpanded: boolean;
  archivedStatus?: ArchivedStatusKind;
  archivedChannels: readonly Channel[];
  hasMoreArchived?: boolean;
  loadingMoreArchived?: boolean;
}

export function buildChannelTree(input: BuildChannelTreeInput): ChannelTreeNode[] {
  const nodes: ChannelTreeNode[] = [];
  if (input.defaultChannel) {
    nodes.push({
      key: channelNodeKey(input.defaultChannel.id),
      kind: "default",
      channel: input.defaultChannel,
    });
  }
  for (const channel of input.customChannels) {
    nodes.push({
      key: channelNodeKey(channel.id),
      kind: "custom",
      channel,
    });
  }
  if (input.showArchivedRoot) {
    const children: ChannelTreeChildNode[] = [];
    if (input.archivedExpanded) {
      if (input.archivedStatus) {
        children.push({
          key: "archived-status",
          kind: "archived-status",
          status: input.archivedStatus,
        });
      }
      for (const channel of input.archivedChannels) {
        children.push({
          key: channelNodeKey(channel.id),
          kind: "archived",
          channel,
        });
      }
      if (input.hasMoreArchived || input.loadingMoreArchived) {
        children.push({
          key: ARCHIVED_LOAD_MORE_KEY,
          kind: "archived-load-more",
          loading: Boolean(input.loadingMoreArchived),
        });
      }
    }
    nodes.push({
      key: ARCHIVED_ROOT_KEY,
      kind: "archived-root",
      children,
    });
  }
  return nodes;
}

export function computeChannelTreeGuides(
  nodes: readonly ChannelTreeNode[],
  expandedKeys: readonly string[],
): Map<string, TreeGuideSegment[]> {
  const expanded = new Set(expandedKeys);
  const result = new Map<string, TreeGuideSegment[]>();

  for (const node of nodes) {
    result.set(node.key, []);
    if (node.kind === "archived-root" && node.children.length > 0 && expanded.has(node.key)) {
      node.children.forEach((child, index) => {
        const isLast = index === node.children.length - 1;
        result.set(child.key, [isLast ? "elbow" : "tee"]);
      });
    }
  }
  return result;
}

export function findChannelTreeNode(
  nodes: readonly ChannelTreeNode[],
  key: string,
): ChannelTreeNode | undefined {
  for (const node of nodes) {
    if (node.key === key) {
      return node;
    }
    if (node.kind === "archived-root") {
      const match = node.children.find((child) => child.key === key);
      if (match) {
        return match;
      }
    }
  }
  return undefined;
}

export function canDragChannelNode(node: ChannelTreeNode, customCount: number): boolean {
  return node.kind === "custom" && customCount > 1;
}

export function canDropChannelNode(
  customChannels: readonly Channel[],
  sourceNode: ChannelTreeNode | undefined,
  targetNode: ChannelTreeNode | undefined,
  placement: ChannelDropPlacement,
): boolean {
  if (!sourceNode || !targetNode || sourceNode.kind !== "custom" || targetNode.kind !== "custom") {
    return false;
  }
  if (sourceNode.key === targetNode.key) {
    return false;
  }
  const sourceIndex = customChannels.findIndex((item) => item.id === sourceNode.channel.id);
  const targetIndex = customChannels.findIndex((item) => item.id === targetNode.channel.id);
  if (sourceIndex === -1 || targetIndex === -1) {
    return false;
  }
  if (
    (placement === "before" && sourceIndex === targetIndex - 1) ||
    (placement === "after" && sourceIndex === targetIndex + 1)
  ) {
    return false;
  }
  return true;
}

export function reorderCustomChannels(
  customChannels: readonly Channel[],
  sourceChannelId: string,
  targetChannelId: string,
  placement: ChannelDropPlacement,
): Channel[] | undefined {
  const sourceIndex = customChannels.findIndex((item) => item.id === sourceChannelId);
  const targetIndex = customChannels.findIndex((item) => item.id === targetChannelId);
  if (sourceIndex === -1 || targetIndex === -1 || sourceIndex === targetIndex) {
    return undefined;
  }
  if (
    (placement === "before" && sourceIndex === targetIndex - 1) ||
    (placement === "after" && sourceIndex === targetIndex + 1)
  ) {
    return undefined;
  }
  const next = [...customChannels];
  const [moved] = next.splice(sourceIndex, 1);
  if (!moved) {
    return undefined;
  }
  const adjustedTarget = next.findIndex((item) => item.id === targetChannelId);
  if (adjustedTarget === -1) {
    return undefined;
  }
  next.splice(placement === "before" ? adjustedTarget : adjustedTarget + 1, 0, moved);
  return next;
}
