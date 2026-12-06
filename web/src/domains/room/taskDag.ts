import {
  Graph,
  layout,
  type EdgeLabel,
  type GraphLabel,
  type NodeLabel,
  type Point,
} from "@dagrejs/dagre";

import { channelCacheKey } from "@/services/cacheKeys";
import { browserStorage, readJSON, writeJSON, type JSONStorage } from "@/services/storage";
import type { Task } from "@/services/taskApi";

export const DAG_NODE_WIDTH = 240;
export const DAG_NODE_HEIGHT = 112;
export const DAG_MIN_SCALE = 0.35;
export const DAG_MAX_SCALE = 1.6;
export const DAG_GROUP_HEADER_HEIGHT = 42;
export const DAG_GROUP_PADDING_X = 20;
export const DAG_GROUP_PADDING_TOP = 16;
export const DAG_GROUP_PADDING_BOTTOM = 20;

const CANVAS_PADDING = 32;
const RANK_SEP = 68;
const NODE_SEP = 28;
const EDGE_SEP = 18;
const CORNER_RADIUS = 10;
const EDGE_CLEARANCE = 12;
const ISOLATED_GAP_X = 24;
const ISOLATED_GAP_Y = 20;
const ISOLATED_SECTION_GAP = 56;
const ISOLATED_MAX_COLUMNS = 4;
const GROUP_MIN_WIDTH = 340;
const GROUP_GAP_Y = 32;
const GROUP_SUBGRAPH_GAP_Y = 24;

export type TaskDagPosition = {
  x: number;
  y: number;
};

export type TaskDagPositions = Record<string, TaskDagPosition>;

export type TaskDagBounds = {
  minX: number;
  minY: number;
  width: number;
  height: number;
};

export type TaskDagNode = {
  id: string;
  task: Task;
  x: number;
  y: number;
  width: number;
  height: number;
  isolated: boolean;
  pendingDependencies: boolean;
};

export type TaskDagEdge = {
  id: string;
  from: string;
  to: string;
  satisfied: boolean;
  active: boolean;
  points: Point[];
  path: string;
};

export type TaskDagGroup = {
  id: string;
  task: Task;
  x: number;
  y: number;
  width: number;
  height: number;
  headerHeight: number;
  nodeIds: string[];
};

export type TaskDagLayout = {
  groups: TaskDagGroup[];
  nodes: TaskDagNode[];
  edges: TaskDagEdge[];
  width: number;
  height: number;
  bounds: TaskDagBounds;
  hasDependencies: boolean;
  isolatedSectionY: number | null;
};

export type TaskDagTransform = {
  x: number;
  y: number;
  scale: number;
};

export type TaskDagLineage = {
  ancestors: Set<string>;
  descendants: Set<string>;
};

type Box = {
  id: string;
  x: number;
  y: number;
  width: number;
  height: number;
};

function isValidPosition(value: unknown): value is TaskDagPosition {
  if (!value || typeof value !== "object") {
    return false;
  }
  const candidate = value as Partial<Record<keyof TaskDagPosition, unknown>>;
  return (
    typeof candidate.x === "number" &&
    Number.isFinite(candidate.x) &&
    typeof candidate.y === "number" &&
    Number.isFinite(candidate.y)
  );
}

export function loadTaskDagPositions(
  roomId: string,
  channelId: string,
  storage: JSONStorage | null = browserStorage(),
): TaskDagPositions {
  if (!storage) {
    return {};
  }
  try {
    const raw = readJSON<unknown>(
      storage,
      channelCacheKey(roomId, channelId, "task-dag-positions"),
      null,
    );
    if (!raw || typeof raw !== "object") {
      return {};
    }
    const result: TaskDagPositions = {};
    for (const [id, entry] of Object.entries(raw as Record<string, unknown>)) {
      if (isValidPosition(entry)) {
        result[id] = { x: round(entry.x), y: round(entry.y) };
      }
    }
    return result;
  } catch {
    return {};
  }
}

export function saveTaskDagPositions(
  roomId: string,
  channelId: string,
  positions: Readonly<TaskDagPositions>,
  storage: JSONStorage | null = browserStorage(),
): void {
  if (!storage) {
    return;
  }
  const key = channelCacheKey(roomId, channelId, "task-dag-positions");
  try {
    const entries = Object.entries(positions).filter(([, value]) => isValidPosition(value));
    if (!entries.length) {
      storage.removeItem(key);
      return;
    }
    const clean: TaskDagPositions = {};
    for (const [id, value] of entries) {
      clean[id] = { x: round(value.x), y: round(value.y) };
    }
    writeJSON(storage, key, clean);
  } catch {
    // Keep the canvas interactive when browser storage is unavailable.
  }
}

