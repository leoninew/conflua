import {
  Graph,
  layout,
  type EdgeLabel,
  type GraphLabel,
  type NodeLabel,
  type Point,
} from "@dagrejs/dagre";

import {
  buildEdgePath,
  hasPendingDependencies,
  routeOrthogonalEdge,
} from "@/domains/room/taskDagRouting";
import {
  CANVAS_PADDING,
  DAG_GROUP_HEADER_HEIGHT,
  DAG_GROUP_PADDING_BOTTOM,
  DAG_GROUP_PADDING_TOP,
  DAG_GROUP_PADDING_X,
  DAG_NODE_HEIGHT,
  DAG_NODE_WIDTH,
  EDGE_CLEARANCE,
  EDGE_SEP,
  GROUP_GAP_Y,
  GROUP_MIN_WIDTH,
  GROUP_SUBGRAPH_GAP_Y,
  ISOLATED_GAP_X,
  ISOLATED_GAP_Y,
  ISOLATED_MAX_COLUMNS,
  ISOLATED_SECTION_GAP,
  NODE_SEP,
  RANK_SEP,
  isValidPosition,
  round,
  type Box,
  type TaskDagBounds,
  type TaskDagEdge,
  type TaskDagGroup,
  type TaskDagLayout,
  type TaskDagNode,
  type TaskDagPosition,
  type TaskDagPositions,
} from "@/domains/room/taskDagTypes";
import type { Task } from "@/services/taskApi";

type RawEdge = {
  from: string;
  to: string;
  satisfied: boolean;
  active: boolean;
};

type GroupSpec = {
  rootTask: Task;
  innerTasks: Task[];
};

function findVisibleRootId(task: Task, byId: ReadonlyMap<string, Task>): string {
  let current = task;
  const visited = new Set<string>([current.id]);
  while (current.parentTaskId) {
    const parent = byId.get(current.parentTaskId);
    if (!parent || visited.has(parent.id)) {
      break;
    }
    visited.add(parent.id);
    current = parent;
  }
  return current.id;
}

function layoutDagreBlock(
  blockTasks: readonly Task[],
  blockEdges: readonly RawEdge[],
  originX: number,
  originY: number,
  basePositions: Map<string, TaskDagPosition>,
  shiftedDagrePoints: Map<string, Point[]>,
): number {
  if (!blockTasks.length) {
    return originY;
  }

  const graph = new Graph<GraphLabel, NodeLabel, EdgeLabel>();
  graph.setGraph({
    rankdir: "LR",
    ranksep: RANK_SEP,
    nodesep: NODE_SEP,
    edgesep: EDGE_SEP,
    marginx: 0,
    marginy: 0,
  });
  graph.setDefaultEdgeLabel(() => ({}));

  for (const task of blockTasks) {
    graph.setNode(task.id, { width: DAG_NODE_WIDTH, height: DAG_NODE_HEIGHT });
  }
  for (const edge of blockEdges) {
    graph.setEdge(edge.from, edge.to);
  }

  layout(graph);

  const rawBoxes = new Map<string, Box>();
  for (const task of blockTasks) {
    const positioned = graph.node(task.id);
    rawBoxes.set(task.id, {
      id: task.id,
      x: (positioned?.x ?? DAG_NODE_WIDTH / 2) - DAG_NODE_WIDTH / 2,
      y: (positioned?.y ?? DAG_NODE_HEIGHT / 2) - DAG_NODE_HEIGHT / 2,
      width: DAG_NODE_WIDTH,
      height: DAG_NODE_HEIGHT,
    });
  }

  const boxList = [...rawBoxes.values()];
  let minRawX = Number.POSITIVE_INFINITY;
  let minRawY = Number.POSITIVE_INFINITY;
  let maxRawY = Number.NEGATIVE_INFINITY;

  for (const box of boxList) {
    minRawX = Math.min(minRawX, box.x);
    minRawY = Math.min(minRawY, box.y);
    maxRawY = Math.max(maxRawY, box.y + box.height);
  }

  for (const edge of blockEdges) {
    const label = graph.edge(edge.from, edge.to);
    for (const point of label?.points ?? []) {
      minRawX = Math.min(minRawX, point.x);
      minRawY = Math.min(minRawY, point.y);
      maxRawY = Math.max(maxRawY, point.y);
    }
  }

  const offsetX = originX - (Number.isFinite(minRawX) ? minRawX : 0);
  const offsetY = originY - (Number.isFinite(minRawY) ? minRawY : 0);

  for (const task of blockTasks) {
    const raw = rawBoxes.get(task.id)!;
    basePositions.set(task.id, {
      x: round(raw.x + offsetX),
      y: round(raw.y + offsetY),
    });
  }

  for (const edge of blockEdges) {
    const key = `${edge.from}->${edge.to}`;
    const label = graph.edge(edge.from, edge.to);
    shiftedDagrePoints.set(
      key,
      (label?.points ?? []).map((point) => ({
        x: round(point.x + offsetX),
        y: round(point.y + offsetY),
      })),
    );
  }

  return Number.isFinite(maxRawY) ? round(maxRawY + offsetY) : originY;
}

