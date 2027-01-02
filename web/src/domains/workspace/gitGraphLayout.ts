export const GIT_GRAPH_PALETTE_SIZE = 10;
export const GIT_GRAPH_UNCOMMITTED_SHA = "__uncommitted__";
export const GIT_GRAPH_STASH_PREFIX = "__stash__";

export type GitGraphLayoutCommitInput = {
  sha: string;
  parents: readonly string[];
  isHead?: boolean;
};

export type GitGraphRail = {
  lane: number;
  colorIndex: number;
};

export type GitGraphCurve = {
  fromLane: number;
  toLane: number;
  colorIndex: number;
};

export type GitGraphEdgeKind = "first-parent" | "merge-parent";

export type GitGraphEdge = {
  parentSha: string;
  parentIndex: number;
  fromLane: number;
  toLane: number;
  colorIndex: number;
  kind: GitGraphEdgeKind;
  dashed?: boolean;
};

export type GitGraphRowLayout = {
  sha: string;
  rowIndex: number;
  lane: number;
  colorIndex: number;
  isHead: boolean;
  isMerge: boolean;
  isRoot: boolean;
  isUncommitted?: boolean;
  isStash?: boolean;
  laneCount: number;
  maxLanes: number;
  passThroughRails: GitGraphRail[];
  incomingCurves: GitGraphCurve[];
  outgoingEdges: GitGraphEdge[];
};

export type UncommittedGraphRowOptions = {
  headSha?: string | null;
  hasHead?: boolean;
};

export type StashGraphRowOptions = {
  sha?: string;
  parentSha?: string;
  passThroughRails?: readonly GitGraphRail[];
  rowIndex?: number;
};

export type GitGraphLayoutResult = {
  rows: GitGraphRowLayout[];
  maxLanes: number;
};

export type GitGraphGeometry = {
  laneWidth: number;
  rowHeight: number;
  paddingX: number;
  nodeRadius: number;
  headNodeRadius: number;
  mergeNodeRadius: number;
  strokeWidth: number;
};

export const GIT_GRAPH_DEFAULT_GEOMETRY: Readonly<GitGraphGeometry> = {
  laneWidth: 16,
  rowHeight: 28,
  paddingX: 12,
  nodeRadius: 4,
  headNodeRadius: 4.5,
  mergeNodeRadius: 5,
  strokeWidth: 2,
};

type ActiveLane = {
  expectedSha: string;
  colorIndex: number;
};

export type GitGraphLayoutState = {
  activeLanes: Array<ActiveLane | null>;
  nextColorIndex: number;
  processedCount: number;
  maxLanes: number;
};

export function createGitGraphLayoutState(): GitGraphLayoutState {
  return {
    activeLanes: [],
    nextColorIndex: 0,
    processedCount: 0,
    maxLanes: 0,
  };
}

function findFirstFreeLane(lanes: ReadonlyArray<ActiveLane | null>): number {
  for (let index = 0; index < lanes.length; index += 1) {
    if (lanes[index] === null) {
      return index;
    }
  }
  return lanes.length;
}

function findLaneForSha(lanes: ReadonlyArray<ActiveLane | null>, sha: string): number {
  for (let index = 0; index < lanes.length; index += 1) {
    if (lanes[index]?.expectedSha === sha) {
      return index;
    }
  }
  return -1;
}

function allocateColorIndex(
  state: GitGraphLayoutState,
  occupiedLanes: ReadonlyArray<ActiveLane | null>,
): number {
  const usedColors = new Set<number>();
  for (const lane of occupiedLanes) {
    if (lane !== null) {
      usedColors.add(lane.colorIndex);
    }
  }
  const start = state.nextColorIndex % GIT_GRAPH_PALETTE_SIZE;
  for (let offset = 0; offset < GIT_GRAPH_PALETTE_SIZE; offset += 1) {
    const candidate = (start + offset) % GIT_GRAPH_PALETTE_SIZE;
    if (!usedColors.has(candidate)) {
      state.nextColorIndex = (candidate + 1) % GIT_GRAPH_PALETTE_SIZE;
      return candidate;
    }
  }
  state.nextColorIndex = (start + 1) % GIT_GRAPH_PALETTE_SIZE;
  return start;
}