export function pruneTaskDagPositions(
  positions: Readonly<TaskDagPositions>,
  validTaskIds: ReadonlySet<string>,
): TaskDagPositions {
  const pruned: TaskDagPositions = {};
  for (const [id, position] of Object.entries(positions)) {
    if (validTaskIds.has(id) && isValidPosition(position)) {
      pruned[id] = position;
    }
  }
  return pruned;
}

export function hasPendingDependencies(
  task: Pick<Task, "dependsOnTaskIds">,
  tasksById: ReadonlyMap<string, Task>,
): boolean {
  return task.dependsOnTaskIds.some((id) => {
    const prerequisite = tasksById.get(id);
    return prerequisite !== undefined && prerequisite.status !== "done";
  });
}

function simplifyOrthogonalPoints(points: readonly Point[]): Point[] {
  const deduped: Point[] = [];
  for (const point of points) {
    const prev = deduped.at(-1);
    if (!prev || Math.abs(prev.x - point.x) > 0.25 || Math.abs(prev.y - point.y) > 0.25) {
      deduped.push({ x: round(point.x), y: round(point.y) });
    }
  }
  if (deduped.length <= 2) {
    return deduped;
  }

  const simplified: Point[] = [deduped[0]];
  for (let index = 1; index < deduped.length - 1; index++) {
    const prev = simplified[simplified.length - 1];
    const current = deduped[index];
    const next = deduped[index + 1];
    const sameX = Math.abs(prev.x - current.x) < 0.25 && Math.abs(current.x - next.x) < 0.25;
    const sameY = Math.abs(prev.y - current.y) < 0.25 && Math.abs(current.y - next.y) < 0.25;
    if (!sameX && !sameY) {
      simplified.push(current);
    }
  }
  simplified.push(deduped[deduped.length - 1]);
  return simplified;
}

export function buildEdgePath(points: readonly Point[], radius = CORNER_RADIUS): string {
  const clean = simplifyOrthogonalPoints(points);
  if (clean.length < 2) {
    return "";
  }
  const segments: string[] = [`M ${round(clean[0].x)} ${round(clean[0].y)}`];
  for (let index = 1; index < clean.length - 1; index++) {
    const prev = clean[index - 1];
    const current = clean[index];
    const next = clean[index + 1];
    const dxIn = current.x - prev.x;
    const dyIn = current.y - prev.y;
    const dxOut = next.x - current.x;
    const dyOut = next.y - current.y;
    const lenIn = Math.hypot(dxIn, dyIn);
    const lenOut = Math.hypot(dxOut, dyOut);
    const r = Math.min(radius, lenIn / 2, lenOut / 2);
    if (r < 0.5) {
      segments.push(`L ${round(current.x)} ${round(current.y)}`);
      continue;
    }
    const startX = current.x - (dxIn / lenIn) * r;
    const startY = current.y - (dyIn / lenIn) * r;
    const endX = current.x + (dxOut / lenOut) * r;
    const endY = current.y + (dyOut / lenOut) * r;
    segments.push(
      `L ${round(startX)} ${round(startY)} Q ${round(current.x)} ${round(current.y)}, ${round(endX)} ${round(endY)}`,
    );
  }
  const last = clean[clean.length - 1];
  segments.push(`L ${round(last.x)} ${round(last.y)}`);
  return segments.join(" ");
}

function isHorizontalSegmentClear(
  x1: number,
  x2: number,
  y: number,
  obstacles: readonly Box[],
  margin = EDGE_CLEARANCE,
): boolean {
  const minX = Math.min(x1, x2);
  const maxX = Math.max(x1, x2);
  return obstacles.every(
    (box) =>
      maxX <= box.x - margin ||
      minX >= box.x + box.width + margin ||
      y <= box.y - margin ||
      y >= box.y + box.height + margin,
  );
}

function isVerticalSegmentClear(
  x: number,
  y1: number,
  y2: number,
  obstacles: readonly Box[],
  margin = EDGE_CLEARANCE,
): boolean {
  const minY = Math.min(y1, y2);
  const maxY = Math.max(y1, y2);
  return obstacles.every(
    (box) =>
      x <= box.x - margin ||
      x >= box.x + box.width + margin ||
      maxY <= box.y - margin ||
      minY >= box.y + box.height + margin,
  );
}