function layoutParallelGrid(
  gridTasks: readonly Task[],
  originX: number,
  originY: number,
  basePositions: Map<string, TaskDagPosition>,
): number {
  if (!gridTasks.length) {
    return originY;
  }
  const columns = Math.min(ISOLATED_MAX_COLUMNS, gridTasks.length);
  let maxY = originY;
  for (let index = 0; index < gridTasks.length; index++) {
    const task = gridTasks[index];
    const column = index % columns;
    const row = Math.floor(index / columns);
    const x = round(originX + column * (DAG_NODE_WIDTH + ISOLATED_GAP_X));
    const y = round(originY + row * (DAG_NODE_HEIGHT + ISOLATED_GAP_Y));
    basePositions.set(task.id, { x, y });
    maxY = Math.max(maxY, round(y + DAG_NODE_HEIGHT));
  }
  return maxY;
}

function computeGroupBox(
  rootTask: Task,
  nodeIds: readonly string[],
  finalBoxes: ReadonlyMap<string, Box>,
): TaskDagGroup {
  let minX = Number.POSITIVE_INFINITY;
  let minY = Number.POSITIVE_INFINITY;
  let maxX = Number.NEGATIVE_INFINITY;
  let maxY = Number.NEGATIVE_INFINITY;

  for (const nodeId of nodeIds) {
    const box = finalBoxes.get(nodeId);
    if (!box) {
      continue;
    }
    minX = Math.min(minX, box.x);
    minY = Math.min(minY, box.y);
    maxX = Math.max(maxX, box.x + box.width);
    maxY = Math.max(maxY, box.y + box.height);
  }

  return {
    id: rootTask.id,
    task: rootTask,
    x: round(minX - DAG_GROUP_PADDING_X),
    y: round(minY - DAG_GROUP_PADDING_TOP - DAG_GROUP_HEADER_HEIGHT),
    width: round(Math.max(GROUP_MIN_WIDTH, maxX - minX + DAG_GROUP_PADDING_X * 2)),
    height: round(
      maxY - minY + DAG_GROUP_PADDING_TOP + DAG_GROUP_HEADER_HEIGHT + DAG_GROUP_PADDING_BOTTOM,
    ),
    headerHeight: DAG_GROUP_HEADER_HEIGHT,
    nodeIds: [...nodeIds],
  };
}

export type TaskDagBaseLayout = {
  byId: ReadonlyMap<string, Task>;
  rawEdges: readonly RawEdge[];
  connectedIds: ReadonlySet<string>;
  groupSpecs: readonly GroupSpec[];
  standaloneConnectedTasks: readonly Task[];
  standaloneIsolatedTasks: readonly Task[];
  orderedNodeTasks: readonly Task[];
  basePositions: ReadonlyMap<string, TaskDagPosition>;
  shiftedDagrePoints: ReadonlyMap<string, Point[]>;
  baseIsolatedSectionY: number | null;
  baseBoxes: ReadonlyMap<string, Box>;
  baseEdges: ReadonlyMap<string, TaskDagEdge>;
};

const EMPTY_TASK_DAG_LAYOUT: TaskDagLayout = {
  groups: [],
  nodes: [],
  edges: [],
  width: 0,
  height: 0,
  bounds: { minX: 0, minY: 0, width: 0, height: 0 },
  hasDependencies: false,
  isolatedSectionY: null,
};

function boxOverlapsHorizontalSpan(box: Box, minX: number, maxX: number, margin: number): boolean {
  return box.x + box.width > minX - margin && box.x < maxX + margin;
}