function uniqueParents(parents: readonly string[]): string[] {
  const seen = new Set<string>();
  const result: string[] = [];
  for (const raw of parents) {
    if (!raw || seen.has(raw)) {
      continue;
    }
    seen.add(raw);
    result.push(raw);
  }
  return result;
}

function trimTrailingNulls(lanes: Array<ActiveLane | null>): void {
  while (lanes.length > 0 && lanes[lanes.length - 1] === null) {
    lanes.pop();
  }
}

export function appendGitGraphLayout(
  state: GitGraphLayoutState,
  commits: readonly GitGraphLayoutCommitInput[],
): GitGraphLayoutResult {
  if (commits.length === 0) {
    return { rows: [], maxLanes: state.maxLanes };
  }

  const rows: GitGraphRowLayout[] = [];

  for (const commit of commits) {
    const enteringLanes = state.activeLanes;
    const nextLanes: Array<ActiveLane | null> = new Array(enteringLanes.length).fill(null);
    const matchingSlots: number[] = [];
    const passThroughRails: GitGraphRail[] = [];

    for (let laneIndex = 0; laneIndex < enteringLanes.length; laneIndex += 1) {
      const slot = enteringLanes[laneIndex];
      if (!slot) {
        continue;
      }
      if (slot.expectedSha === commit.sha) {
        matchingSlots.push(laneIndex);
      } else {
        passThroughRails.push({ lane: laneIndex, colorIndex: slot.colorIndex });
        nextLanes[laneIndex] = slot;
      }
    }

    const incomingCurves: GitGraphCurve[] = [];
    let nodeLane: number;
    let nodeColorIndex: number;

    if (matchingSlots.length > 0) {
      nodeLane = matchingSlots[0]!;
      nodeColorIndex = enteringLanes[nodeLane]!.colorIndex;
      for (const fromLane of matchingSlots) {
        incomingCurves.push({
          fromLane,
          toLane: nodeLane,
          colorIndex: enteringLanes[fromLane]!.colorIndex,
        });
      }
    } else {
      nodeLane = findFirstFreeLane(nextLanes);
      nodeColorIndex = allocateColorIndex(state, nextLanes);
    }

    const parents = uniqueParents(commit.parents);
    const outgoingEdges: GitGraphEdge[] = [];

    for (let parentIndex = 0; parentIndex < parents.length; parentIndex += 1) {
      const parentSha = parents[parentIndex]!;
      const kind: GitGraphEdgeKind = parentIndex === 0 ? "first-parent" : "merge-parent";
      const existingLane = findLaneForSha(nextLanes, parentSha);

      if (existingLane >= 0) {
        outgoingEdges.push({
          parentSha,
          parentIndex,
          fromLane: nodeLane,
          toLane: existingLane,
          colorIndex: parentIndex === 0 ? nodeColorIndex : nextLanes[existingLane]!.colorIndex,
          kind,
        });
        continue;
      }

      if (parentIndex === 0 && (nextLanes[nodeLane] === null || nodeLane >= nextLanes.length)) {
        nextLanes[nodeLane] = { expectedSha: parentSha, colorIndex: nodeColorIndex };
        outgoingEdges.push({
          parentSha,
          parentIndex,
          fromLane: nodeLane,
          toLane: nodeLane,
          colorIndex: nodeColorIndex,
          kind,
        });
        continue;
      }

      const targetLane = findFirstFreeLane(nextLanes);
      const edgeColorIndex = allocateColorIndex(state, nextLanes);
      nextLanes[targetLane] = { expectedSha: parentSha, colorIndex: edgeColorIndex };
      outgoingEdges.push({
        parentSha,
        parentIndex,
        fromLane: nodeLane,
        toLane: targetLane,
        colorIndex: edgeColorIndex,
        kind,
      });
    }

    let laneCount = Math.max(nodeLane + 1, enteringLanes.length, nextLanes.length, 1);
    for (const curve of incomingCurves) {
      laneCount = Math.max(laneCount, curve.fromLane + 1, curve.toLane + 1);
    }
    for (const edge of outgoingEdges) {
      laneCount = Math.max(laneCount, edge.fromLane + 1, edge.toLane + 1);
    }

    trimTrailingNulls(nextLanes);
    state.activeLanes = nextLanes;
    state.maxLanes = Math.max(state.maxLanes, laneCount);

    const rowIndex = state.processedCount;
    state.processedCount += 1;

    rows.push({
      sha: commit.sha,
      rowIndex,
      lane: nodeLane,
      colorIndex: nodeColorIndex,
      isHead: Boolean(commit.isHead),
      isMerge: parents.length > 1,
      isRoot: parents.length === 0,
      laneCount,
      maxLanes: state.maxLanes,
      passThroughRails,
      incomingCurves,
      outgoingEdges,
    });
  }

  return { rows, maxLanes: state.maxLanes };
}