function collectCandidateLaneYs(
  startY: number,
  endY: number,
  obstacles: readonly Box[],
  dagrePoints: readonly Point[],
): number[] {
  const candidates: number[] = [startY, endY];
  const interior = dagrePoints.slice(1, -1);
  if (interior.length) {
    candidates.push(round(interior.reduce((sum, point) => sum + point.y, 0) / interior.length));
  }
  if (obstacles.length) {
    const clearance = EDGE_CLEARANCE + 6;
    const sorted = [...obstacles].sort((left, right) => left.y - right.y);
    for (const box of sorted) {
      candidates.push(round(box.y - clearance));
      candidates.push(round(box.y + box.height + clearance));
    }
    for (let index = 0; index < sorted.length - 1; index++) {
      const upperBottom = sorted[index].y + sorted[index].height;
      const lowerTop = sorted[index + 1].y;
      if (lowerTop - upperBottom >= EDGE_CLEARANCE * 2) {
        candidates.push(round((upperBottom + lowerTop) / 2));
      }
    }
    const minTop = Math.min(...sorted.map((box) => box.y)) - clearance;
    const maxBottom = Math.max(...sorted.map((box) => box.y + box.height)) + clearance;
    candidates.push(round(minTop), round(maxBottom));
  }
  const unique: number[] = [];
  for (const y of candidates) {
    if (!unique.some((existing) => Math.abs(existing - y) < 0.5)) {
      unique.push(y);
    }
  }
  return unique;
}

function pickClearVerticalX(
  preferredX: number,
  minX: number,
  maxX: number,
  y1: number,
  y2: number,
  obstacles: readonly Box[],
): number {
  const candidates: number[] = [preferredX];
  const clampedMin = Math.min(minX, maxX);
  const clampedMax = Math.max(minX, maxX);
  for (const box of obstacles) {
    const leftX = round(box.x - EDGE_CLEARANCE - 4);
    const rightX = round(box.x + box.width + EDGE_CLEARANCE + 4);
    if (leftX >= clampedMin && leftX <= clampedMax) {
      candidates.push(leftX);
    }
    if (rightX >= clampedMin && rightX <= clampedMax) {
      candidates.push(rightX);
    }
  }
  candidates.push(round(clampedMin), round(clampedMax));
  for (const x of candidates) {
    if (isVerticalSegmentClear(x, y1, y2, obstacles)) {
      return x;
    }
  }
  return preferredX;
}