export function buildTaskDagBaseLayout(tasks: readonly Task[]): TaskDagBaseLayout {
  if (!tasks.length) {
    return {
      byId: new Map(),
      rawEdges: [],
      connectedIds: new Set(),
      groupSpecs: [],
      standaloneConnectedTasks: [],
      standaloneIsolatedTasks: [],
      orderedNodeTasks: [],
      basePositions: new Map(),
      shiftedDagrePoints: new Map(),
      baseIsolatedSectionY: null,
      baseBoxes: new Map(),
      baseEdges: new Map(),
    };
  }

  const byId = new Map(tasks.map((task) => [task.id, task]));
  const rawEdges: RawEdge[] = [];
  const edgeKeys = new Set<string>();
  const connectedIds = new Set<string>();

  for (const task of tasks) {
    for (const prerequisiteId of task.dependsOnTaskIds) {
      if (prerequisiteId === task.id) {
        continue;
      }
      const prerequisite = byId.get(prerequisiteId);
      if (!prerequisite) {
        continue;
      }
      const key = `${prerequisiteId}->${task.id}`;
      if (edgeKeys.has(key)) {
        continue;
      }
      edgeKeys.add(key);
      connectedIds.add(prerequisiteId);
      connectedIds.add(task.id);
      rawEdges.push({
        from: prerequisiteId,
        to: task.id,
        satisfied: prerequisite.status === "done",
        active: task.status === "in_progress",
      });
    }
  }

  const familyByRoot = new Map<string, Task[]>();
  for (const task of tasks) {
    const rootId = findVisibleRootId(task, byId);
    const list = familyByRoot.get(rootId) ?? [];
    list.push(task);
    familyByRoot.set(rootId, list);
  }

  const groupSpecs: GroupSpec[] = [];
  const standaloneConnectedTasks: Task[] = [];
  const standaloneIsolatedTasks: Task[] = [];

  for (const [rootId, family] of familyByRoot.entries()) {
    const rootTask = byId.get(rootId)!;
    const descendants = family.filter((member) => member.id !== rootId);
    if (descendants.length > 0) {
      const innerTasks = connectedIds.has(rootId) ? [rootTask, ...descendants] : descendants;
      innerTasks.sort((left, right) => left.seq - right.seq);
      groupSpecs.push({ rootTask, innerTasks });
    } else if (connectedIds.has(rootId)) {
      standaloneConnectedTasks.push(rootTask);
    } else {
      standaloneIsolatedTasks.push(rootTask);
    }
  }

  groupSpecs.sort((left, right) => left.rootTask.seq - right.rootTask.seq);

  const basePositions = new Map<string, TaskDagPosition>();
  const shiftedDagrePoints = new Map<string, Point[]>();
  const orderedNodeTasks: Task[] = [];
  let cursorY = CANVAS_PADDING;
  let contentMaxY = CANVAS_PADDING;
  let hasContentAboveIsolated = false;

  for (const spec of groupSpecs) {
    const innerIds = new Set(spec.innerTasks.map((task) => task.id));
    const intraEdges = rawEdges.filter((edge) => innerIds.has(edge.from) && innerIds.has(edge.to));
    const intraConnectedIds = new Set<string>();
    for (const edge of intraEdges) {
      intraConnectedIds.add(edge.from);
      intraConnectedIds.add(edge.to);
    }
    const groupConnected = spec.innerTasks.filter((task) => intraConnectedIds.has(task.id));
    const groupParallel = spec.innerTasks.filter((task) => !intraConnectedIds.has(task.id));

    const innerStartX = CANVAS_PADDING + DAG_GROUP_PADDING_X;
    const innerStartY = cursorY + DAG_GROUP_HEADER_HEIGHT + DAG_GROUP_PADDING_TOP;
    let groupContentBottom = innerStartY;

    if (groupConnected.length) {
      groupContentBottom = layoutDagreBlock(
        groupConnected,
        intraEdges,
        innerStartX,
        innerStartY,
        basePositions,
        shiftedDagrePoints,
      );
      orderedNodeTasks.push(...groupConnected);
    }

    if (groupParallel.length) {
      const parallelStartY = groupConnected.length
        ? groupContentBottom + GROUP_SUBGRAPH_GAP_Y
        : innerStartY;
      groupContentBottom = layoutParallelGrid(
        groupParallel,
        innerStartX,
        parallelStartY,
        basePositions,
      );
      orderedNodeTasks.push(...groupParallel);
    }

    const groupBottom = round(groupContentBottom + DAG_GROUP_PADDING_BOTTOM);
    contentMaxY = Math.max(contentMaxY, groupBottom);
    cursorY = round(groupBottom + GROUP_GAP_Y);
    hasContentAboveIsolated = true;
  }

  if (standaloneConnectedTasks.length) {
    const startY = hasContentAboveIsolated ? cursorY : CANVAS_PADDING;
    const standaloneIds = new Set(standaloneConnectedTasks.map((task) => task.id));
    const standaloneIntraEdges = rawEdges.filter(
      (edge) => standaloneIds.has(edge.from) && standaloneIds.has(edge.to),
    );
    const blockMaxY = layoutDagreBlock(
      standaloneConnectedTasks,
      standaloneIntraEdges,
      CANVAS_PADDING,
      startY,
      basePositions,
      shiftedDagrePoints,
    );
    orderedNodeTasks.push(...standaloneConnectedTasks);
    contentMaxY = Math.max(contentMaxY, blockMaxY);
    hasContentAboveIsolated = true;
  }

  let baseIsolatedSectionY: number | null = null;
  if (standaloneIsolatedTasks.length) {
    const startY = hasContentAboveIsolated ? contentMaxY + ISOLATED_SECTION_GAP : CANVAS_PADDING;
    if (hasContentAboveIsolated) {
      baseIsolatedSectionY = round(contentMaxY + ISOLATED_SECTION_GAP / 2);
    }
    layoutParallelGrid(standaloneIsolatedTasks, CANVAS_PADDING, startY, basePositions);
    orderedNodeTasks.push(...standaloneIsolatedTasks);
  }

  const baseBoxes = new Map<string, Box>();
  for (const task of orderedNodeTasks) {
    const base = basePositions.get(task.id)!;
    baseBoxes.set(task.id, {
      id: task.id,
      x: base.x,
      y: base.y,
      width: DAG_NODE_WIDTH,
      height: DAG_NODE_HEIGHT,
    });
  }

  const baseBoxList = [...baseBoxes.values()];
  const baseEdges = new Map<string, TaskDagEdge>();
  for (const edge of rawEdges) {
    const id = `${edge.from}->${edge.to}`;
    const points = routeOrthogonalEdge(
      baseBoxes.get(edge.from)!,
      baseBoxes.get(edge.to)!,
      baseBoxList,
      shiftedDagrePoints.get(id) ?? [],
    );
    baseEdges.set(id, {
      id,
      from: edge.from,
      to: edge.to,
      satisfied: edge.satisfied,
      active: edge.active,
      points,
      path: buildEdgePath(points),
    });
  }

  return {
    byId,
    rawEdges,
    connectedIds,
    groupSpecs,
    standaloneConnectedTasks,
    standaloneIsolatedTasks,
    orderedNodeTasks,
    basePositions,
    shiftedDagrePoints,
    baseIsolatedSectionY,
    baseBoxes,
    baseEdges,
  };
}