export function computeGitGraphLayout(
  commits: readonly GitGraphLayoutCommitInput[],
): GitGraphLayoutResult {
  return appendGitGraphLayout(createGitGraphLayoutState(), commits);
}

export function buildUncommittedGraphRowLayout(
  headLane: number,
  headColorIndex: number,
  maxLanes: number,
  options: UncommittedGraphRowOptions = {},
): GitGraphRowLayout {
  const safeHeadLane = Number.isInteger(headLane) && headLane >= 0 ? headLane : 0;
  const safeColorIndex = Number.isInteger(headColorIndex)
    ? ((headColorIndex % GIT_GRAPH_PALETTE_SIZE) + GIT_GRAPH_PALETTE_SIZE) % GIT_GRAPH_PALETTE_SIZE
    : 0;
  const safeLaneCount = Math.max(safeHeadLane + 1, 1);
  const safeMaxLanes = Math.max(
    Number.isInteger(maxLanes) && maxLanes > 0 ? maxLanes : 1,
    safeLaneCount,
  );
  const hasHead = options.hasHead ?? true;
  const outgoingEdges: GitGraphEdge[] = hasHead
    ? [
        {
          parentSha: options.headSha?.trim() || "HEAD",
          parentIndex: 0,
          fromLane: safeHeadLane,
          toLane: safeHeadLane,
          colorIndex: safeColorIndex,
          kind: "first-parent",
          dashed: true,
        },
      ]
    : [];

  return {
    sha: GIT_GRAPH_UNCOMMITTED_SHA,
    rowIndex: -1,
    lane: safeHeadLane,
    colorIndex: safeColorIndex,
    isHead: false,
    isMerge: false,
    isRoot: !hasHead,
    isUncommitted: true,
    laneCount: safeLaneCount,
    maxLanes: safeMaxLanes,
    passThroughRails: [],
    incomingCurves: [],
    outgoingEdges,
  };
}

export function collectIncomingRailsForRow(
  row: Pick<GitGraphRowLayout, "passThroughRails" | "incomingCurves">,
): GitGraphRail[] {
  const seenLanes = new Set<number>();
  const rails: GitGraphRail[] = [];
  for (const rail of row.passThroughRails) {
    if (!Number.isInteger(rail.lane) || rail.lane < 0 || seenLanes.has(rail.lane)) {
      continue;
    }
    seenLanes.add(rail.lane);
    rails.push({ lane: rail.lane, colorIndex: rail.colorIndex });
  }
  for (const curve of row.incomingCurves) {
    if (!Number.isInteger(curve.fromLane) || curve.fromLane < 0 || seenLanes.has(curve.fromLane)) {
      continue;
    }
    seenLanes.add(curve.fromLane);
    rails.push({ lane: curve.fromLane, colorIndex: curve.colorIndex });
  }
  return rails;
}