function routeOrthogonalEdge(
  fromBox: Box,
  toBox: Box,
  allBoxes: readonly Box[],
  dagrePoints: readonly Point[],
): Point[] {
  const start: Point = {
    x: round(fromBox.x + fromBox.width),
    y: round(fromBox.y + fromBox.height / 2),
  };
  const end: Point = {
    x: round(toBox.x),
    y: round(toBox.y + toBox.height / 2),
  };
  const thirdParty = allBoxes.filter((box) => box.id !== fromBox.id && box.id !== toBox.id);

  if (end.x <= start.x + 2) {
    const stub = 22;
    const exitX = round(start.x + stub);
    const enterX = round(end.x - stub);
    const candidates = collectCandidateLaneYs(
      round((start.y + end.y) / 2),
      round(Math.min(fromBox.y, toBox.y) - EDGE_CLEARANCE - 8),
      allBoxes,
      [],
    );
    let bestY = candidates[0];
    let bestScore = Number.POSITIVE_INFINITY;
    for (const y of candidates) {
      const horizClear = isHorizontalSegmentClear(enterX, exitX, y, allBoxes);
      const exitClear = isVerticalSegmentClear(exitX, start.y, y, thirdParty);
      const enterClear = isVerticalSegmentClear(enterX, end.y, y, thirdParty);
      const penalty = (horizClear ? 0 : 10000) + (exitClear ? 0 : 2000) + (enterClear ? 0 : 2000);
      const score = penalty + Math.abs(y - start.y) + Math.abs(y - end.y);
      if (score < bestScore) {
        bestScore = score;
        bestY = y;
      }
    }
    return simplifyOrthogonalPoints([
      start,
      { x: exitX, y: start.y },
      { x: exitX, y: bestY },
      { x: enterX, y: bestY },
      { x: enterX, y: end.y },
      end,
    ]);
  }

  const blockers = thirdParty.filter((box) => box.x + box.width > start.x + 2 && box.x < end.x - 2);

  if (!blockers.length) {
    if (Math.abs(start.y - end.y) < 1) {
      return [start, end];
    }
    const midX = round((start.x + end.x) / 2);
    return simplifyOrthogonalPoints([start, { x: midX, y: start.y }, { x: midX, y: end.y }, end]);
  }

  const stub = Math.min(RANK_SEP / 2, (end.x - start.x) / 4);
  const preferredExitX = round(start.x + stub);
  const preferredEnterX = round(end.x - stub);
  const candidates = collectCandidateLaneYs(start.y, end.y, blockers, dagrePoints);

  let bestPath: Point[] | undefined;
  let bestScore = Number.POSITIVE_INFINITY;

  for (const laneY of candidates) {
    const exitX =
      Math.abs(laneY - start.y) < 0.5
        ? preferredExitX
        : pickClearVerticalX(
            preferredExitX,
            start.x + 12,
            Math.max(start.x + 12, preferredEnterX - 12),
            start.y,
            laneY,
            thirdParty,
          );
    const enterX =
      Math.abs(laneY - end.y) < 0.5
        ? preferredEnterX
        : pickClearVerticalX(
            preferredEnterX,
            Math.min(end.x - 12, exitX + 12),
            end.x - 12,
            laneY,
            end.y,
            thirdParty,
          );
    const horizClear = isHorizontalSegmentClear(exitX, enterX, laneY, blockers);
    const exitClear =
      Math.abs(laneY - start.y) < 0.5 || isVerticalSegmentClear(exitX, start.y, laneY, thirdParty);
    const enterClear =
      Math.abs(laneY - end.y) < 0.5 || isVerticalSegmentClear(enterX, laneY, end.y, thirdParty);
    const penalty = (horizClear ? 0 : 10000) + (exitClear ? 0 : 3000) + (enterClear ? 0 : 3000);
    const jogCount =
      (Math.abs(laneY - start.y) >= 0.5 ? 1 : 0) + (Math.abs(laneY - end.y) >= 0.5 ? 1 : 0);
    const score = penalty + Math.abs(laneY - start.y) + Math.abs(laneY - end.y) + jogCount * 8;
    if (score < bestScore) {
      bestScore = score;
      bestPath = simplifyOrthogonalPoints([
        start,
        { x: exitX, y: start.y },
        { x: exitX, y: laneY },
        { x: enterX, y: laneY },
        { x: enterX, y: end.y },
        end,
      ]);
    }
  }

  return bestPath ?? simplifyOrthogonalPoints([start, end]);
}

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
    const routed = routeOrthogonalEdge(
      rawBoxes.get(edge.from)!,
      rawBoxes.get(edge.to)!,
      boxList,
      label?.points ?? [],
    );
    for (const point of routed) {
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

export function buildTaskDagLayout(
  tasks: readonly Task[],
  overrides?: Readonly<TaskDagPositions>,
): TaskDagLayout {
  if (!tasks.length) {
    return {
      groups: [],
      nodes: [],
      edges: [],
      width: 0,
      height: 0,
      bounds: { minX: 0, minY: 0, width: 0, height: 0 },
      hasDependencies: false,
      isolatedSectionY: null,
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

  let isolatedSectionY: number | null = null;
  if (standaloneIsolatedTasks.length) {
    const startY = hasContentAboveIsolated ? contentMaxY + ISOLATED_SECTION_GAP : CANVAS_PADDING;
    if (hasContentAboveIsolated) {
      isolatedSectionY = round(contentMaxY + ISOLATED_SECTION_GAP / 2);
    }
    layoutParallelGrid(standaloneIsolatedTasks, CANVAS_PADDING, startY, basePositions);
    orderedNodeTasks.push(...standaloneIsolatedTasks);
  }

  const finalBoxes = new Map<string, Box>();
  const nodes: TaskDagNode[] = [];
  for (const task of orderedNodeTasks) {
    const base = basePositions.get(task.id)!;
    const override = overrides?.[task.id];
    const x = isValidPosition(override) ? round(override.x) : base.x;
    const y = isValidPosition(override) ? round(override.y) : base.y;
    const isolated = !connectedIds.has(task.id);
    const node: TaskDagNode = {
      id: task.id,
      task,
      x,
      y,
      width: DAG_NODE_WIDTH,
      height: DAG_NODE_HEIGHT,
      isolated,
      pendingDependencies: isolated ? false : hasPendingDependencies(task, byId),
    };
    nodes.push(node);
    finalBoxes.set(task.id, {
      id: task.id,
      x,
      y,
      width: DAG_NODE_WIDTH,
      height: DAG_NODE_HEIGHT,
    });
  }

  const groups: TaskDagGroup[] = groupSpecs.map((spec) =>
    computeGroupBox(
      spec.rootTask,
      spec.innerTasks.map((task) => task.id),
      finalBoxes,
    ),
  );

  if (isolatedSectionY !== null) {
    const dividerClear =
      groups.every((group) => group.y + group.height < isolatedSectionY! - 8) &&
      standaloneConnectedTasks.every((task) => {
        const box = finalBoxes.get(task.id)!;
        return box.y + box.height < isolatedSectionY! - 8;
      }) &&
      standaloneIsolatedTasks.every((task) => {
        const box = finalBoxes.get(task.id)!;
        return box.y > isolatedSectionY! + 8;
      });
    if (!dividerClear) {
      isolatedSectionY = null;
    }
  }

  const finalBoxList = [...finalBoxes.values()];
  const edges: TaskDagEdge[] = [];
  for (const edge of rawEdges) {
    const id = `${edge.from}->${edge.to}`;
    const hasEndpointOverride =
      isValidPosition(overrides?.[edge.from]) || isValidPosition(overrides?.[edge.to]);
    const points = routeOrthogonalEdge(
      finalBoxes.get(edge.from)!,
      finalBoxes.get(edge.to)!,
      finalBoxList,
      hasEndpointOverride ? [] : (shiftedDagrePoints.get(id) ?? []),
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

export function taskDagLineage(tasks: readonly Task[], taskId: string): TaskDagLineage {
  const byId = new Map(tasks.map((task) => [task.id, task]));
  if (!byId.has(taskId)) {
    return { ancestors: new Set(), descendants: new Set() };
  }

  const reverse = new Map<string, string[]>();
  for (const task of tasks) {
    for (const depId of task.dependsOnTaskIds) {
      if (depId === task.id || !byId.has(depId)) {
        continue;
      }
      const list = reverse.get(depId) ?? [];
      list.push(task.id);
      reverse.set(depId, list);
    }
  }

  const ancestors = new Set<string>();
  const pendingUp = [...(byId.get(taskId)?.dependsOnTaskIds ?? [])];
  while (pendingUp.length) {
    const current = pendingUp.pop()!;
    if (current === taskId || ancestors.has(current) || !byId.has(current)) {
      continue;
    }
    ancestors.add(current);
    for (const depId of byId.get(current)!.dependsOnTaskIds) {
      pendingUp.push(depId);
    }
  }

  const descendants = new Set<string>();
  const pendingDown = [...(reverse.get(taskId) ?? [])];
  while (pendingDown.length) {
    const current = pendingDown.pop()!;
    if (current === taskId || descendants.has(current) || !byId.has(current)) {
      continue;
    }
    descendants.add(current);
    for (const nextId of reverse.get(current) ?? []) {
      pendingDown.push(nextId);
    }
  }

  return { ancestors, descendants };
}

export function clampDagScale(scale: number): number {
  return Math.min(DAG_MAX_SCALE, Math.max(DAG_MIN_SCALE, scale));
}

export function computeFitTransform(
  dagLayout: Pick<TaskDagBounds, "width" | "height"> &
    Partial<Pick<TaskDagBounds, "minX" | "minY">>,
  viewportWidth: number,
  viewportHeight: number,
): TaskDagTransform {
  if (dagLayout.width <= 0 || dagLayout.height <= 0 || viewportWidth <= 0 || viewportHeight <= 0) {
    return { x: 0, y: 0, scale: 1 };
  }
  const minX = dagLayout.minX ?? 0;
  const minY = dagLayout.minY ?? 0;
  const scale = clampDagScale(
    Math.min(1, viewportWidth / dagLayout.width, viewportHeight / dagLayout.height),
  );
  return {
    x: round((viewportWidth - dagLayout.width * scale) / 2 - minX * scale),
    y: round((viewportHeight - dagLayout.height * scale) / 2 - minY * scale),
    scale: roundScale(scale),
  };
}

export function computePinchTransform(
  startTransform: TaskDagTransform,
  startMidpoint: TaskDagPosition,
  startDistance: number,
  currentMidpoint: TaskDagPosition,
  currentDistance: number,
): TaskDagTransform {
  if (
    !Number.isFinite(startDistance) ||
    !Number.isFinite(currentDistance) ||
    startDistance <= 0 ||
    currentDistance <= 0 ||
    !Number.isFinite(startTransform.scale) ||
    startTransform.scale <= 0
  ) {
    return { ...startTransform };
  }
  const nextScale = clampDagScale(startTransform.scale * (currentDistance / startDistance));
  const worldX = (startMidpoint.x - startTransform.x) / startTransform.scale;
  const worldY = (startMidpoint.y - startTransform.y) / startTransform.scale;
  return {
    x: round(currentMidpoint.x - worldX * nextScale),
    y: round(currentMidpoint.y - worldY * nextScale),
    scale: roundScale(nextScale),
  };
}

function round(value: number): number {
  return Math.round(value * 10) / 10;
}

function roundScale(value: number): number {
  return Math.round(value * 1000) / 1000;
}