export function resolveTaskDagLayout(
  base: TaskDagBaseLayout,
  overrides?: Readonly<TaskDagPositions>,
): TaskDagLayout {
  if (!base.orderedNodeTasks.length) {
    return EMPTY_TASK_DAG_LAYOUT;
  }

  const finalBoxes = new Map<string, Box>();
  const nodes: TaskDagNode[] = [];
  const movedBoxes: Box[] = [];
  const overriddenIds = new Set<string>();

  for (const task of base.orderedNodeTasks) {
    const basePos = base.basePositions.get(task.id)!;
    const override = overrides?.[task.id];
    const hasOverride = isValidPosition(override);
    const x = hasOverride ? round(override.x) : basePos.x;
    const y = hasOverride ? round(override.y) : basePos.y;
    const isolated = !base.connectedIds.has(task.id);
    const node: TaskDagNode = {
      id: task.id,
      task,
      x,
      y,
      width: DAG_NODE_WIDTH,
      height: DAG_NODE_HEIGHT,
      isolated,
      pendingDependencies: isolated ? false : hasPendingDependencies(task, base.byId),
    };
    nodes.push(node);
    const finalBox: Box = {
      id: task.id,
      x,
      y,
      width: DAG_NODE_WIDTH,
      height: DAG_NODE_HEIGHT,
    };
    finalBoxes.set(task.id, finalBox);
    if (hasOverride && (x !== basePos.x || y !== basePos.y)) {
      overriddenIds.add(task.id);
      movedBoxes.push(base.baseBoxes.get(task.id)!, finalBox);
    }
  }

  const groups: TaskDagGroup[] = base.groupSpecs.map((spec) =>
    computeGroupBox(
      spec.rootTask,
      spec.innerTasks.map((task) => task.id),
      finalBoxes,
    ),
  );

  let isolatedSectionY = base.baseIsolatedSectionY;
  if (isolatedSectionY !== null) {
    const dividerClear =
      groups.every((group) => group.y + group.height < isolatedSectionY! - 8) &&
      base.standaloneConnectedTasks.every((task) => {
        const box = finalBoxes.get(task.id)!;
        return box.y + box.height < isolatedSectionY! - 8;
      }) &&
      base.standaloneIsolatedTasks.every((task) => {
        const box = finalBoxes.get(task.id)!;
        return box.y > isolatedSectionY! + 8;
      });
    if (!dividerClear) {
      isolatedSectionY = null;
    }
  }

  const edges: TaskDagEdge[] = [];
  const hasAnyMovedNode = overriddenIds.size > 0;
  const finalBoxList = hasAnyMovedNode ? [...finalBoxes.values()] : [];
  const corridorMargin = EDGE_CLEARANCE + 8;

  for (const edge of base.rawEdges) {
    const id = `${edge.from}->${edge.to}`;
    const cachedBaseEdge = base.baseEdges.get(id);
    if (!hasAnyMovedNode && cachedBaseEdge) {
      edges.push(cachedBaseEdge);
      continue;
    }
    const fromBox = finalBoxes.get(edge.from)!;
    const toBox = finalBoxes.get(edge.to)!;
    const endpointOverridden = overriddenIds.has(edge.from) || overriddenIds.has(edge.to);
    const startX = fromBox.x + fromBox.width;
    const endX = toBox.x;
    const isWrapAround = endX <= startX + 2;
    const isStraightHorizontal = Math.abs(fromBox.y - toBox.y) < 1;
    const xMargin = isStraightHorizontal ? -2 : corridorMargin;
    const needsReroute =
      !cachedBaseEdge ||
      endpointOverridden ||
      isWrapAround ||
      movedBoxes.some((box) => boxOverlapsHorizontalSpan(box, startX, endX, xMargin));

    if (!needsReroute) {
      edges.push(cachedBaseEdge);
      continue;
    }

    const hasEndpointOverride =
      isValidPosition(overrides?.[edge.from]) || isValidPosition(overrides?.[edge.to]);
    const points = routeOrthogonalEdge(
      fromBox,
      toBox,
      finalBoxList,
      hasEndpointOverride ? [] : (base.shiftedDagrePoints.get(id) ?? []),
    );
    edges.push({
      id,
      from: edge.from,
      to: edge.to,
      satisfied: edge.satisfied,
      active: edge.active,
      points,
      path: buildEdgePath(points),
    });
  }

  let minCoordX = Number.POSITIVE_INFINITY;
  let minCoordY = Number.POSITIVE_INFINITY;
  let maxCoordX = Number.NEGATIVE_INFINITY;
  let maxCoordY = Number.NEGATIVE_INFINITY;

  for (const group of groups) {
    minCoordX = Math.min(minCoordX, group.x);
    minCoordY = Math.min(minCoordY, group.y);
    maxCoordX = Math.max(maxCoordX, group.x + group.width);
    maxCoordY = Math.max(maxCoordY, group.y + group.height);
  }
  for (const node of nodes) {
    minCoordX = Math.min(minCoordX, node.x);
    minCoordY = Math.min(minCoordY, node.y);
    maxCoordX = Math.max(maxCoordX, node.x + node.width);
    maxCoordY = Math.max(maxCoordY, node.y + node.height);
  }
  for (const edge of edges) {
    for (const point of edge.points) {
      minCoordX = Math.min(minCoordX, point.x);
      minCoordY = Math.min(minCoordY, point.y);
      maxCoordX = Math.max(maxCoordX, point.x);
      maxCoordY = Math.max(maxCoordY, point.y);
    }
  }

  const bounds: TaskDagBounds = {
    minX: round(minCoordX - CANVAS_PADDING),
    minY: round(minCoordY - CANVAS_PADDING),
    width: round(maxCoordX - minCoordX + CANVAS_PADDING * 2),
    height: round(maxCoordY - minCoordY + CANVAS_PADDING * 2),
  };

  return {
    groups,
    nodes,
    edges,
    width: round(Math.max(bounds.width, maxCoordX + CANVAS_PADDING)),
    height: round(Math.max(bounds.height, maxCoordY + CANVAS_PADDING)),
    bounds,
    hasDependencies: edges.length > 0,
    isolatedSectionY,
  };
}

export function buildTaskDagLayout(
  tasks: readonly Task[],
  overrides?: Readonly<TaskDagPositions>,
): TaskDagLayout {
  return resolveTaskDagLayout(buildTaskDagBaseLayout(tasks), overrides);
}