export function buildStashGraphRowLayout(
  parentLane: number,
  parentColorIndex: number,
  maxLanes: number,
  options: StashGraphRowOptions = {},
): GitGraphRowLayout {
  const safeParentLane = Number.isInteger(parentLane) && parentLane >= 0 ? parentLane : 0;
  const safeColorIndex = Number.isInteger(parentColorIndex)
    ? ((parentColorIndex % GIT_GRAPH_PALETTE_SIZE) + GIT_GRAPH_PALETTE_SIZE) %
      GIT_GRAPH_PALETTE_SIZE
    : 0;

  const occupied = new Set<number>();
  const passThroughRails: GitGraphRail[] = [];
  let maxRailLane = -1;

  for (const rail of options.passThroughRails ?? []) {
    if (!Number.isInteger(rail.lane) || rail.lane < 0 || occupied.has(rail.lane)) {
      continue;
    }
    occupied.add(rail.lane);
    maxRailLane = Math.max(maxRailLane, rail.lane);
    passThroughRails.push({
      lane: rail.lane,
      colorIndex:
        ((rail.colorIndex % GIT_GRAPH_PALETTE_SIZE) + GIT_GRAPH_PALETTE_SIZE) %
        GIT_GRAPH_PALETTE_SIZE,
    });
  }

  let stashLane = safeParentLane;
  if (occupied.has(safeParentLane)) {
    let candidate = 0;
    while (occupied.has(candidate)) {
      candidate += 1;
    }
    stashLane = candidate;
  }

  const laneCount = Math.max(stashLane + 1, safeParentLane + 1, maxRailLane + 1, 1);
  const safeMaxLanes = Math.max(
    Number.isInteger(maxLanes) && maxLanes > 0 ? maxLanes : 1,
    laneCount,
  );

  return {
    sha: options.sha?.trim() || GIT_GRAPH_STASH_PREFIX,
    rowIndex: options.rowIndex ?? -1,
    lane: stashLane,
    colorIndex: safeColorIndex,
    isHead: false,
    isMerge: false,
    isRoot: false,
    isStash: true,
    laneCount,
    maxLanes: safeMaxLanes,
    passThroughRails,
    incomingCurves: [],
    outgoingEdges: [
      {
        parentSha: options.parentSha?.trim() || "HEAD",
        parentIndex: 0,
        fromLane: stashLane,
        toLane: safeParentLane,
        colorIndex: safeColorIndex,
        kind: "first-parent",
        dashed: true,
      },
    ],
  };
}

export function gitGraphLaneCenterX(
  lane: number,
  geometry: Readonly<GitGraphGeometry> = GIT_GRAPH_DEFAULT_GEOMETRY,
): number {
  return geometry.paddingX + lane * geometry.laneWidth;
}

export function gitGraphNodeCenterY(
  geometry: Readonly<GitGraphGeometry> = GIT_GRAPH_DEFAULT_GEOMETRY,
): number {
  return geometry.rowHeight / 2;
}

export function gitGraphRowSvgWidth(
  laneCount: number,
  geometry: Readonly<GitGraphGeometry> = GIT_GRAPH_DEFAULT_GEOMETRY,
): number {
  const safeLanes = Math.max(1, laneCount);
  return geometry.paddingX * 2 + (safeLanes - 1) * geometry.laneWidth;
}

export function buildGitGraphPassThroughPath(
  rail: GitGraphRail,
  geometry: Readonly<GitGraphGeometry> = GIT_GRAPH_DEFAULT_GEOMETRY,
): string {
  const x = gitGraphLaneCenterX(rail.lane, geometry);
  return `M ${x} 0 L ${x} ${geometry.rowHeight}`;
}

export function buildGitGraphIncomingPath(
  curve: GitGraphCurve,
  geometry: Readonly<GitGraphGeometry> = GIT_GRAPH_DEFAULT_GEOMETRY,
): string {
  const fromX = gitGraphLaneCenterX(curve.fromLane, geometry);
  const toX = gitGraphLaneCenterX(curve.toLane, geometry);
  const midY = gitGraphNodeCenterY(geometry);
  if (curve.fromLane === curve.toLane) {
    return `M ${fromX} 0 L ${toX} ${midY}`;
  }
  const controlY = midY / 2;
  return `M ${fromX} 0 C ${fromX} ${controlY}, ${toX} ${controlY}, ${toX} ${midY}`;
}

export function buildGitGraphOutgoingPath(
  edge: Pick<GitGraphEdge, "fromLane" | "toLane">,
  geometry: Readonly<GitGraphGeometry> = GIT_GRAPH_DEFAULT_GEOMETRY,
): string {
  const fromX = gitGraphLaneCenterX(edge.fromLane, geometry);
  const toX = gitGraphLaneCenterX(edge.toLane, geometry);
  const midY = gitGraphNodeCenterY(geometry);
  const endY = geometry.rowHeight;
  if (edge.fromLane === edge.toLane) {
    return `M ${fromX} ${midY} L ${toX} ${endY}`;
  }
  const controlY = midY + (endY - midY) / 2;
  return `M ${fromX} ${midY} C ${fromX} ${controlY}, ${toX} ${controlY}, ${toX} ${endY}`;
}
