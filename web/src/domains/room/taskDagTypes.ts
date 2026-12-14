import type { Point } from "@dagrejs/dagre";

import type { Task } from "@/services/taskApi";

export const DAG_NODE_WIDTH = 240;
export const DAG_NODE_HEIGHT = 112;
export const DAG_MIN_SCALE = 0.35;
export const DAG_MAX_SCALE = 1.6;
export const DAG_GROUP_HEADER_HEIGHT = 42;
export const DAG_GROUP_PADDING_X = 20;
export const DAG_GROUP_PADDING_TOP = 16;
export const DAG_GROUP_PADDING_BOTTOM = 20;

export const CANVAS_PADDING = 32;
export const RANK_SEP = 68;
export const NODE_SEP = 28;
export const EDGE_SEP = 18;
export const CORNER_RADIUS = 10;
export const EDGE_CLEARANCE = 12;
export const ISOLATED_GAP_X = 24;
export const ISOLATED_GAP_Y = 20;
export const ISOLATED_SECTION_GAP = 56;
export const ISOLATED_MAX_COLUMNS = 4;
export const GROUP_MIN_WIDTH = 340;
export const GROUP_GAP_Y = 32;
export const GROUP_SUBGRAPH_GAP_Y = 24;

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

export type Box = {
  id: string;
  x: number;
  y: number;
  width: number;
  height: number;
};

export function isValidPosition(value: unknown): value is TaskDagPosition {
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

export function round(value: number): number {
  return Math.round(value * 10) / 10;
}

export function roundScale(value: number): number {
  return Math.round(value * 1000) / 1000;
}
